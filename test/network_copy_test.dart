import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:guizhen_cam/core/engine.dart';
import 'package:guizhen_cam/core/copy_adapters.dart';
import 'package:guizhen_cam/core/models.dart';
import 'package:guizhen_cam/core/storage_paths.dart';
import 'package:guizhen_cam/core/windows_io.dart';
import 'package:path/path.dart' as p;

String loopbackUnc(String path) {
  final normal = normalWindowsPath(path);
  return '\\\\localhost\\${normal[0]}\$\\${normal.substring(3)}';
}

void main() {
  final runSmb = Platform.environment['CAM_TEST_SMB'] == '1';
  final external = Platform.environment['CAM_TEST_EXTERNAL_FASTCOPY'];
  final embedded = Platform.environment['CAM_FASTCOPY_WORKER'];
  group(
    'Real loopback SMB, isolated temporary files',
    () {
      late Directory fixture;
      late String source;
      setUp(() async {
        fixture = await Directory.systemTemp.createTemp('cam-smb-test-');
        source = p.join(fixture.path, 'source 相机');
        await Directory(source).create();
        // Access only this fixture via the existing administrative share. Do not
        // create shares, credentials, drive mappings or change firewall settings.
        expect(
          await Directory(loopbackUnc(fixture.path)).exists(),
          isTrue,
          reason:
              'The temporary fixture must be reachable through loopback SMB',
        );
        await File(p.join(source, '摄影 素材.MP4'))
            .writeAsBytes(List.generate(256 * 1024, (i) => i % 251));
        await File(p.join(source, 'empty.SRT')).writeAsBytes([]);
      });
      tearDown(() async {
        if (await fixture.exists()) await fixture.delete(recursive: true);
      });
      test(
        'UNC and extended UNC scan preserve ordinary canonical paths',
        () async {
          final unc = loopbackUnc(source);
          final scan = await scanMedia(extendedWindowsPath(unc));
          expect(scan.files.length, 2);
          expect(scan.root, isNot(startsWith(r'\\?\')));
          expect(
            scan.files.every((f) => !f.source.startsWith(r'\\?\')),
            isTrue,
          );
          expect(diskSpace(unc)?.free, greaterThan(0));
        },
      );
      test(
        'Connected drive mappings resolve to UNC without changing mappings',
        () {
          final drives = listDrives();
          for (final drive in drives.where((d) => d.network)) {
            expect(drive.serial, isEmpty);
            final mapped = storagePath(drive.path);
            if (isUncPath(mapped)) {
              expect(
                storagePath(p.join(drive.path, 'CAM fixture')),
                p.join(mapped, 'CAM fixture'),
              );
              expect(
                isWithin(drive.path, p.join(mapped, 'CAM fixture')),
                isTrue,
              );
            }
          }
        },
      );
      test('Unavailable share reports network error before scan or target creation', () async {
        final missing = '\\\\localhost\\CAM-missing-${uniqueId()}\\source';
        await expectLater(
          scanMedia(missing),
          throwsA(
            isA<FileSystemException>().having(
              (e) => e.message,
              'message',
              contains('网络'),
            ),
          ),
        );
        final scan = await scanMedia(source);
        await expectLater(
          buildPlan(
            source: scan.root,
            files: scan.files,
            settings: AppSettings(
              destination: missing,
              project: 'p',
              device: 'd',
            ),
          ),
          throwsA(
            isA<FileSystemException>().having(
              (e) => e.message,
              'message',
              contains('网络'),
            ),
          ),
        );
      });
      test(
        'UNC source/destination overlap is rejected across extended aliases',
        () async {
          final scan = await scanMedia(loopbackUnc(source));
          await expectLater(
            buildPlan(
              source: scan.root,
              files: scan.files,
              settings: AppSettings(
                destination: extendedWindowsPath(
                  p.join(loopbackUnc(source), 'archive'),
                ),
                project: 'p',
                device: 'd',
              ),
            ),
            throwsFormatException,
          );
        },
      );
      for (final mode in copyModeLabels.keys) {
        final skip =
            mode == copyModeExternal && external == null ||
            mode == copyModeEmbedded && embedded == null;
        for (final route in ['local-to-unc', 'unc-to-local', 'unc-to-unc']) {
          test(
            '$mode $route copy, independent SHA-256, conflict, duplicate',
            () async {
              final from = route.startsWith('unc')
                  ? loopbackUnc(source)
                  : source;
              final target = p.join(fixture.path, 'archive-$route');
              final to = route.endsWith('unc')
                  ? extendedWindowsPath(loopbackUnc(target))
                  : target;
              final scan = await scanMedia(from);
              final plan = await buildPlan(
                source: scan.root,
                files: scan.files,
                settings: AppSettings(
                  destination: to,
                  project: '项目 A',
                  device: '相机',
                  copyMode: mode,
                  externalFastCopyPath: external ?? '',
                ),
              );
              final collision = File(plan.entries.first.destination);
              await collision.parent.create(recursive: true);
              await collision.writeAsString('keep user file');
              final report = await runImport(
                plan,
                p.join(fixture.path, 'manifests'),
              );
              expect(
                report.status,
                'completed',
                reason: report.entries.map((e) => e.error).join('\n'),
              );
              expect(report.count('success'), 2);
              expect(await collision.readAsString(), 'keep user file');
              for (final entry in report.entries) {
                expect(
                  await hashFile(entry.source),
                  await hashFile(entry.destination),
                );
              }
              final repeated = await runImport(
                plan,
                p.join(fixture.path, 'manifests'),
              );
              expect(repeated.count('skipped'), 2);
              expect(repeated.status, 'completed');
              expect(
                (await Directory(target).list(recursive: true).toList()).where(
                  (e) => p.basename(e.path).startsWith('.cam-'),
                ),
                isEmpty,
              );
            },
            skip: skip ? 'Provide both native engine paths' : false,
          );
        }
        test(
          '$mode network source disappears and retry succeeds after restoration',
          () async {
            final scan = await scanMedia(loopbackUnc(source));
            final media = scan.files.firstWhere((f) => f.size > 0);
            final plan = await buildPlan(
              source: scan.root,
              files: [media],
              settings: AppSettings(
                destination: loopbackUnc(p.join(fixture.path, 'retry')),
                project: 'p',
                device: 'd',
                copyMode: mode,
                externalFastCopyPath: external ?? '',
              ),
            );
            final bytes = await File(media.source).readAsBytes();
            await File(media.source).delete();
            final failed = await runImport(
              plan,
              p.join(fixture.path, 'manifests'),
            );
            expect(failed.status, 'failed');
            expect(failed.entries.single.error, contains('网络'));
            expect(
              failed.entries.single.error,
              isNot(contains('cam_fastcopy_worker.exe')),
            );
            await File(media.source).writeAsBytes(bytes);
            await File(media.source).setLastModified(
              DateTime.fromMillisecondsSinceEpoch(media.modifiedMs),
            );
            expect(
              (await runImport(plan, p.join(fixture.path, 'manifests'))).status,
              'completed',
            );
          },
          skip: skip ? 'Provide both native engine paths' : false,
        );
        test(
          '$mode cancellation removes unfinished network destination',
          () async {
            final scan = await scanMedia(loopbackUnc(source));
            final media = scan.files.firstWhere((f) => f.size > 0);
            final target = p.join(fixture.path, 'cancel');
            final plan = await buildPlan(
              source: scan.root,
              files: [media],
              settings: AppSettings(
                destination: loopbackUnc(target),
                project: 'p',
                device: 'd',
                copyMode: mode,
                externalFastCopyPath: external ?? '',
              ),
            );
            final token = CancelToken();
            final result = await runImport(
              plan,
              p.join(fixture.path, 'manifests'),
              cancel: token,
              emit: (event) {
                if (event.kind == 'verify' &&
                    File(plan.entries.single.destination).existsSync()) {
                  token.cancelled = true;
                }
              },
            );
            expect(result.status, 'cancelled');
            expect(await File(media.source).exists(), isTrue);
            expect(
              await File(plan.entries.single.destination).exists(),
              isFalse,
            );
            expect(
              (await Directory(target).list(recursive: true).toList()).where(
                (e) => p.basename(e.path).startsWith('.cam-'),
              ),
              isEmpty,
            );
          },
          skip: skip ? 'Provide both native engine paths' : false,
        );
      }
      test(
        'Native adapter reports failing media path and Windows code',
        () async {
          final stage = await fixture.createTemp('stage-');
          final missing = p.join(loopbackUnc(source), 'missing.MP4');
          await expectLater(
            copyWithNativeEngine(
              mode: copyModeEmbedded,
              externalPath: '',
              source: extendedWindowsPath(missing),
              stage: stage.path,
              size: 1,
              cancelled: () => false,
              progress: (_, _) {},
            ),
            throwsA(
              isA<FileSystemException>()
                  .having((e) => e.path, 'path', missing)
                  .having(
                    (e) => e.osError?.errorCode,
                    'Windows code',
                    isNotNull,
                  ),
            ),
          );
        },
        skip: embedded == null ? 'Provide embedded engine' : false,
      );
    },
    skip: runSmb
        ? false
        : 'Set CAM_TEST_SMB=1 to test the isolated fixture over loopback SMB',
  );
}
