import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:exif/exif.dart';
import 'package:path/path.dart' as p;

import 'models.dart';
import 'copy_adapters.dart';
import 'windows_io.dart';
import 'storage_paths.dart';

typedef ActivityCallback = void Function(TransferActivity activity);

class CancelToken {
  bool cancelled = false;
  void check() {
    if (cancelled) throw const TaskCancelled();
  }
}

class TaskCancelled implements Exception {
  const TaskCancelled();
  @override
  String toString() => '任务已取消';
}

String uniqueId() {
  final random = Random.secure();
  final data = List<int>.generate(16, (_) => random.nextInt(256));
  return data.map((n) => n.toRadixString(16).padLeft(2, '0')).join();
}

const _photos = {
  'JPG',
  'JPEG',
  'PNG',
  'HEIC',
  'TIF',
  'TIFF',
  'ARW',
  'DNG',
  'CR2',
  'CR3',
  'NEF',
  'RAF',
  'RW2',
  'ORF',
};
const _videos = {'MP4', 'MOV', 'MTS', 'M2TS', 'MXF', 'AVI', 'INSV'};
const _sidecars = {'XML', 'SRT', 'XMP', 'THM'};

String? classify(String relative) {
  final ext = p.extension(relative).replaceFirst('.', '').toUpperCase();
  if (ext == 'LRF' ||
      (_videos.contains(ext) &&
          RegExp(
            r'(^|[\\/])(SUB|PROXY)([\\/]|$)',
            caseSensitive: false,
          ).hasMatch(relative))) {
    return 'proxy';
  }
  if (_photos.contains(ext)) return 'photo';
  if (_videos.contains(ext)) return 'video';
  if (_sidecars.contains(ext)) return 'sidecar';
  return null;
}

String safeSegment(String value) {
  var clean = value
      .trim()
      .replaceAll(RegExp(r'[<>:"/\\|?*\x00-\x1f]'), '_')
      .replaceAll(RegExp(r'[. ]+$'), '');
  if (clean.length > 110) clean = clean.substring(0, 110);
  if (RegExp(
    r'^(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)',
    caseSensitive: false,
  ).hasMatch(clean)) {
    clean = '_$clean';
  }
  return clean.isEmpty || clean == '.' || clean == '..' ? '_' : clean;
}

bool isWithin(String root, String candidate) {
  final a = p.normalize(p.absolute(storagePath(root))).toLowerCase();
  final b = p.normalize(p.absolute(storagePath(candidate))).toLowerCase();
  return p.equals(a, b) || p.isWithin(a, b);
}

Future<void> assertSafePath(String target) async {
  var current = p.normalize(p.absolute(storagePath(target)));
  while (true) {
    if (isReparsePoint(current)) {
      throw FileSystemException('路径包含符号链接或目录联接，请选择真实目录', current);
    }
    final parent = p.dirname(current);
    if (parent == current) return;
    current = parent;
  }
}

Future<String> _nearestExisting(String target) async {
  var current = p.normalize(p.absolute(storagePath(target)));
  await ensureNetworkShare(current);
  while (await FileSystemEntity.type(current, followLinks: false) ==
      FileSystemEntityType.notFound) {
    final parent = p.dirname(current);
    if (parent == current) throw FileSystemException('找不到目标磁盘或网络共享', target);
    current = parent;
  }
  if (await FileSystemEntity.type(current) != FileSystemEntityType.directory) {
    throw FileSystemException('目标路径的已有部分不是文件夹', current);
  }
  return current;
}

