import 'dart:io';

import 'package:path/path.dart' as p;

const appVersion = '2.2.0';
const themeModeSystem = 'system';
const themeModeLight = 'light';
const themeModeDark = 'dark';
const themeModeLabels = {
  themeModeSystem: '跟随系统',
  themeModeLight: '浅色',
  themeModeDark: '深色',
};
const copyModeDart = 'dart';
const copyModeExternal = 'externalFastCopy';
const copyModeEmbedded = 'embeddedFastCopy';
const copyModeLabels = {
  copyModeDart: 'CAM 标准复制',
  copyModeExternal: '调用外部 FastCopy',
  copyModeEmbedded: 'CAM 内置 FastCopy 核心',
};
String copyModeLabel(String mode) => copyModeLabels[mode] ?? 'CAM 标准复制';
const categoryLabels = {
  'photo': '照片 / RAW',
  'video': '视频',
  'proxy': '代理',
  'sidecar': '附属文件',
};
const layerLabels = {
  'project': '项目名称',
  'device': '设备名称',
  'date': '拍摄日期',
  'original': '原始目录',
  'format': '文件格式',
};

class ArchiveRules {
  String mode;
  List<String> layers;
  bool separatePhotos;
  bool separateSidecars;
  bool renameLrf;
  String filename;

  ArchiveRules({
    this.mode = 'organized',
    List<String>? layers,
    this.separatePhotos = true,
    this.separateSidecars = true,
    this.renameLrf = false,
    this.filename = '',
  }) : layers = layers ?? ['project', 'device', 'date'];

  factory ArchiveRules.fromJson(Map<String, dynamic> json) => ArchiveRules(
    mode: json['mode'] == 'original' ? 'original' : 'organized',
    layers: ((json['layers'] as List?) ?? ['project', 'device', 'date'])
        .whereType<String>()
        .where(layerLabels.containsKey)
        .toSet()
        .toList(),
    separatePhotos: json['separatePhotos'] != false,
    separateSidecars: json['separateSidecars'] != false,
    renameLrf: json['renameLrf'] == true,
    filename: json['filename'] as String? ?? '',
  );

  Map<String, dynamic> toJson() => {
    'mode': mode,
    'layers': layers,
    'separatePhotos': separatePhotos,
    'separateSidecars': separateSidecars,
    'renameLrf': renameLrf,
    'filename': filename,
  };
}

class AppSettings {
  String destination;
  String project;
  String device;
  int gapMinutes;
  List<String> categories;
  ArchiveRules rules;
  bool sound;
  Map<String, String> bindings;
  String copyMode;
  String externalFastCopyPath;
  String themeMode;

  AppSettings({
    this.destination = '',
    this.project = '',
    this.device = '',
    this.gapMinutes = 90,
    List<String>? categories,
    ArchiveRules? rules,
    this.sound = true,
    Map<String, String>? bindings,
    this.copyMode = copyModeDart,
    this.externalFastCopyPath = '',
    this.themeMode = themeModeSystem,
  }) : categories = categories ?? categoryLabels.keys.toList(),
       rules = rules ?? ArchiveRules(),
       bindings = bindings ?? {};

  factory AppSettings.fromJson(Map<String, dynamic> json) => AppSettings(
    destination: json['destination'] as String? ?? '',
    project: json['project'] as String? ?? '',
    device: json['device'] as String? ?? '',
    gapMinutes: ((json['gapMinutes'] as num?)?.toInt() ?? 90).clamp(1, 1440),
    categories: ((json['categories'] as List?) ?? categoryLabels.keys.toList())
        .whereType<String>()
        .where(categoryLabels.containsKey)
        .toSet()
        .toList(),
    rules: ArchiveRules.fromJson(
      Map<String, dynamic>.from(json['rules'] as Map? ?? {}),
    ),
    sound: json['sound'] != false,
    bindings: Map<String, String>.from(json['bindings'] as Map? ?? {}),
    copyMode: copyModeLabels.containsKey(json['copyMode'])
        ? json['copyMode'] as String
        : copyModeDart,
    externalFastCopyPath: json['externalFastCopyPath'] as String? ?? '',
    themeMode: themeModeLabels.containsKey(json['themeMode'])
        ? json['themeMode'] as String
        : themeModeSystem,
  );

