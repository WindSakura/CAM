import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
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
  await windowManager.ensureInitialized();
  await windowManager.setMinimumSize(const Size(1000, 720));
  await windowManager.show();
  testWidgets('Windows settings and isolate imports for all three engines', (
    tester,
  ) async {
    final fixture = await Directory.systemTemp.createTemp(
      'cam-engines-desktop-',
    );
    final output = Directory(
      Platform.environment['CAM_FLUTTER_VERIFICATION'] ??
          p.join(Directory.current.path, 'verification', 'engines-20261102'),
    );
    await output.create(recursive: true);
    final vm = AppController(dataDirectory: p.join(fixture.path, 'config'));
    final boundary = GlobalKey();
    final results = <Map<String, dynamic>>[];
    final external = Platform.environment['CAM_TEST_EXTERNAL_FASTCOPY'];
    expect(
      external,
      isNotNull,
      reason: 'An external FastCopy fixture is required',
    );
    Future<void> pump([int ms = 100]) async {
      await tester.runAsync(
        () => Future<void>.delayed(Duration(milliseconds: ms)),
      );
      await tester.pump();
    }

    Future<void> wait(bool Function() condition) async {
      final clock = Stopwatch()..start();
      while (!condition()) {
        if (clock.elapsed.inSeconds > 60) {
          fail('timeout: ${vm.operation} ${vm.error}');
        }
        await pump(30);
      }
      await tester.pump();
      expect(tester.takeException(), isNull);
    }

    Future<void> capture(String name, Size size) async {
      await windowManager.setSize(size);
      await pump(400);
      final render =
          boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final image = await render.toImage(pixelRatio: 1);
      final data = await image.toByteData(format: ui.ImageByteFormat.png);
      await File(p.join(output.path, '$name.png'))
          .writeAsBytes(data!.buffer.asUint8List());
      image.dispose();
      expect(tester.takeException(), isNull);
    }

    try {
      await tester.runAsync(() async {
        await vm.initialize();
        final source = Directory(p.join(fixture.path, 'source'));
        await source.create();
        await File(p.join(source.path, '中文 素材.JPG'))
            .writeAsBytes(List.generate(768000, (i) => i % 251));
        await File(p.join(source.path, 'empty.SRT')).writeAsBytes([]);
        await File(p.join(source.path, 'video.MP4'))
            .writeAsBytes(List.generate(1024 * 1024, (i) => i % 229));
      });
      await tester.pumpWidget(
        RepaintBoundary(
          key: boundary,
          child: CamApp(controller: vm),
        ),
      );
      await pump();
      vm.changePage(3);
      vm.updateSettings((s) {
        s.copyMode = copyModeExternal;
        s.externalFastCopyPath = external!;
      });
      await pump();
      await capture('settings-1280', const Size(1280, 800));
      await capture('settings-1920', const Size(1920, 1080));
      await tester.runAsync(vm.flushSettings);
      final persisted = await tester.runAsync(
        () => loadSettings(vm.dataDirectory),
      );
      expect(persisted!.copyMode, copyModeExternal);
      expect(persisted.externalFastCopyPath, external);

      for (final mode in copyModeLabels.keys) {
        vm.changePage(3);
        await pump();
        await tester.tap(find.byKey(ValueKey('copy-mode-$mode')));
        await pump();
        expect(vm.settings.copyMode, mode);
        vm.updateSettings((s) {
          s.destination = p.join(fixture.path, 'archive-$mode');
          s.project = 'CAM 测试';
          s.device = '相机 A';
          s.sound = false;
        });
        vm.setSource(p.join(fixture.path, 'source'));
        vm.changePage(0);
        final scanning = vm.scan();
        await wait(() => !vm.busy && !vm.planning && vm.plan != null);
        await scanning;
        expect(vm.error, isNull);
        expect(vm.plan!.copyMode, mode);
        final importing = vm.start();
        await wait(() => !vm.busy && vm.report != null);
        await importing;
        final report = vm.report!;
        expect(
          report.status,
          'completed',
          reason: report.entries.map((e) => e.error).join('\n'),
        );
        expect(report.count('success'), 3);
        expect(report.copyMode, mode);
        await tester.runAsync(() async {
          for (final entry in report.entries) {
            expect(
              await hashFile(entry.source),
              await hashFile(entry.destination),
            );
          }
        });
        await capture('complete-$mode', const Size(1280, 800));
        vm.dismissReport();
        final repeated = vm.start();
        await wait(() => !vm.busy && vm.report != null);
        await repeated;
        expect(vm.report!.count('skipped'), 3);
        results.add({
          'mode': mode,
          'success': 3,
          'sha256Verified': 3,
          'reimportSkipped': 3,
        });
      }
      await File(p.join(output.path, 'copy-engines-desktop.json'))
          .writeAsString(
            const JsonEncoder.withIndent('  ').convert({
              'passed': true,
              'version': appVersion,
              'settingsPersisted': true,
              'settingsWindowSizes': ['1280x800', '1920x1080'],
              'results': results,
              'externalFixture': external,
            }),
            flush: true,
          );
    } finally {
      await tester.pumpWidget(const SizedBox.shrink());
      await vm.flushSettings();
      vm.dispose();
      await tester.runAsync(() => fixture.delete(recursive: true));
    }
  }, timeout: const Timeout(Duration(minutes: 5)));
}