Future<int?> _quickTimeDate(String path, int size) async {
  final file = await File(path).open();
  try {
    Future<int?> search(int start, int end, int depth) async {
      if (depth > 3) return null;
      var offset = start;
      for (var atom = 0; atom < 5000 && offset + 8 <= end; atom++) {
        await file.setPosition(offset);
        final bytes = await file.read(min(32, end - offset));
        if (bytes.length < 8) break;
        final data = ByteData.sublistView(bytes);
        var length = data.getUint32(0);
        final type = String.fromCharCodes(bytes.sublist(4, 8));
        var header = 8;
        if (length == 1) {
          if (bytes.length < 16) break;
          length = data.getUint64(8);
          header = 16;
        } else if (length == 0) {
          length = end - offset;
        }
        if (length < header || offset + length > end) break;
        if (type == 'moov') {
          final found = await search(
            offset + header,
            offset + length,
            depth + 1,
          );
          if (found != null) return found;
        }
        if (type == 'mvhd' && bytes.length >= header + 12) {
          final version = bytes[header];
          if (version != 0 && version != 1) return null;
          final seconds = version == 1
              ? data.getUint64(header + 4)
              : data.getUint32(header + 4);
          final ms = (seconds - 2082844800) * 1000;
          if (seconds > 0 &&
              ms >= 0 &&
              ms < DateTime.now().millisecondsSinceEpoch + 366 * 86400000) {
            return ms;
          }
        }
        offset += length;
      }
      return null;
    }

    return await search(0, size, 0);
  } finally {
    await file.close();
  }
}

Future<({int? time, String? model})> _photoMetadata(String source) async {
  // Bound metadata memory even for multi-gigabyte RAW files. Containers whose
  // EXIF lies beyond this prefix retain an explicitly labelled fallback.
  final handle = await File(source).open();
  try {
    final prefix = await handle.read(2 * 1024 * 1024);
    final tags = await readExifFromBytes(prefix, details: false);
    final text =
        (tags['EXIF DateTimeOriginal'] ?? tags['EXIF DateTimeDigitized'])
            ?.printable;
    int? ms;
    final match = text == null
        ? null
        : RegExp(r'^(\d{4}):(\d{2}):(\d{2}) (\d{2}):(\d{2}):(\d{2})')
              .firstMatch(text);
    if (match != null) {
      final parts = List.generate(6, (i) => int.parse(match.group(i + 1)!));
      final date = DateTime(
        parts[0],
        parts[1],
        parts[2],
        parts[3],
        parts[4],
        parts[5],
      );
      if (date.year == parts[0] &&
          date.month == parts[1] &&
          date.day == parts[2] &&
          date.hour == parts[3] &&
          date.minute == parts[4] &&
          date.second == parts[5] &&
          date.year >= 1970) {
        ms = date.millisecondsSinceEpoch;
      }
    }
    return (time: ms, model: tags['Image Model']?.printable);
  } finally {
    await handle.close();
  }
}

Future<ScanResult> scanMedia(
  String source, {
  CancelToken? cancel,
  ActivityCallback? emit,
}) async {
  final token = cancel ?? CancelToken();
  source = storagePath(source);
  if (Platform.isWindows) validateWindowsStoragePath(source);
  await ensureNetworkShare(source);
  await assertSafePath(source);
  final String root;
  try {
    root = storagePath(await Directory(source).resolveSymbolicLinks());
  } on FileSystemException catch (error) {
    throw FileSystemException(
      storageErrorMessage(error, source, role: '无法读取素材来源'),
      source,
      error.osError,
    );
  }
  final files = <MediaFile>[];
  final warnings = <String>[];
  final clock = Stopwatch()..start();
  Future<void> walk(Directory directory) async {
    token.check();
    List<FileSystemEntity> items;
    try {
      items = await directory.list(followLinks: false).toList();
    } catch (error) {
      if (directory.path == root) {
        throw FileSystemException(
          storageErrorMessage(error, root, role: '无法扫描素材来源'),
          root,
        );
      }
      warnings.add(storageErrorMessage(error, directory.path, role: '无法读取目录'));
      return;
    }
    for (final item in items) {
      token.check();
      final name = p.basename(item.path);
      if (name.startsWith('.') ||
          name == 'System Volume Information' ||
          name == r'$RECYCLE.BIN' ||
          item is Link ||
          isReparsePoint(item.path)) {
        continue;
      }
      if (item is Directory) {
        await walk(item);
        continue;
      }
      final relative = p.relative(item.path, from: root);
      final category = classify(relative);
      if (item is! File || category == null) continue;
      try {
        final stat = await item.stat();
        var captured = stat.modified.millisecondsSinceEpoch;
        var dateSource = 'modified';
        String? model;
        try {
          if (category == 'photo') {
            final metadata = await _photoMetadata(item.path);
            model = metadata.model;
            if (metadata.time != null) {
              captured = metadata.time!;
              dateSource = 'exif';
            }
          } else if ({
            '.mp4',
            '.mov',
            '.lrf',
          }.contains(p.extension(item.path).toLowerCase())) {
            final time = await _quickTimeDate(item.path, stat.size);
            if (time != null) {
              captured = time;
              dateSource = 'quicktime';
            }
          }
        } catch (_) {
          // Unsupported or damaged metadata does not block byte-for-byte import.
        }
        files.add(
          MediaFile(
            id: sha256
                .convert(utf8.encode(item.path))
                .toString()
                .substring(0, 24),
            source: item.path,
            relative: relative,
            size: stat.size,
            modifiedMs: stat.modified.millisecondsSinceEpoch,
            capturedMs: captured,
            dateSource: dateSource,
            category: category,
            model: model,
          ),
        );
      } catch (error) {
        warnings.add('无法读取文件 ${item.path}：$error');
      }
      if (clock.elapsedMilliseconds > 120) {
        emit?.call(
          TransferActivity(
            kind: 'scan',
            current: item.path,
            count: files.length,
          ),
        );
        clock.reset();
      }
      if (files.length > 150000) {
        throw const FileSystemException('单次最多扫描 150,000 个素材，请缩小来源目录');
      }
    }
  }

  await walk(Directory(root));
  token.check();
  String key(MediaFile file) => p
      .join(p.dirname(file.source), p.basenameWithoutExtension(file.name))
      .toLowerCase();
  final primary = {
    for (final file in files)
      if (file.dateSource != 'modified' &&
          (file.category == 'photo' || file.category == 'video'))
        key(file): file,
  };
  for (final file in files) {
    if (file.dateSource == 'modified' &&
        (file.category == 'proxy' || file.category == 'sidecar')) {
      final related = primary[key(file)];
      if (related != null) {
        file.capturedMs = related.capturedMs;
        file.dateSource = 'related';
      }
    }
  }
  files.sort((a, b) {
    final time = a.capturedMs.compareTo(b.capturedMs);
    return time == 0 ? a.relative.compareTo(b.relative) : time;
  });
  return ScanResult(root, files, warnings);
}