  AppSettings copy() => AppSettings.fromJson(toJson());
  Map<String, dynamic> toJson() => {
    'destination': destination,
    'project': project,
    'device': device,
    'gapMinutes': gapMinutes,
    'categories': categories,
    'rules': rules.toJson(),
    'sound': sound,
    'bindings': bindings,
    'copyMode': copyMode,
    'externalFastCopyPath': externalFastCopyPath,
    'themeMode': themeMode,
  };
}

class MediaFile {
  final String id;
  final String source;
  final String relative;
  final int size;
  final int modifiedMs;
  int capturedMs;
  String dateSource;
  final String category;
  final String? model;

  MediaFile({
    required this.id,
    required this.source,
    required this.relative,
    required this.size,
    required this.modifiedMs,
    required this.capturedMs,
    required this.dateSource,
    required this.category,
    this.model,
  });

  String get name => p.basename(source);
  String get ext => p.extension(source).replaceFirst('.', '').toUpperCase();
  DateTime get captured => DateTime.fromMillisecondsSinceEpoch(capturedMs);
  String get date => dateKey(captured);
  String get dateLabel => switch (dateSource) {
    'exif' => 'EXIF 拍摄时间',
    'quicktime' => 'QuickTime 创建时间',
    'related' => '关联主素材拍摄时间',
    _ => '文件修改时间（备用）',
  };
}

class ScanResult {
  final String root;
  final List<MediaFile> files;
  final List<String> warnings;
  ScanResult(this.root, this.files, this.warnings);
  int get totalBytes => files.fold(0, (sum, file) => sum + file.size);
}

class PlannedFile {
  final MediaFile file;
  final String destination;
  PlannedFile(this.file, this.destination);
}

class ArchivePlan {
  final String id;
  final String source;
  final String root;
  final List<PlannedFile> entries;
  final int? freeBytes;
  final List<String> warnings;
  final String copyMode;
  final String externalFastCopyPath;
  ArchivePlan({
    required this.id,
    required this.source,
    required this.root,
    required this.entries,
    required this.freeBytes,
    required this.warnings,
    this.copyMode = copyModeDart,
    this.externalFastCopyPath = '',
  });
  int get totalBytes => entries.fold(0, (sum, entry) => sum + entry.file.size);
}

class FileRecord {
  final String source;
  final String destination;
  final int size;
  final String status;
  final String? sha256;
  final String? error;
  FileRecord({
    required this.source,
    required this.destination,
    required this.size,
    required this.status,
    this.sha256,
    this.error,
  });
  Map<String, dynamic> toJson() => {
    'source': source,
    'destination': destination,
    'size': size,
    'status': status,
    if (sha256 != null) 'sha256': sha256,
    if (error != null) 'error': error,
  };
  factory FileRecord.fromJson(Map<String, dynamic> json) => FileRecord(
    source: json['source'] as String,
    destination: json['destination'] as String,
    size: (json['size'] as num).toInt(),
    status: json['status'] as String,
    sha256: json['sha256'] as String?,
    error: json['error'] as String?,
  );
}

class ImportReport {
  final String id;
  final String started;
  String finished;
  String status;
  final String root;
  final List<FileRecord> entries;
  String manifestPath;
  String? manifestError;
  final String copyMode;
  final String externalFastCopyPath;
  ImportReport({
    required this.id,
    required this.started,
    this.finished = '',
    this.status = 'failed',
    required this.root,
    List<FileRecord>? entries,
    this.manifestPath = '',
    this.manifestError,
    this.copyMode = copyModeDart,
    this.externalFastCopyPath = '',
  }) : entries = entries ?? [];

