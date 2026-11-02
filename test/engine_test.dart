import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:guizhen_cam/core/engine.dart';
import 'package:guizhen_cam/core/models.dart';
import 'package:guizhen_cam/core/windows_io.dart';
import 'package:guizhen_cam/core/worker.dart';
import 'package:path/path.dart' as p;

class Fixture {
  final Directory root;
  late final String source = p.join(root.path, 'source');
  late final String destination = p.join(root.path, 'archive');
  late final String manifests = p.join(root.path, 'config', 'manifests');
  late final AppSettings settings = AppSettings(
    destination: destination,
    project: '山野 / A',
    device: 'Sony:A7',
  );
  Fixture(this.root);
  static Future<Fixture> create() async {
    final f = Fixture(
      await Directory.systemTemp.createTemp('cam-flutter-test-'),
    );
    await Directory(f.source).create();
    addTearDown(() async {
      if (await f.root.exists()) await f.root.delete(recursive: true);
    });
    return f;
  }

  Future<File> put(String relative, List<int> data) async {
    final file = File(p.join(source, relative));
    await file.parent.create(recursive: true);
    return file.writeAsBytes(data);
  }

  Future<ArchivePlan> plan() async {
    final scan = await scanMedia(source);
    return buildPlan(source: scan.root, files: scan.files, settings: settings);
  }

  Future<List<FileSystemEntity>> outputFiles() async =>
      await Directory(destination).exists()
      ? Directory(destination)
            .list(recursive: true, followLinks: false)
            .toList()
      : [];
}

Uint8List quickTimeFixture(DateTime time) {
  final data = ByteData(40);
  data.setUint32(0, 40);
  data.buffer.asUint8List().setRange(4, 8, ascii.encode('moov'));
  data.setUint32(8, 32);
  data.buffer.asUint8List().setRange(12, 16, ascii.encode('mvhd'));
  data.setUint32(20, time.millisecondsSinceEpoch ~/ 1000 + 2082844800);
  return data.buffer.asUint8List();
}

Uint8List exifFixture() {
  final tiff = ByteData(64);
  tiff.buffer.asUint8List().setRange(0, 2, ascii.encode('II'));
  tiff.setUint16(2, 42, Endian.little);
  tiff.setUint32(4, 8, Endian.little);
  tiff.setUint16(8, 1, Endian.little);
  tiff.setUint16(10, 0x8769, Endian.little);
  tiff.setUint16(12, 4, Endian.little);
  tiff.setUint32(14, 1, Endian.little);
  tiff.setUint32(18, 26, Endian.little);
  tiff.setUint16(26, 1, Endian.little);
  tiff.setUint16(28, 0x9003, Endian.little);
  tiff.setUint16(30, 2, Endian.little);
  tiff.setUint32(32, 20, Endian.little);
  tiff.setUint32(36, 44, Endian.little);
  tiff.buffer.asUint8List().setRange(
    44,
    64,
    ascii.encode('2026:10:18 09:30:00\u0000'),
  );
  final payload = [
    ...ascii.encode('Exif\u0000\u0000'),
    ...tiff.buffer.asUint8List(),
  ];
  final length = payload.length + 2;
  return Uint8List.fromList([
    0xff,
    0xd8,
    0xff,
    0xe1,
    length >> 8,
    length & 255,
    ...payload,
    0xff,
    0xd9,
  ]);
}

