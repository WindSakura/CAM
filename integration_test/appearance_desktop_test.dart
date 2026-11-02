import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:guizhen_cam/app_controller.dart';
import 'package:guizhen_cam/core/engine.dart';
import 'package:guizhen_cam/core/models.dart';
import 'package:guizhen_cam/main.dart';
import 'package:guizhen_cam/ui/widgets.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path/path.dart' as p;
import 'package:window_manager/window_manager.dart';

Future<void> main() async {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  await windowManager.ensureInitialized();
  await windowManager.setMinimumSize(const Size(1000, 720));
  await windowManager.show();
  testWidgets(
    'Blue-grey appearance through the Windows UI and real local import',
    (tester) async {
      final fixture = await Directory.systemTemp.createTemp(
        'cam-appearance-ui-',
      );
      final output = Directory(
        Platform.environment['CAM_FLUTTER_VERIFICATION'] ??
            p.join(
              Directory.current.path,
              'verification',
              'appearance-20261102',
            ),
      );
      await output.create(recursive: true);
      final source = Directory(p.join(fixture.path, 'CAM 测试素材'));
      final vm = AppController(dataDirectory: p.join(fixture.path, 'config'));
      final boundary = GlobalKey();
      final captures = <String>[];
      Future<void> pump([int ms = 100]) async {
        await tester.runAsync(
          () => Future<void>.delayed(Duration(milliseconds: ms)),
        );
        await tester.pump();
      }

      Future<void> wait(bool Function() done) async {
        final clock = Stopwatch()..start();
        while (!done()) {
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
        await pump(350);
        final render =
            boundary.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final image = await render.toImage(pixelRatio: 1);
        final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
        await File(p.join(output.path, '$name.png'))
            .writeAsBytes(bytes!.buffer.asUint8List());
        image.dispose();
        captures.add(name);
        expect(tester.takeException(), isNull);
      }

      Future<void> page(int value) async {
        await tester.tap(find.byKey(ValueKey('nav-$value')));
        await pump(250);
      }

      try {
        await tester.runAsync(() async {
          await source.create();
          await File(p.join(source.path, '林间步道.MP4'))
              .writeAsBytes(List.generate(512000, (i) => i % 251));
          await File(p.join(source.path, '山野照片.JPG'))
              .writeAsBytes(List.generate(64000, (i) => (i * 3) % 251));
          await File(p.join(source.path, '林间步道.SRT'))
              .writeAsString('CAM test fixture');
          await vm.initialize();
        });
        vm.setThemeMode(themeModeDark);
        vm.settings.sound = false;
        vm.drives = [
          StorageDrive(
            path: '${source.path}${p.separator}',
            label: 'CAM 测试素材',
            serial: 'isolated-fixture',
            removable: true,
            free: 0,
            total: 0,
          ),
        ];
        await tester.pumpWidget(
          RepaintBoundary(
            key: boundary,
            child: CamApp(controller: vm),
          ),
        );
        await pump(300);
        await capture('dark-empty-1280', const Size(1280, 800));
        vm.updateSettings((s) {
          s.destination = p.join(fixture.path, 'CAM 素材库');
          s.project = '秋日山野';
          s.device = 'Sony A7M4';
        });
        vm.setSource(source.path);
        final scanning = vm.scan();
        await wait(() => !vm.busy && !vm.planning && vm.plan != null);
        await scanning;
        expect(vm.files.length, 3);
        expect(vm.error, isNull);
        final originalPlan = vm.plan!;
        final originalSelection = Set<String>.of(vm.selectedIds);
        await capture('dark-workspace-1280', const Size(1280, 800));
        await capture('dark-workspace-1920', const Size(1920, 1080));
        await capture('dark-workspace-1000', const Size(1000, 720));
        await windowManager.setSize(const Size(1280, 800));
        await pump(300);
        await tester.tap(find.byType(DropdownMenu<String>));
        await pump(200);
        await capture('dark-source-menu', const Size(1280, 800));
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await pump();
        await tester.tap(find.byTooltip('设置拍摄批次间隔'));
        await pump(200);
        await capture('dark-batch-menu', const Size(1280, 800));
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await pump();
        final projectField = find.descendant(
          of: find.byWidgetPredicate(
            (w) => w is BoundField && w.label == '项目名称',
          ),
          matching: find.byType(TextField),
        );
        await tester.tap(projectField);
        await pump();
        await capture('dark-keyboard-focus', const Size(1280, 800));
        await tester.tap(find.byKey(const ValueKey('preview-paths')));
        await pump(200);
        await capture('dark-paths-dialog', const Size(1280, 800));
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await pump();
        await page(1);
        await capture('dark-rules', const Size(1280, 800));
        await page(2);
        await capture('dark-empty-logs', const Size(1280, 800));
        await page(3);
        await capture('dark-settings', const Size(1280, 800));
        await tester.tap(find.text('浅色').hitTestable());
        await pump(300);
        await capture('light-settings', const Size(1280, 800));
        await page(0);
        await capture('light-workspace', const Size(1280, 800));
        expect(vm.plan, same(originalPlan));
        expect(vm.selectedIds, originalSelection);
        await page(3);
        await tester.tap(find.text('深色').hitTestable());
        await pump(300);
        await page(0);
        final importing = vm.start();
        await wait(() => !vm.busy && vm.report != null);
        await importing;
        final realReport = vm.report!;
        expect(realReport.status, 'completed');
        expect(realReport.count('success'), 3);
        await tester.runAsync(() async {
          for (final entry in realReport.entries) {
            expect(
              await hashFile(entry.source),
              await hashFile(entry.destination),
            );
            expect(await File(entry.source).exists(), isTrue);
          }
        });
        await capture('dark-complete', const Size(1280, 800));
        await page(2);
        await capture('dark-logs', const Size(1280, 800));
        await tester.tap(find.text('查看逐文件结果与 SHA-256'));
        await pump(200);
        await capture('dark-result-dialog', const Size(1280, 800));
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await pump();
        await page(0);
        vm.report = null;
        for (final kind in ['copy', 'verify']) {
          vm.operation = 'import';
          vm.activity = TransferActivity(
            kind: kind,
            current: vm.files.first.source,
            count: 3,
            index: 2,
            fileBytes: 256000,
            fileTotal: 512000,
            doneBytes: 256000,
            totalBytes: originalPlan.totalBytes,
            speed: 128000000,
            progress: .5,
          );
          vm.notifyListeners();
          await pump();
          await capture('dark-$kind-state', const Size(1280, 800));
        }
        vm.operation = '';
        for (final status in ['partial', 'cancelled']) {
          vm.report = ImportReport(
            id: 'preview-$status',
            started: '',
            root: realReport.root,
            status: status,
            entries: [
              FileRecord(
                source: vm.files.first.source,
                destination: 'target',
                size: 512000,
                status: status == 'partial' ? 'failed' : 'cancelled',
                error: status == 'partial' ? '网络连接中断，请恢复后重试。' : null,
              ),
            ],
          );
          vm.notifyListeners();
          await pump();
          await capture('dark-$status-state', const Size(1280, 800));
        }
        vm.error = '共享暂时无法访问。请检查网络连接，恢复连接后重试。（Windows 53）';
        vm.notifyListeners();
        await pump();
        await capture('dark-error-banner', const Size(1280, 800));
        vm.clearError();
        vm.report = realReport;
        await vm.flushSettings();
        final restored = await loadSettings(vm.dataDirectory);
        expect(restored.themeMode, themeModeDark);
        await File(p.join(output.path, 'appearance-desktop.json'))
            .writeAsString(
              const JsonEncoder.withIndent('  ').convert({
                'passed': true,
                'version': appVersion,
                'isolatedFixtureOnly': true,
                'realImport': {
                  'success': 3,
                  'independentSha256Verified': 3,
                  'sourcesPreserved': true,
                },
                'themeSwitchPreservesPlanAndSelection': true,
                'darkPreferenceRestoredFromDisk': true,
                'simulatedVisualStates': [
                  'copy',
                  'verify',
                  'partial',
                  'cancelled',
                  'network-error',
                ],
                'captures': captures,
              }),
              flush: true,
            );
      } finally {
        await tester.pumpWidget(const SizedBox.shrink());
        await vm.flushSettings();
        vm.dispose();
        await tester.runAsync(() => fixture.delete(recursive: true));
      }
    },
    timeout: const Timeout(Duration(minutes: 5)),
  );
}
