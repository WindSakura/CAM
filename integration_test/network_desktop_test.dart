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
import 'package:guizhen_cam/core/storage_paths.dart';
import 'package:guizhen_cam/main.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path/path.dart' as p;
import 'package:window_manager/window_manager.dart';

String unc(String value) {
  final path = normalWindowsPath(value);
  return '\\\\localhost\\${path[0]}\$\\${path.substring(3)}';
}

Future<void> main() async {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  await windowManager.ensureInitialized();
  await windowManager.setMinimumSize(const Size(1000, 720));
  await windowManager.show();
  testWidgets(
    'Network paths through Windows UI, worker isolate and three engines',
    (tester) async {
      final fixture = await Directory.systemTemp.createTemp('cam-network-ui-');
      final output = Directory(
        Platform.environment['CAM_FLUTTER_VERIFICATION'] ??
            p.join(Directory.current.path, 'verification', 'network-20261102'),
      );
      await output.create(recursive: true);
      final source = Directory(p.join(fixture.path, 'source 相机'));
      final external = Platform.environment['CAM_TEST_EXTERNAL_FASTCOPY'];
      expect(external, isNotNull);
      final vm = AppController(dataDirectory: p.join(fixture.path, 'config'));
      final boundary = GlobalKey();
      final results = <Map<String, dynamic>>[];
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
        final data = await image.toByteData(format: ui.ImageByteFormat.png);
        await File(p.join(output.path, '$name.png'))
            .writeAsBytes(data!.buffer.asUint8List());
        image.dispose();
        captures.add(name);
        expect(tester.takeException(), isNull);
      }

      try {
        await tester.runAsync(() async {
          await source.create();
          await File(p.join(source.path, '中文 素材.MP4'))
              .writeAsBytes(List.generate(512000, (i) => i % 251));
          await File(p.join(source.path, 'empty.SRT')).writeAsBytes([]);
          await vm.initialize();
        });
        await tester.pumpWidget(
          RepaintBoundary(
            key: boundary,
            child: CamApp(controller: vm),
          ),
        );
        for (final mode in copyModeLabels.keys) {
          vm.updateSettings((s) {
            s.copyMode = mode;
            s.externalFastCopyPath = external!;
            s.destination = extendedWindowsPath(
              unc(p.join(fixture.path, 'archive-$mode')),
            );
            s.project = '网络归档';
            s.device = 'CAM 相机';
            s.sound = false;
          });
          vm.setSource(extendedWindowsPath(unc(source.path)));
          final scanning = vm.scan();
          await wait(() => !vm.busy && !vm.planning && vm.plan != null);
          await scanning;
          expect(vm.error, isNull);
          expect(vm.files.length, 2);
          expect(vm.plan!.root, startsWith(r'\\'));
          expect(vm.plan!.root, isNot(startsWith(r'\\?\')));
          if (mode == copyModeDart) {
            await capture('network-workspace-1280', const Size(1280, 800));
            await capture('network-workspace-1920', const Size(1920, 1080));
            await tester.tap(find.byType(DropdownMenu<String>));
            await pump(200);
            expect(find.text('网络共享文件夹…'), findsWidgets);
            await tester.sendKeyEvent(LogicalKeyboardKey.escape);
            await pump();
          }
          final importing = vm.start();
          await wait(() => !vm.busy && vm.report != null);
          await importing;
          expect(
            vm.report!.status,
            'completed',
            reason: vm.report!.entries.map((e) => e.error).join('\n'),
          );
          await tester.runAsync(() async {
            for (final entry in vm.report!.entries) {
              expect(
                await hashFile(entry.source),
                await hashFile(entry.destination),
              );
            }
          });
          results.add({
            'mode': mode,
            'success': vm.report!.count('success'),
            'sha256Verified': 2,
            'sourceUNC': true,
            'destinationUNC': true,
          });
          await capture('network-complete-$mode', const Size(1280, 800));
        }
        await File(p.join(output.path, 'network-desktop.json')).writeAsString(
          const JsonEncoder.withIndent('  ').convert({
            'passed': true,
            'version': appVersion,
            'transport': 'loopback SMB, existing admin share',
            'filesOnlyFromIsolatedFixture': true,
            'systemNetworkSettingsChanged': false,
            'networkDrivesListed': vm.drives.where((d) => d.network).length,
            'results': results,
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