void main() {
  test(
    'scan classifies formats, proxies and sidecars; dates are labelled',
    () async {
      final f = await Fixture.create();
      for (final name in [
        'DCIM/a.JPG',
        'DCIM/a.ARW',
        'DCIM/b.LRF',
        'M4ROOT/SUB/c.MP4',
        'M4ROOT/CLIP/c.MP4',
        'DCIM/b.SRT',
        'notes.txt',
      ]) {
        await f.put(name, utf8.encode('fixture:$name'));
      }
      final scan = await scanMedia(f.source);
      expect(scan.files.length, 6);
      expect(scan.files.where((e) => e.category == 'proxy').length, 2);
      expect(scan.files.every((e) => e.dateSource == 'modified'), isTrue);
    },
  );

  test('QuickTime date and matching sidecar use actual metadata', () async {
    final f = await Fixture.create();
    final time = DateTime.utc(2025, 4, 9, 12, 34, 56);
    await f.put('DJI_0001.MOV', quickTimeFixture(time));
    await f.put('DJI_0001.SRT', utf8.encode('subtitle'));
    final scan = await scanMedia(f.source);
    expect(
      scan.files.firstWhere((e) => e.ext == 'MOV').capturedMs,
      time.millisecondsSinceEpoch,
    );
    expect(
      scan.files.firstWhere((e) => e.ext == 'MOV').dateSource,
      'quicktime',
    );
    expect(scan.files.firstWhere((e) => e.ext == 'SRT').dateSource, 'related');
  });

  test('EXIF DateTimeOriginal is distinguished from fallback time', () async {
    final f = await Fixture.create();
    await f.put('capture.JPG', exifFixture());
    final scan = await scanMedia(f.source);
    expect(scan.files.single.dateSource, 'exif');
    expect(scan.files.single.date, '2026-10-18');
    expect(scan.files.single.captured.hour, 9);
  });

  test('preview applies templates, format folders and LRF rename', () async {
    final f = await Fixture.create();
    await f.put('one/a.JPG', [1, 2, 3]);
    await f.put('two/a.JPG', [4, 5, 6]);
    await f.put('a.LRF', [7]);
    f.settings.rules.renameLrf = true;
    f.settings.rules.filename = '{date}_{time}_{original}';
    final plan = await f.plan();
    expect(
      plan.entries.map((e) => e.destination.toLowerCase()).toSet().length,
      3,
    );
    expect(plan.entries.any((e) => e.destination.endsWith('_LRF.mp4')), isTrue);
    expect(
      plan.entries.every((e) => isWithin(f.destination, e.destination)),
      isTrue,
    );
  });

  test('original mode preserves the card subdirectories', () async {
    final f = await Fixture.create();
    await f.put('DCIM/100MEDIA/A001.MP4', [1]);
    f.settings.rules.mode = 'original';
    final plan = await f.plan();
    expect(
      plan.entries.single.destination,
      p.join(
        f.destination,
        safeSegment(f.settings.project),
        safeSegment(f.settings.device),
        'DCIM',
        '100MEDIA',
        'A001.MP4',
      ),
    );
  });

  test('invalid names, reserved names and path traversal are handled', () {
    expect(safeSegment('Sony:A7/IV'), 'Sony_A7_IV');
    expect(safeSegment('CON'), '_CON');
    expect(safeSegment('..'), '_');
    expect(safeSegment('a. '), 'a');
    expect(isWithin(r'C:\archive', r'C:\archive-other\a.JPG'), isFalse);
  });

  test('source and destination cannot overlap', () async {
    final f = await Fixture.create();
    await f.put('a.JPG', [1]);
    f.settings.destination = p.join(f.source, 'nested');
    await expectLater(f.plan(), throwsFormatException);
  });

  test('insufficient disk space is rejected before copy', () async {
    final f = await Fixture.create();
    await f.put('a.MP4', [1, 2]);
    final scan = await scanMedia(f.source);
    await expectLater(
      buildPlan(
        source: f.source,
        files: scan.files,
        settings: f.settings,
        availableBytesOverride: 1,
      ),
      throwsA(isA<FileSystemException>()),
    );
    expect(await Directory(f.destination).exists(), isFalse);
  });

  test('unknown naming fields fail before copying', () async {
    final f = await Fixture.create();
    await f.put('a.MP4', [1]);
    f.settings.rules.filename = '{unknown}';
    await expectLater(f.plan(), throwsFormatException);
  });

  test(
    'real copy preserves source, matches independent hash and saves manifest',
    () async {
      final f = await Fixture.create();
      final bytes = Uint8List.fromList(
        List.generate(1024 * 1024 + 17, (i) => (i * 37 + i ~/ 256) % 256),
      );
      final source = await f.put('DCIM/A001.MP4', bytes);
      final plan = await f.plan();
      final stages = <TransferActivity>[];
      final report = await runImport(plan, f.manifests, emit: stages.add);
      expect(report.status, 'completed');
      expect(report.entries.single.status, 'success');
      expect(
        sha256
            .convert(
              await File(report.entries.single.destination).readAsBytes(),
            )
            .toString(),
        sha256.convert(bytes).toString(),
      );
      expect(await source.readAsBytes(), bytes);
      expect(report.entries.single.sha256, sha256.convert(bytes).toString());
      expect(
        stages.map((e) => e.kind),
        containsAll(['copy', 'verify', 'manifest']),
      );
      expect(stages.every((e) => e.progress < 1), isTrue);
      for (var i = 1; i < stages.length; i++) {
        expect(
          stages[i].progress,
          greaterThanOrEqualTo(stages[i - 1].progress),
        );
      }
      final manifest =
          jsonDecode(await File(report.manifestPath).readAsString()) as Map;
      expect(manifest['status'], 'completed');
      expect(
        (await f.outputFiles()).any((e) => e.path.endsWith('.partial')),
        isFalse,
      );
    },
  );

  test('reimport skips only after confirming identical SHA-256', () async {
    final f = await Fixture.create();
    await f.put('a.JPG', utf8.encode('same content'));
    final plan = await f.plan();
    final first = await runImport(plan, f.manifests);
    final second = await runImport(plan, f.manifests);
    expect(second.entries.single.status, 'skipped');
    expect(second.entries.single.destination, first.entries.single.destination);
    expect(second.entries.single.sha256, first.entries.single.sha256);
  });

  test(
    'same-size conflicting contents never overwrite and repeat finds suffix',
    () async {
      final f = await Fixture.create();
      await f.put('a.MP4', utf8.encode('NEW!'));
      final plan = await f.plan();
      final existing = File(plan.entries.single.destination);
      await existing.parent.create(recursive: true);
      await existing.writeAsString('OLD!');
      final first = await runImport(plan, f.manifests);
      expect(await existing.readAsString(), 'OLD!');
      expect(first.entries.single.destination.endsWith('a_2.MP4'), isTrue);
      final second = await runImport(plan, f.manifests);
      expect(second.entries.single.status, 'skipped');
      expect(
        second.entries.single.destination,
        first.entries.single.destination,
      );
    },
  );

  test(
    'native publication refuses an existing destination and keeps both files',
    () async {
      final f = await Fixture.create();
      final source = await f.put('temporary.MP4', [1, 2, 3]);
      final target = await f.put('existing.MP4', [9, 8, 7]);
      expect(
        () => publishWithoutOverwrite(source.path, target.path),
        throwsA(isA<FileSystemException>()),
      );
      expect(await source.readAsBytes(), [1, 2, 3]);
      expect(await target.readAsBytes(), [9, 8, 7]);
    },
  );

  test(
    'verification corruption is a failure and its output is cleaned',
    () async {
      final f = await Fixture.create();
      await f.put('a.MP4', List.filled(1024 * 1024, 42));
      final plan = await f.plan();
      var changed = false;
      final report = await runImport(
        plan,
        f.manifests,
        emit: (activity) {
          if (activity.kind == 'verify' && !changed) {
            changed = true;
            File(plan.entries.single.destination)
                .writeAsBytesSync([0, 1, 2], flush: true);
          }
        },
      );
      expect(changed, isTrue);
      expect(report.status, 'failed');
      expect(report.entries.single.error, contains('SHA-256'));
      expect(await File(plan.entries.single.destination).exists(), isFalse);
      expect(await File(plan.entries.single.file.source).exists(), isTrue);
    },
  );

  test('cancelling during verification removes unverified output', () async {
    final f = await Fixture.create();
    await f.put('a.MP4', List.filled(1024 * 1024, 42));
    await f.put('b.JPG', [1, 2, 3]);
    final plan = await f.plan();
    final token = CancelToken();
    final report = await runImport(
      plan,
      f.manifests,
      cancel: token,
      emit: (activity) {
        if (activity.kind == 'verify') token.cancelled = true;
      },
    );
    expect(report.status, 'cancelled');
    expect(report.count('cancelled'), 2);
    expect((await f.outputFiles()).whereType<File>(), isEmpty);
  });

  test(
    'missing source produces partial results; selected failed item can retry',
    () async {
      final f = await Fixture.create();
      final missing = await f.put('a.JPG', [1, 2, 3]);
      await f.put('b.JPG', [4, 5, 6]);
      final plan = await f.plan();
      final modified = await missing.lastModified();
      await missing.delete();
      final report = await runImport(plan, f.manifests);
      expect(report.status, 'partial');
      expect(report.count('failed'), 1);
      expect(report.count('success'), 1);
      await missing.writeAsBytes([1, 2, 3]);
      await missing.setLastModified(modified);
      final failed = plan.entries
          .where((e) => e.file.source == missing.path)
          .toList();
      final retryPlan = ArchivePlan(
        id: uniqueId(),
        source: plan.source,
        root: plan.root,
        entries: failed,
        freeBytes: null,
        warnings: [],
      );
      final retry = await runImport(retryPlan, f.manifests);
      expect(retry.status, 'completed');
      expect(retry.count('success'), 1);
    },
  );

  test('source mutation after scan is rejected', () async {
    final f = await Fixture.create();
    final source = await f.put('a.JPG', [1, 2, 3]);
    final plan = await f.plan();
    await source.writeAsBytes([9, 9, 9, 9]);
    final report = await runImport(plan, f.manifests);
    expect(report.status, 'failed');
    expect(report.entries.single.error, contains('来源文件'));
  });

  test('manifest failure never reports all complete', () async {
    final f = await Fixture.create();
    await f.put('a.JPG', [1, 2, 3]);
    final obstacle = File(p.join(f.root.path, 'not-a-directory'));
    await obstacle.writeAsString('keep');
    final report = await runImport(await f.plan(), obstacle.path);
    expect(report.status, 'partial');
    expect(report.manifestError, isNotNull);
    expect(report.count('success'), 1);
  });

  test(
    'settings and history round trip without touching Electron config',
    () async {
      final f = await Fixture.create();
      final config = p.join(f.root.path, 'flutter-config');
      await saveSettings(config, f.settings);
      final loaded = await loadSettings(config);
      expect(loaded.toJson(), f.settings.toJson());
      await f.put('a.JPG', [1, 2]);
      await runImport(await f.plan(), p.join(config, 'manifests'));
      final history = await loadHistory(config);
      expect(history.length, 1);
      expect(history.single.status, 'completed');
    },
  );

  test('batch grouping respects date, gap and stable ordering', () async {
    final f = await Fixture.create();
    final a = await f.put('a.JPG', [1]);
    final b = await f.put('b.JPG', [2]);
    final c = await f.put('c.JPG', [3]);
    await a.setLastModified(DateTime(2026, 10, 18, 9));
    await b.setLastModified(DateTime(2026, 10, 18, 9, 30));
    await c.setLastModified(DateTime(2026, 10, 18, 12));
    final files = (await scanMedia(f.source)).files;
    expect(buildBatches(files, 90).map((e) => e.files.length).toList(), [2, 1]);
  });

  test('isolate worker runs real scan, plan and import', () async {
    final f = await Fixture.create();
    await f.put('a.MP4', List.filled(1024 * 1024, 23));
    final worker = TaskWorker();
    final scan = await worker.run<ScanResult>('scan', {'source': f.source});
    final plan = await worker.run<ArchivePlan>('plan', {
      'source': scan.root,
      'files': scan.files,
      'settings': f.settings,
    });
    final stages = <TransferActivity>[];
    final report = await worker.run<ImportReport>('import', {
      'plan': plan,
      'manifests': f.manifests,
    }, onActivity: stages.add);
    expect(report.status, 'completed');
    expect(stages.map((e) => e.kind), contains('verify'));
    expect(worker.active, isFalse);
  });
}