String outputRelative(MediaFile file, AppSettings settings) {
  final rules = settings.rules;
  final renameLrf = rules.renameLrf && file.ext == 'LRF';
  final extension = renameLrf ? '.mp4' : p.extension(file.name);
  final original =
      p.basenameWithoutExtension(file.name) + (renameLrf ? '_LRF' : '');
  var filename = rules.filename.trim();
  final date = file.captured;
  if (filename.isEmpty) {
    filename = original;
  } else {
    final fields = {
      'date': file.date,
      'time': '${two(date.hour)}${two(date.minute)}${two(date.second)}',
      'model': file.model ?? settings.device,
      'original': original,
    };
    filename = filename.replaceAllMapped(
      RegExp(r'\{(date|time|model|original)\}'),
      (match) => fields[match.group(1)]!,
    );
    if (RegExp(r'[{}]').hasMatch(filename)) {
      throw const FormatException('文件名模板仅支持 {date}、{time}、{model}、{original}');
    }
  }
  filename = safeSegment(filename) + extension;
  final format = switch (file.category) {
    'photo' => rules.separatePhotos ? file.ext : 'PHOTO',
    'video' => 'VIDEO',
    'proxy' =>
      rules.separateSidecars ? (file.ext == 'LRF' ? 'LRF' : 'PROXY') : 'VIDEO',
    _ => rules.separateSidecars ? file.ext : 'OTHER',
  };
  final sourceDir = p.dirname(file.relative);
  final originalParts = sourceDir == '.'
      ? <String>[]
      : p.split(sourceDir).map(safeSegment).toList();
  if (rules.mode == 'original') {
    return p.joinAll([
      safeSegment(settings.project),
      safeSegment(settings.device),
      ...originalParts,
      filename,
    ]);
  }
  final pieces = <String>[];
  for (final layer in rules.layers) {
    switch (layer) {
      case 'project':
        pieces.add(safeSegment(settings.project));
      case 'device':
        pieces.add(safeSegment(settings.device));
      case 'date':
        pieces.add(file.date);
      case 'original':
        pieces.addAll(originalParts);
      case 'format':
        pieces.add(format);
    }
  }
  if (!rules.layers.contains('format')) pieces.add(format);
  return p.joinAll([...pieces, filename]);
}