  int count(String value) => entries.where((e) => e.status == value).length;
  Map<String, dynamic> toJson() => {
    'id': id,
    'started': started,
    'finished': finished,
    'status': status,
    'root': root,
    'entries': entries.map((e) => e.toJson()).toList(),
    'manifestPath': manifestPath,
    if (manifestError != null) 'manifestError': manifestError,
    'engine': copyMode,
    if (copyMode == copyModeExternal)
      'externalFastCopyPath': externalFastCopyPath,
    if (copyMode == copyModeEmbedded)
      'engineSourceCommit': '72655443c775af09a69cc2fd2aa6a602b4d987c9',
    'version': appVersion,
  };
  factory ImportReport.fromJson(Map<String, dynamic> json) => ImportReport(
    id: json['id'] as String,
    started: json['started'] as String,
    finished: json['finished'] as String? ?? '',
    status: json['status'] as String,
    root: json['root'] as String,
    manifestPath: json['manifestPath'] as String? ?? '',
    manifestError: json['manifestError'] as String?,
    copyMode: json['engine'] as String? ?? copyModeDart,
    externalFastCopyPath: json['externalFastCopyPath'] as String? ?? '',
    entries: (json['entries'] as List)
        .map((e) => FileRecord.fromJson(Map<String, dynamic>.from(e as Map)))
        .toList(),
  );
}

class TransferActivity {
  final String kind;
  final String current;
  final int index;
  final int count;
  final int fileBytes;
  final int fileTotal;
  final int doneBytes;
  final int totalBytes;
  final double speed;
  final double progress;
  final String? message;
  TransferActivity({
    required this.kind,
    this.current = '',
    this.index = 0,
    this.count = 0,
    this.fileBytes = 0,
    this.fileTotal = 0,
    this.doneBytes = 0,
    this.totalBytes = 0,
    this.speed = 0,
    this.progress = 0,
    this.message,
  });
  String get label => switch (kind) {
    'scan' => '正在扫描素材',
    'copy' => '正在复制',
    'verify' => '正在校验 SHA-256',
    'compare' => '正在确认重复文件',
    'sourceHash' => '正在读取来源 SHA-256',
    'manifest' => '正在保存导入清单',
    _ => '处理中',
  };
}

class StorageDrive {
  final String path;
  final String label;
  final String serial;
  final bool removable;
  final bool network;
  final int free;
  final int total;
  StorageDrive({
    required this.path,
    required this.label,
    required this.serial,
    required this.removable,
    this.network = false,
    required this.free,
    required this.total,
  });
}

class MediaBatch {
  final String id;
  final List<MediaFile> files;
  MediaBatch(this.id, this.files);
  int get totalBytes => files.fold(0, (sum, file) => sum + file.size);
}

List<MediaBatch> buildBatches(List<MediaFile> files, int gapMinutes) {
  final sorted = [...files]
    ..sort((a, b) {
      final time = a.capturedMs.compareTo(b.capturedMs);
      return time != 0 ? time : a.relative.compareTo(b.relative);
    });
  final batches = <MediaBatch>[];
  for (final file in sorted) {
    if (batches.isEmpty ||
        batches.last.files.last.date != file.date ||
        file.capturedMs - batches.last.files.last.capturedMs >
            gapMinutes * 60000) {
      batches.add(MediaBatch('${file.date}:${file.id}', [file]));
    } else {
      batches.last.files.add(file);
    }
  }
  return batches;
}

String dateKey(DateTime value) =>
    '${value.year}-${two(value.month)}-${two(value.day)}';
String two(int value) => value.toString().padLeft(2, '0');
String clock(DateTime value) => '${two(value.hour)}:${two(value.minute)}';
String bytesLabel(num value) {
  if (value < 1024) return '${value.toInt()} B';
  final units = ['KB', 'MB', 'GB', 'TB'];
  var amount = value.toDouble() / 1024;
  var index = 0;
  while (amount >= 1024 && index < units.length - 1) {
    amount /= 1024;
    index++;
  }
  return '${amount.toStringAsFixed(amount >= 100 ? 0 : 1)} ${units[index]}';
}

String reportLabel(String status) => switch (status) {
  'completed' => '全部校验完成',
  'partial' => '部分文件失败',
  'cancelled' => '任务已取消',
  'success' => '校验成功',
  'skipped' => '一致，已跳过',
  'failed' => '失败',
  _ => status,
};

String configurationPath() {
  final override = Platform.environment['CAM_FLUTTER_DATA'];
  if (override != null && override.isNotEmpty) return override;
  return p.join(
    Platform.environment['LOCALAPPDATA'] ??
        Platform.environment['APPDATA'] ??
        Directory.systemTemp.path,
    'GuizhenCAM-Flutter',
  );
}
