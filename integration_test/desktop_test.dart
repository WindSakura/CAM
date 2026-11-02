import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:guizhen_cam/app_controller.dart';
import 'package:guizhen_cam/core/engine.dart';
import 'package:guizhen_cam/core/models.dart';
import 'package:guizhen_cam/main.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path/path.dart' as p;
import 'package:window_manager/window_manager.dart';

Future<void> main() async {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  final output = Directory(
    Platform.environment['CAM_FLUTTER_VERIFICATION'] ??
        p.join(Directory.current.path, 'verification'),
  );
  await output.create(recursive: true);
  final screenshots = Directory(p.join(output.path, 'screenshots'));
  await screenshots.create(recursive: true);
  await windowManager.ensureInitialized();
  await windowManager.setTitle('CAM · 验证');
  await windowManager.setMinimumSize(const Size(1000, 720));
  await windowManager.show();

  testWidgets(
    'Windows UI: real import, layouts, dialogs, cancellation and retry',
    (tester) async {
      final fixture = await Directory.systemTemp.createTemp(
        'cam-flutter-desktop-',
      );
      final source = p.join(fixture.path, 'source');
      final destination = p.join(fixture.path, 'archive');
      final data = p.join(fixture.path, 'config');
      final failures = <String>[];
      final previousError = FlutterError.onError;
      FlutterError.onError = (details) {
        failures.add(details.toString());
        previousError?.call(details);
      };
      final vm = AppController(dataDirectory: data);
      final boundary = GlobalKey();
      final captures = <Map<String, dynamic>>[];
      Future<void> pumpReal([int milliseconds = 150]) async {
        await tester.runAsync(
          () => Future<void>.delayed(Duration(milliseconds: milliseconds)),
        );
        await tester.pump();
      }

      Future<void> waitFor(
        bool Function() predicate, [
        int seconds = 90,
      ]) async {
        final elapsed = Stopwatch()..start();
        while (!predicate()) {
          if (elapsed.elapsed.inSeconds > seconds) {
            fail(
              'Timed out: operation=${vm.operation}; planning=${vm.planning}; error=${vm.error}',
            );
          }
          await pumpReal(40);
        }
        await tester.pump();
      }

      Future<void> capture(
        String name,
        Size size, {
        bool transient = false,
      }) async {
        if (!transient) {
          await windowManager.setSize(size);
          await pumpReal(400);
        }
        await tester.pump();
        final render =
            boundary.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final image = await render.toImage(pixelRatio: 1);
        final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
        await File(p.join(screenshots.path, '$name.png'))
            .writeAsBytes(bytes!.buffer.asUint8List(), flush: true);
        captures.add({
          'name': name,
          'window': {'width': size.width, 'height': size.height},
          'image': {'width': image.width, 'height': image.height},
        });
        image.dispose();
        expect(tester.takeException(), isNull, reason: failures.join('\n\n'));
      }

      try {
        await tester.runAsync(() async {
          for (var day = 0; day < 3; day++) {
            for (final ext in ['JPG', 'ARW', 'MP4', 'LRF', 'XML', 'SRT']) {
              final file = File(p.join(source, 'DCIM', 'CAM_${day + 1}.$ext'));
              await file.parent.create(recursive: true);
              await file.writeAsBytes(
                List.generate(
                  ext == 'MP4' ? 1024 * 1024 : 16000,
                  (i) => (i * 37 + day * 19 + i ~/ 1024) % 256,
                ),
              );
              await file.setLastModified(DateTime(2026, 10, 16 + day, 10, 15));
            }
          }
          await vm.initialize();
        });
        await windowManager.setSize(const Size(1280, 800));
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 300)),
        );
        await tester.pumpWidget(
          RepaintBoundary(
            key: boundary,
            child: CamApp(controller: vm),
          ),
        );
        await pumpReal(500);
        await capture('empty-1280', const Size(1280, 800));
        vm.setSource(source);
        vm.updateSettings((settings) {
          settings.destination = destination;
          settings.project = '秋日山野';
          settings.device = 'Sony A7M4';
          settings.sound = false;
        });
        await tester.pump();
        await tester.tap(find.byKey(const ValueKey('scan-button')));
        await waitFor(() => !vm.busy && !vm.planning && vm.plan != null);
        expect(vm.files.length, 18);
        expect(vm.plan!.entries.length, 18);
        expect(vm.files.every((f) => f.dateSource == 'modified'), isTrue);
        await tester.tap(find.byType(ExpansionTile).first);
        await tester.pumpAndSettle();
        await capture('workspace-1920', const Size(1920, 1080));
        await capture('workspace-1280', const Size(1280, 800));
        await tester.tap(find.byType(DropdownMenu<String>));
        await tester.pumpAndSettle();
        await capture('device-menu-1280', const Size(1280, 800));
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        await capture('workspace-1000', const Size(1000, 720));
        await windowManager.setSize(const Size(1920, 1080));
        await pumpReal();
        await tester.tap(find.text('完整路径'));
        await tester.pumpAndSettle();
        expect(find.text('完整目标路径'), findsOneWidget);
        await capture('paths-dialog', const Size(1920, 1080));
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        expect(find.text('完整目标路径'), findsNothing);

        for (final page in [1, 2, 3]) {
          await tester.tap(find.byKey(ValueKey('nav-$page')));
          await tester.pumpAndSettle();
          await capture('page-$page-1280', const Size(1280, 800));
        }
        await tester.tap(find.byKey(const ValueKey('nav-0')));
        await tester.pumpAndSettle();
        var copyCaptured = false;
        var verifyCaptured = false;
        final progress = <double>[];
        void collect() {
          if (vm.activity != null && vm.busy) {
            progress.add(vm.activity!.progress);
          }
        }

        vm.addListener(collect);
        await windowManager.setSize(const Size(1920, 1080));
        await pumpReal(300);
        await tester.tap(find.byKey(const ValueKey('start-import')));
        while (vm.busy) {
          await pumpReal(10);
          if (vm.activity?.kind == 'copy' && !copyCaptured) {
            await capture('copying', const Size(1920, 1080), transient: true);
            copyCaptured = true;
          }
          if (vm.activity?.kind == 'verify' && !verifyCaptured) {
            await capture('verifying', const Size(1920, 1080), transient: true);
            verifyCaptured = true;
          }
        }
        vm.removeListener(collect);
        expect(vm.report!.status, 'completed');
        expect(vm.report!.count('success'), 18);
        for (var i = 1; i < progress.length; i++) {
          expect(progress[i], greaterThanOrEqualTo(progress[i - 1]));
        }
        await tester.runAsync(() async {
          for (final entry in vm.report!.entries) {
            expect(
              await hashFile(entry.source),
              await hashFile(entry.destination),
            );
          }
        });
        await capture('completed', const Size(1920, 1080));
        vm.dismissReport();
        await tester.pump();
        await tester.tap(find.byKey(const ValueKey('start-import')));
        await waitFor(() => !vm.busy && vm.report != null);
        expect(vm.report!.count('skipped'), 18);
        await tester.tap(find.byKey(const ValueKey('nav-2')));
        await tester.pumpAndSettle();
        await tester.tap(find.text('复制日志'));
        await pumpReal(500);
        ClipboardData? clipboard;
        try {
          clipboard = await Clipboard.getData(Clipboard.kTextPlain);
        } on PlatformException {
          // Some test desktops restrict the global clipboard.
        }
        final clipboardVerified = clipboard?.text?.contains('跳过') == true;
        final clipboardFailureReported = find
            .text('剪贴板暂不可用，请稍后重试；日志也可以导出为文件。')
            .evaluate()
            .isNotEmpty;
        expect(clipboardVerified || clipboardFailureReported, isTrue);
        await capture('logs', const Size(1920, 1080));

        vm.dismissReport();
        vm.changePage(0);
        final victim = vm.files.first;
        final victimFile = File(victim.source);
        late List<int> victimBytes;
        await tester.runAsync(() async {
          victimBytes = await victimFile.readAsBytes();
          await victimFile.delete();
        });
        await tester.pump();
        await tester.tap(find.byKey(const ValueKey('start-import')));
        await waitFor(() => !vm.busy && vm.report != null);
        expect(vm.report!.status, 'partial');
        expect(vm.report!.count('failed'), 1);
        await capture('partial-failure', const Size(1280, 800));
        await tester.runAsync(() async {
          await victimFile.writeAsBytes(victimBytes);
          await victimFile.setLastModified(
            DateTime.fromMillisecondsSinceEpoch(victim.modifiedMs),
          );
        });
        await tester.tap(find.text('重试未完成项'));
        await waitFor(() => !vm.busy && vm.report != null);
        expect(vm.report!.status, 'completed');
        expect(vm.report!.count('skipped'), 1);

        final largeSource = p.join(fixture.path, 'large-source');
        await tester.runAsync(() async {
          final largeFile = File(p.join(largeSource, 'large.MP4'));
          await largeFile.parent.create(recursive: true);
          final writer = await largeFile.open(mode: FileMode.write);
          final random = Random(1701);
          final chunk = List.generate(1024 * 1024, (_) => random.nextInt(256));
          try {
            for (var i = 0; i < 96; i++) {
              await writer.writeFrom(chunk);
            }
          } finally {
            await writer.close();
          }
        });
        vm.dismissReport();
        vm.setSource(largeSource);
        vm.updateSettings(
          (s) => s.destination = p.join(fixture.path, 'large-archive'),
        );
        await tester.pump();
        await tester.tap(find.byKey(const ValueKey('scan-button')));
        await waitFor(() => !vm.busy && !vm.planning && vm.plan != null);
        await tester.tap(find.byKey(const ValueKey('start-import')));
        await waitFor(() => vm.activity?.kind == 'copy' && vm.busy);
        await pumpReal(120);
        if (vm.busy) {
          await tester.tap(find.byKey(const ValueKey('cancel-task')));
          await waitFor(() => !vm.busy && vm.report != null);
          expect(vm.report!.status, 'cancelled');
          await capture('cancelled', const Size(1280, 800));
          await tester.runAsync(() async {
            final outputs = await Directory(vm.settings.destination)
                .list(recursive: true)
                .where((e) => e is File)
                .toList();
            expect(outputs, isEmpty);
          });
        } else {
          fail('Large copy finished before cancellation could be exercised');
        }
        await tester.tap(find.text('重试未完成项'));
        await waitFor(() => vm.activity?.kind == 'copy' && vm.busy);
        await capture('copying-large', const Size(1280, 800), transient: true);
        copyCaptured = true;
        await waitFor(() => vm.activity?.kind == 'verify' || !vm.busy);
        if (vm.activity?.kind == 'verify' && vm.busy) {
          await capture(
            'verifying-large',
            const Size(1280, 800),
            transient: true,
          );
          verifyCaptured = true;
        }
        await waitFor(() => !vm.busy && vm.report != null);
        expect(vm.report!.status, 'completed');
        expect(vm.report!.count('success'), 1);
        await tester.runAsync(() async {
          final entry = vm.report!.entries.single;
          expect(
            await hashFile(entry.source),
            await hashFile(entry.destination),
          );
        });
        expect(copyCaptured, isTrue);
        expect(verifyCaptured, isTrue);
        expect(failures, isEmpty);
        await File(p.join(output.path, 'desktop-verification.json'))
            .writeAsString(
              const JsonEncoder.withIndent('  ').convert({
                'passed': true,
                'version': appVersion,
                'files': 18,
                'independentHashes': 18,
                'reimportSkipped': 18,
                'partialFailure': true,
                'retry': true,
                'cancellation': true,
                'cancelRetry': true,
                'largeFileBytes': 96 * 1024 * 1024,
                'largeFileIndependentHash': true,
                'progressMonotonic': true,
                'clipboardVerified': clipboardVerified,
                'clipboardFailureReported': clipboardFailureReported,
                'pathDialogEscape': true,
                'rendererErrors': failures,
                'captures': captures,
                'copyCaptured': copyCaptured,
                'verifyCaptured': verifyCaptured,
              }),
              flush: true,
            );
      } finally {
        FlutterError.onError = previousError;
        await tester.pumpWidget(const SizedBox.shrink());
        await vm.flushSettings();
        vm.dispose();
        await tester.runAsync(() async {
          if (await fixture.exists()) await fixture.delete(recursive: true);
        });
      }
    },
    timeout: const Timeout(Duration(minutes: 5)),
  );
}
