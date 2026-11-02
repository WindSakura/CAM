import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:guizhen_cam/core/copy_adapters.dart';
import 'package:guizhen_cam/core/engine.dart';
import 'package:guizhen_cam/core/models.dart';
import 'package:path/path.dart' as p;

import 'engine_test.dart' show Fixture;

void main() {
  test('Copy settings preserve old defaults and round-trip new choices', () {
    expect(AppSettings.fromJson({}).copyMode, copyModeDart);
    expect(
      AppSettings.fromJson({'copyMode': 'invalid'}).copyMode,
      copyModeDart,
    );
    for (final mode in copyModeLabels.keys) {
      final settings = AppSettings(
        copyMode: mode,
        externalFastCopyPath: r'C:\Copy\FastCopy.exe',
      );
      expect(settings.copy().copyMode, mode);
      expect(
        settings.copy().externalFastCopyPath,
        settings.externalFastCopyPath,
      );
    }
  });

  test(
    'Unavailable external engine fails explicitly without fallback',
    () async {
      final f = await Fixture.create();
      await f.put('a.JPG', [1, 2, 3]);
      f.settings.copyMode = copyModeExternal;
      f.settings.externalFastCopyPath = p.join(f.root.path, 'missing.exe');
      final plan = await f.plan();
      expect(plan.copyMode, copyModeExternal);
      await expectLater(
        runImport(plan, f.manifests),
        throwsA(isA<FileSystemException>()),
      );
      expect(await Directory(f.destination).exists(), isFalse);
    },
  );

  final external = Platform.environment['CAM_TEST_EXTERNAL_FASTCOPY'];
  final embedded = Platform.environment['CAM_FASTCOPY_WORKER'];
  for (final mode in copyModeLabels.keys) {
    final skip =
        mode == copyModeExternal && external == null ||
        mode == copyModeEmbedded && embedded == null;
    group(
      copyModeLabel(mode),
      () {
        Future<Fixture> fixture() async {
          final f = await Fixture.create();
          f.settings.copyMode = mode;
          f.settings.externalFastCopyPath = external ?? '';
          return f;
        }

        test(
          'Real empty/Unicode files, naming conflicts and confirmed duplicates',
          () async {
            final f = await fixture();
            await f.put('摄影 素材.JPG', List.generate(768 * 1024, (i) => i % 251));
            await f.put('empty.SRT', []);
            final plan = await f.plan();
            f.settings.copyMode = 'changed-after-plan';
            expect(
              plan.copyMode,
              mode,
              reason: 'Engine is snapshotted into the plan',
            );
            final collision = File(plan.entries.first.destination);
            await collision.parent.create(recursive: true);
            await collision.writeAsString('user file - do not overwrite');
            final report = await runImport(plan, f.manifests);
            expect(
              report.status,
              'completed',
              reason: report.entries.map((e) => e.error).join('\n'),
            );
            expect(report.count('success'), 2);
            expect(
              await collision.readAsString(),
              'user file - do not overwrite',
            );
            expect(report.copyMode, mode);
            expect(report.toJson()['engine'], mode);
            for (final record in report.entries) {
              expect(
                await hashFile(record.source),
                await hashFile(record.destination),
              );
            }
            final again = await runImport(plan, f.manifests);
            expect(again.count('skipped'), 2);
            expect(again.status, 'completed');
            expect(
              (await f.outputFiles()).where((e) => e.path.contains('.cam-')),
              isEmpty,
            );
          },
        );

        test(
          'Missing source gives partial failure and restored files retry',
          () async {
            final f = await fixture();
            await f.put('good.JPG', [1, 3, 5]);
            final missing = await f.put('missing.SRT', [2, 4, 6]);
            final plan = await f.plan();
            final before = await missing.stat();
            await missing.delete();
            final report = await runImport(plan, f.manifests);
            expect(report.status, 'partial');
            expect(report.count('success'), 1);
            expect(report.count('failed'), 1);
            await missing.writeAsBytes([2, 4, 6]);
            await missing.setLastModified(before.modified);
            final retry = ArchivePlan(
              id: 'retry',
              source: plan.source,
              root: plan.root,
              entries: plan.entries
                  .where((e) => e.file.source == missing.path)
                  .toList(),
              freeBytes: null,
              warnings: [],
              copyMode: plan.copyMode,
              externalFastCopyPath: plan.externalFastCopyPath,
            );
            final retried = await runImport(retry, f.manifests);
            expect(retried.copyMode, mode);
            expect(retried.status, 'completed');
            expect(retried.count('success'), 1);
          },
        );

        test('Content mismatch is a failure, not copy completion', () async {
          final f = await fixture();
          await f.put('bad.JPG', List.filled(64000, 7));
          final plan = await f.plan();
          var corrupted = false;
          final report = await runImport(
            plan,
            f.manifests,
            emit: (event) {
              if (!corrupted &&
                  event.kind == 'verify' &&
                  File(plan.entries.single.destination).existsSync()) {
                corrupted = true;
                File(plan.entries.single.destination)
                    .writeAsBytesSync(List.filled(64000, 8));
              }
            },
          );
          expect(corrupted, isTrue);
          expect(report.status, 'failed');
          expect(report.entries.single.error, contains('SHA-256'));
          expect(await File(plan.entries.single.destination).exists(), isFalse);
          expect(
            (await f.outputFiles()).where((e) => e.path.contains('.cam-')),
            isEmpty,
          );
        });

        test(
          'Cancelled imports clean owned temporary files and keep sources',
          () async {
            final f = await fixture();
            await f.put('cancel.MP4', List.filled(4 * 1024 * 1024, 9));
            final plan = await f.plan();
            final token = CancelToken();
            final report = await runImport(
              plan,
              f.manifests,
              cancel: token,
              emit: (event) {
                if (event.kind == 'copy') token.cancelled = true;
              },
            );
            expect(report.status, 'cancelled');
            expect(report.count('cancelled'), 1);
            expect(
              await File(plan.entries.single.file.source).exists(),
              isTrue,
            );
            expect((await f.outputFiles()).whereType<File>(), isEmpty);
            expect(
              (await f.outputFiles()).where((e) => e.path.contains('.cam-')),
              isEmpty,
            );
          },
        );

        if (mode != copyModeDart) {
          test(
            'Cancellation stops a real child process before stage cleanup',
            () async {
              final f = await fixture();
              final source = await f.put('large.MP4', []);
              final writer = await source.open(mode: FileMode.write);
              await writer.truncate(384 * 1024 * 1024);
              await writer.close();
              final stage = await f.root.createTemp('stage-');
              var cancelled = false;
              final timer = Timer(
                const Duration(milliseconds: 15),
                () => cancelled = true,
              );
              try {
                await expectLater(
                  copyWithNativeEngine(
                    mode: mode,
                    externalPath: external ?? '',
                    source: source.path,
                    stage: stage.path,
                    size: 384 * 1024 * 1024,
                    cancelled: () => cancelled,
                    progress: (_, _) {},
                  ),
                  throwsA(isA<FileSystemException>()),
                );
                await stage.delete(recursive: true);
                expect(await stage.exists(), isFalse);
              } finally {
                timer.cancel();
              }
            },
          );
        }
      },
      skip: skip
          ? 'Set CAM_FASTCOPY_WORKER and CAM_TEST_EXTERNAL_FASTCOPY to run native tests'
          : false,
    );
  }
}