Future<ArchivePlan> buildPlan({
  required String source,
  required List<MediaFile> files,
  required AppSettings settings,
  int? availableBytesOverride,
}) async {
  source = storagePath(source);
  final destinationRoot = storagePath(settings.destination);
  if (!p.isAbsolute(destinationRoot) || settings.destination.trim().isEmpty) {
    throw const FormatException('请选择绝对路径作为目标素材库');
  }
  if (Platform.isWindows) {
    validateWindowsStoragePath(source);
    validateWindowsStoragePath(destinationRoot);
  }
  if (settings.project.trim().isEmpty || settings.device.trim().isEmpty) {
    throw const FormatException('请填写项目名称和设备名称');
  }
  if (files.isEmpty) throw const FormatException('请至少选择一个素材');
  await ensureNetworkShare(source);
  await ensureNetworkShare(destinationRoot);
  await assertSafePath(source);
  final canonicalSource = storagePath(
    await Directory(source).resolveSymbolicLinks(),
  );
  final root = p.normalize(p.absolute(destinationRoot));
  await assertSafePath(root);
  final existing = await _nearestExisting(root);
  final resolvedExisting = storagePath(
    await Directory(existing).resolveSymbolicLinks(),
  );
  final canonicalRoot = p.join(
    resolvedExisting,
    p.relative(root, from: existing),
  );
  if (isWithin(canonicalSource, canonicalRoot) ||
      isWithin(canonicalRoot, canonicalSource)) {
    throw const FormatException('素材来源与目标不能相同或互相包含');
  }
  final entries = <PlannedFile>[];
  final warnings = <String>[];
  final seen = <String>{};
  if (safeSegment(settings.project) != settings.project.trim() ||
      safeSegment(settings.device) != settings.device.trim()) {
    warnings.add('项目名或设备名中的 Windows 无效字符已替换为下划线');
  }
  for (final file in files) {
    if (!isWithin(canonicalSource, file.source) ||
        p.isAbsolute(file.relative) ||
        !isWithin(canonicalSource, p.join(canonicalSource, file.relative))) {
      throw const FormatException('素材路径超出了来源目录，请重新扫描');
    }
    final preferred = p.join(root, outputRelative(file, settings));
    var destination = preferred;
    var suffix = 2;
    while (seen.contains(destination.toLowerCase())) {
      destination = _suffix(preferred, suffix++);
    }
    if (!isWithin(root, destination)) {
      throw const FormatException('目标路径超出了素材库');
    }
    if (destination.length > 245) {
      throw FormatException('目标路径过长，请缩短目录或命名模板：$destination');
    }
    await assertSafePath(destination);
    seen.add(destination.toLowerCase());
    if (destination != preferred) {
      warnings.add('同批同名文件已分配序号：${p.basename(destination)}');
    }
    entries.add(PlannedFile(file, destination));
  }
  final free = availableBytesOverride ?? diskSpace(existing)?.free;
  final total = entries.fold(0, (sum, e) => sum + e.file.size);
  if (free != null && total + 1024 * 1024 > free) {
    throw const FileSystemException('目标磁盘空间不足，请更换目标目录或减少素材');
  }
  if (free == null) warnings.add('无法获取可用空间，写入时仍会检测空间不足');
  return ArchivePlan(
    id: uniqueId(),
    source: canonicalSource,
    root: root,
    entries: entries,
    freeBytes: free,
    warnings: warnings,
    copyMode: settings.copyMode,
    externalFastCopyPath: settings.externalFastCopyPath,
  );
}

String _suffix(String path, int number) => p.join(
  p.dirname(path),
  '${p.basenameWithoutExtension(path)}_$number${p.extension(path)}',
);

class _DigestSink implements Sink<Digest> {
  Digest? digest;
  @override
  void add(Digest data) => digest = data;
  @override
  void close() {}
}

Future<String> hashFile(
  String path, {
  CancelToken? cancel,
  void Function(int bytes)? progress,
}) async {
  final sink = _DigestSink();
  final hash = sha256.startChunkedConversion(sink);
  var count = 0;
  try {
    await for (final bytes in File(path).openRead()) {
      cancel?.check();
      hash.add(bytes);
      count += bytes.length;
      progress?.call(count);
    }
    cancel?.check();
  } finally {
    hash.close();
  }
  return sink.digest.toString();
}

Future<void> _assertSource(MediaFile file, FileStat expected) async {
  final after = await File(file.source).stat();
  if (after.type != FileSystemEntityType.file ||
      after.size != expected.size ||
      after.modified != expected.modified) {
    throw FileSystemException('来源文件在任务期间发生变化，请重新扫描', file.source);
  }
}

Future<void> _atomicJson(String path, Map<String, dynamic> content) async {
  await Directory(p.dirname(path)).create(recursive: true);
  final temporary = '$path.${uniqueId()}.tmp';
  try {
    await File(temporary).writeAsString(
      const JsonEncoder.withIndent('  ').convert(content),
      flush: true,
    );
    await File(temporary).rename(path);
  } finally {
    if (await File(temporary).exists()) await File(temporary).delete();
  }
}

Future<ImportReport> runImport(
  ArchivePlan plan,
  String manifestDirectory, {
  CancelToken? cancel,
  ActivityCallback? emit,
}) async {
  final token = cancel ?? CancelToken();
  final report = ImportReport(
    id: uniqueId(),
    started: DateTime.now().toUtc().toIso8601String(),
    root: plan.root,
    copyMode: plan.copyMode,
    externalFastCopyPath: plan.externalFastCopyPath,
  );
  final elapsed = Stopwatch()..start();
  var lastEmit = -200;
  var doneBytes = 0;
  var transferredBytes = 0;
  var completedUnits = 0.0;
  var lastProgress = 0.0;
  final totalUnits = plan.entries.fold<double>(
    0,
    (sum, entry) => sum + max(1, entry.file.size),
  );

  await checkCopyEngine(plan.copyMode, plan.externalFastCopyPath);
  emit?.call(
    TransferActivity(
      kind: 'log',
      message: '复制引擎：${copyModeLabel(plan.copyMode)}；最终内容校验：SHA-256',
    ),
  );

  void send(
    String kind,
    int index,
    String current,
    int bytes,
    int size, {
    String? message,
    bool force = false,
  }) {
    if (!force && elapsed.elapsedMilliseconds - lastEmit < 100) return;
    lastEmit = elapsed.elapsedMilliseconds;
    final fraction = size == 0 ? 0.0 : (bytes / size).clamp(0.0, 1.0);
    final weight = max(1, size);
    final active = switch (kind) {
      'copy' => fraction * 0.7 * weight,
      'verify' => (0.7 + fraction * 0.3) * weight,
      'compare' => fraction * weight,
      _ => 0.0,
    };
    final value = totalUnits == 0
        ? 0.0
        : ((completedUnits + active) / totalUnits).clamp(0.0, 0.99);
    lastProgress = max(lastProgress, value);
    emit?.call(
      TransferActivity(
        kind: kind,
        current: current,
        index: index,
        count: plan.entries.length,
        fileBytes: bytes,
        fileTotal: size,
        doneBytes: doneBytes,
        totalBytes: plan.totalBytes,
        speed:
            transferredBytes / max(0.001, elapsed.elapsedMilliseconds / 1000),
        progress: lastProgress,
        message: message,
      ),
    );
  }

  for (var index = 0; index < plan.entries.length; index++) {
    final entry = plan.entries[index];
    final media = entry.file;
    var destination = entry.destination;
    String? ownedDestination;
    String? temporary;
    Directory? stage;
    try {
      token.check();
      if (!isWithin(plan.root, destination)) {
        throw const FormatException('目标路径不在素材库中');
      }
      await assertSafePath(media.source);
      final canonical = storagePath(
        await File(media.source).resolveSymbolicLinks(),
      );
      if (!isWithin(plan.source, canonical)) {
        throw const FormatException('素材位置发生变化，请重新扫描');
      }
      final before = await File(media.source).stat();
      if (before.type != FileSystemEntityType.file ||
          before.size != media.size ||
          before.modified.millisecondsSinceEpoch != media.modifiedMs) {
        throw const FileSystemException('来源文件已变化或无法读取，请重新扫描');
      }
      await assertSafePath(p.dirname(destination));
      await Directory(p.dirname(destination)).create(recursive: true);
      await assertSafePath(p.dirname(destination));
      final preferred = destination;
      var suffix = 2;
      String? sourceHash;
      var duplicate = false;
      while (await FileSystemEntity.type(destination, followLinks: false) !=
          FileSystemEntityType.notFound) {
        token.check();
        final existingType = await FileSystemEntity.type(
          destination,
          followLinks: false,
        );
        if (existingType == FileSystemEntityType.file &&
            !isReparsePoint(destination) &&
            (await File(destination).stat()).size == media.size) {
          send('compare', index, media.name, 0, media.size, force: true);
          sourceHash ??= await hashFile(
            media.source,
            cancel: token,
            progress: (n) => send('compare', index, media.name, n, media.size),
          );
          final existingHash = await hashFile(destination, cancel: token);
          if (sourceHash == existingHash) {
            duplicate = true;
            break;
          }
        }
        if (suffix > 10000) throw const FileSystemException('同名文件过多，请调整规则');
        destination = _suffix(preferred, suffix++);
      }
      if (duplicate) {
        await _assertSource(media, before);
        report.entries.add(
          FileRecord(
            source: media.source,
            destination: destination,
            size: media.size,
            status: 'skipped',
            sha256: sourceHash,
          ),
        );
      } else {
        final free = diskSpace(p.dirname(destination))?.free;
        if (free != null && free < media.size + 1024 * 1024) {
          throw const FileSystemException('目标磁盘空间不足');
        }
        var copied = 0;
        send('copy', index, media.name, 0, media.size, force: true);
        if (plan.copyMode == copyModeDart) {
          temporary = p.join(
            p.dirname(destination),
            '.cam-${uniqueId()}.partial',
          );
          await File(temporary).create(exclusive: true);
          final writer = await File(temporary).open(mode: FileMode.writeOnly);
          final hashSink = _DigestSink();
          final hash = sha256.startChunkedConversion(hashSink);
          try {
            await for (final chunk in File(media.source).openRead()) {
              token.check();
              hash.add(chunk);
              await writer.writeFrom(chunk);
              copied += chunk.length;
              transferredBytes += chunk.length;
              send('copy', index, media.name, copied, media.size);
            }
            await writer.flush();
          } finally {
            hash.close();
            await writer.close();
          }
          sourceHash = hashSink.digest.toString();
        } else {
          // Only a new task-owned directory is ever exposed to FastCopy.
          stage = await Directory(p.dirname(destination))
              .createTemp('.cam-stage-');
          send(
            'sourceHash',
            index,
            media.name,
            0,
            media.size,
            message: '正在读取来源 SHA-256；${copyModeLabel(plan.copyMode)}',
            force: true,
          );
          sourceHash ??= await hashFile(
            media.source,
            cancel: token,
            progress: (n) =>
                send('sourceHash', index, media.name, n, media.size),
          );
          token.check();
          send(
            'copy',
            index,
            media.name,
            0,
            media.size,
            message: plan.copyMode == copyModeExternal
                ? '外部 FastCopy 正在复制（无实时字节计数，完成后由 CAM 校验）'
                : '内置 FastCopy 正在复制及校验',
            force: true,
          );
          var previousCopied = 0;
          final native = await copyWithNativeEngine(
            mode: plan.copyMode,
            externalPath: plan.externalFastCopyPath,
            source: media.source,
            stage: stage.path,
            size: media.size,
            cancelled: () => token.cancelled,
            progress: (kind, n) {
              if (kind == 'copy' && n > previousCopied) {
                transferredBytes += n - previousCopied;
                previousCopied = n;
              }
              send(kind, index, media.name, n, media.size);
            },
          );
          token.check();
          if (native.verifiedHash != null &&
              native.verifiedHash != sourceHash) {
            throw const FileSystemException('FastCopy 校验值与 CAM 来源 SHA-256 不一致');
          }
          temporary = p.join(stage.path, media.name);
          await assertSafePath(temporary);
          copied = await File(temporary).length();
        }
        token.check();
        await _assertSource(media, before);
        if (copied != media.size) throw const FileSystemException('复制字节数不一致');
        await assertSafePath(p.dirname(destination));
        publishWithoutOverwrite(temporary, destination);
        ownedDestination = destination;
        temporary = null;
        token.check();
        send('verify', index, media.name, 0, media.size, force: true);
        final destinationHash = await hashFile(
          destination,
          cancel: token,
          progress: (n) => send('verify', index, media.name, n, media.size),
        );
        if (sourceHash != destinationHash) {
          throw const FileSystemException('SHA-256 内容校验失败');
        }
        await File(destination).setLastModified(before.modified);
        report.entries.add(
          FileRecord(
            source: media.source,
            destination: destination,
            size: media.size,
            status: 'success',
            sha256: destinationHash,
          ),
        );
        ownedDestination = null;
      }
    } catch (error) {
      final cleanup = <String>[];
      if (ownedDestination != null) {
        try {
          await File(ownedDestination).delete();
        } catch (cleanupError) {
          cleanup.add('未完成文件无法清理：$ownedDestination（$cleanupError）');
        }
      }
      if (temporary != null) {
        try {
          await File(temporary).delete();
          temporary = null;
        } catch (cleanupError) {
          cleanup.add('临时文件无法清理：$temporary（$cleanupError）');
        }
      }
      report.entries.add(
        FileRecord(
          source: media.source,
          destination: destination,
          size: media.size,
          status: token.cancelled ? 'cancelled' : 'failed',
          error: [
            storageErrorMessage(error, media.source),
            if (isUncPath(destination))
              storageErrorMessage(error, destination, role: '目标位置'),
            ...cleanup,
          ].join('\n'),
        ),
      );
    } finally {
      if (stage != null) {
        try {
          // This exact directory was created above; never clean a computed root.
          await assertSafePath(stage.path);
          await stage.delete(recursive: true);
        } catch (error) {
          emit?.call(
            TransferActivity(
              kind: 'log',
              message: '暂存目录未能清理，请检查 ${stage.path}：$error',
            ),
          );
        }
      }
    }
    doneBytes += media.size;
    completedUnits += max(1, media.size);
    final record = report.entries.last;
    send(
      'log',
      index + 1,
      media.name,
      0,
      0,
      message:
          '${reportLabel(record.status)} · ${media.name}'
          '${record.error == null ? '' : ' · ${record.error}'}',
      force: true,
    );
    if (token.cancelled) {
      for (final rest in plan.entries.skip(index + 1)) {
        report.entries.add(
          FileRecord(
            source: rest.file.source,
            destination: rest.destination,
            size: rest.file.size,
            status: 'cancelled',
            error: '任务已取消，尚未处理',
          ),
        );
      }
      break;
    }
  }
  report.finished = DateTime.now().toUtc().toIso8601String();
  final verified = report.count('success') + report.count('skipped');
  report.status = token.cancelled
      ? 'cancelled'
      : verified == plan.entries.length && plan.entries.isNotEmpty
      ? 'completed'
      : verified > 0
      ? 'partial'
      : 'failed';
  send('manifest', plan.entries.length, '', 0, 0, force: true);
  report.manifestPath = p.join(manifestDirectory, '${report.id}.json');
  try {
    await _atomicJson(report.manifestPath, report.toJson());
  } catch (error) {
    report.manifestError = '导入清单保存失败：$error';
    report.manifestPath = '';
    if (report.status == 'completed') report.status = 'partial';
  }
  return report;
}

Future<void> saveSettings(String root, AppSettings settings) =>
    _atomicJson(p.join(root, 'settings.json'), settings.toJson());

Future<AppSettings> loadSettings(String root) async {
  final path = p.join(root, 'settings.json');
  if (!await File(path).exists()) return AppSettings();
  return AppSettings.fromJson(
    jsonDecode(await File(path).readAsString()) as Map<String, dynamic>,
  );
}

Future<List<ImportReport>> loadHistory(String root) async {
  final directory = Directory(p.join(root, 'manifests'));
  if (!await directory.exists()) return [];
  final reports = <ImportReport>[];
  await for (final file in directory.list(followLinks: false)) {
    if (file is! File || !file.path.endsWith('.json')) continue;
    try {
      reports.add(
        ImportReport.fromJson(
          jsonDecode(await file.readAsString()) as Map<String, dynamic>,
        ),
      );
    } catch (_) {
      // One malformed historical record must not block the current task.
    }
  }
  reports.sort((a, b) => b.started.compareTo(a.started));
  return reports.take(100).toList();
}
