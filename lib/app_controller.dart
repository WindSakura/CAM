import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:path/path.dart' as p;

import 'core/engine.dart';
import 'core/models.dart';
import 'core/windows_io.dart';
import 'core/worker.dart';

class AppController extends ChangeNotifier {
  final String dataDirectory;
  final TaskWorker worker = TaskWorker();
  AppSettings settings = AppSettings();
  List<StorageDrive> drives = [];
  ScanResult? scanResult;
  ArchivePlan? plan;
  ArchivePlan? lastPlan;
  ImportReport? report;
  List<ImportReport> history = [];
  TransferActivity? activity;
  final List<String> logs = [];
  final Set<String> selectedIds = {};
  String sourcePath = '';
  String operation = '';
  String? error;
  bool initialized = false;
  bool cancelRequested = false;
  bool planning = false;
  int page = 0;
  Timer? _previewTimer;
  Timer? _saveTimer;
  int _revision = 0;
  Future<void> _saveChain = Future.value();
  bool _disposed = false;
  ScanResult? _batchScan;
  int? _batchGap;
  List<MediaBatch> _cachedBatches = [];

  AppController({String? dataDirectory})
    : dataDirectory = dataDirectory ?? configurationPath();

  bool get busy => operation.isNotEmpty;
  List<MediaFile> get files => scanResult?.files ?? [];
  List<MediaFile> get selected => files
      .where(
        (file) =>
            selectedIds.contains(file.id) &&
            settings.categories.contains(file.category),
      )
      .toList();
  int get selectedBytes => selected.fold(0, (sum, file) => sum + file.size);
  List<MediaBatch> get batches {
    if (!identical(_batchScan, scanResult) ||
        _batchGap != settings.gapMinutes) {
      _batchScan = scanResult;
      _batchGap = settings.gapMinutes;
      _cachedBatches = buildBatches(files, settings.gapMinutes);
    }
    return _cachedBatches;
  }

  StorageDrive? get sourceDrive {
    for (final drive in drives) {
      if (sourcePath.isNotEmpty && isWithin(drive.path, sourcePath)) {
        return drive;
      }
    }
    return null;
  }

  @override
  void notifyListeners() {
    if (!_disposed) super.notifyListeners();
  }

  Future<void> initialize() async {
    try {
      settings = await loadSettings(dataDirectory);
    } catch (failure) {
      error = '设置读取失败，已载入默认值。原文件未修改：$failure';
    }
    try {
      drives = listDrives();
      history = await loadHistory(dataDirectory);
    } catch (failure) {
      error = '设备或记录读取失败：$failure';
    }
    initialized = true;
    notifyListeners();
  }

  void changePage(int value) {
    page = value;
    notifyListeners();
  }

  void setSource(String path) {
    if (busy || sourcePath == path) return;
    sourcePath = path;
    scanResult = null;
    selectedIds.clear();
    report = null;
    invalidatePreview();
    final binding = sourceDrive?.serial;
    if (binding != null && settings.bindings.containsKey(binding)) {
      settings.device = settings.bindings[binding]!;
    }
    notifyListeners();
  }

  void updateSettings(void Function(AppSettings) update) {
    if (busy) return;
    update(settings);
    report = null;
    invalidatePreview();
    _scheduleSave();
    notifyListeners();
  }

  void setThemeMode(String value) {
    if (!themeModeLabels.containsKey(value) || value == settings.themeMode) {
      return;
    }
    settings.themeMode = value;
    _scheduleSave();
    notifyListeners();
  }

  void _scheduleSave() {
    _saveTimer?.cancel();
    _saveTimer = Timer(const Duration(milliseconds: 350), persistSettings);
  }

  Future<void> persistSettings() async {
    final snapshot = settings.copy();
    _saveChain = _saveChain.then((_) async {
      try {
        await saveSettings(dataDirectory, snapshot);
      } catch (failure) {
        error = '设置保存失败：$failure';
        notifyListeners();
      }
    });
    await _saveChain;
  }

  void invalidatePreview() {
    _revision++;
    plan = null;
    _previewTimer?.cancel();
    if (scanResult != null && selected.isNotEmpty && !busy) {
      _previewTimer = Timer(const Duration(milliseconds: 180), refreshPreview);
    }
  }

  void selectFiles(Iterable<MediaFile> values, bool checked) {
    if (busy) return;
    for (final file in values) {
      checked ? selectedIds.add(file.id) : selectedIds.remove(file.id);
    }
    report = null;
    invalidatePreview();
    notifyListeners();
  }

  Future<void> refreshDrives() async {
    try {
      drives = listDrives();
    } catch (failure) {
      error = '读取设备失败：$failure';
    }
    notifyListeners();
  }

  Future<void> scan() async {
    if (busy || planning || sourcePath.trim().isEmpty) return;
    operation = 'scan';
    error = null;
    report = null;
    scanResult = null;
    plan = null;
    selectedIds.clear();
    cancelRequested = false;
    activity = TransferActivity(kind: 'scan');
    _previewTimer?.cancel();
    notifyListeners();
    try {
      final result = await worker.run<ScanResult>('scan', {
        'source': sourcePath,
      }, onActivity: _activity);
      scanResult = result;
      selectedIds.addAll(result.files.map((file) => file.id));
      logs.add(
        '${DateTime.now().toIso8601String()} 扫描完成：'
        '${result.files.length} 个素材，${bytesLabel(result.totalBytes)}',
      );
      if (result.warnings.isNotEmpty) logs.addAll(result.warnings);
    } catch (failure) {
      if (!cancelRequested) error = '扫描失败：$failure';
      logs.add('扫描${cancelRequested ? '已取消' : '失败：$failure'}');
    } finally {
      operation = '';
      activity = null;
      notifyListeners();
    }
    await refreshPreview();
  }

  Future<void> refreshPreview() async {
    if (busy || scanResult == null || selected.isEmpty) {
      plan = null;
      notifyListeners();
      return;
    }
    if (planning) return;
    final revision = _revision;
    planning = true;
    notifyListeners();
    try {
      final result = await worker.run<ArchivePlan>('plan', {
        'source': scanResult!.root,
        'files': selected,
        'settings': settings.copy(),
      });
      if (revision == _revision) {
        plan = result;
        error = null;
      }
    } catch (failure) {
      if (revision == _revision) {
        plan = null;
        error = failure.toString().replaceFirst('Bad state: ', '');
      }
    } finally {
      planning = false;
      notifyListeners();
    }
    if (revision != _revision) await refreshPreview();
  }

  void _activity(TransferActivity value) {
    activity = value;
    if (value.message != null) {
      logs.add('${DateTime.now().toIso8601String()} ${value.message}');
    }
    if (logs.length > 10000) logs.removeRange(0, logs.length - 10000);
    notifyListeners();
  }

  Future<void> start({ArchivePlan? retryPlan}) async {
    if (busy || planning) return;
    final chosen = retryPlan ?? plan;
    if (chosen == null) return;
    operation = 'import';
    cancelRequested = false;
    report = null;
    error = null;
    lastPlan = chosen;
    activity = TransferActivity(
      kind: 'copy',
      count: chosen.entries.length,
      totalBytes: chosen.totalBytes,
    );
    _previewTimer?.cancel();
    notifyListeners();
    await persistSettings();
    try {
      report = await worker.run<ImportReport>('import', {
        'plan': chosen,
        'manifests': p.join(dataDirectory, 'manifests'),
      }, onActivity: _activity);
      if (report!.manifestError != null) error = report!.manifestError;
      logs.add(
        '${reportLabel(report!.status)}：成功 ${report!.count('success')}，'
        '跳过 ${report!.count('skipped')}，失败 ${report!.count('failed')}，'
        '取消 ${report!.count('cancelled')}',
      );
      history = await loadHistory(dataDirectory);
    } catch (failure) {
      error = '后台传输失败：$failure';
      logs.add(error!);
    } finally {
      operation = '';
      notifyListeners();
    }
  }

  Future<void> retry() async {
    if (lastPlan == null || report == null) return;
    final failed = report!.entries
        .where((e) => e.status == 'failed' || e.status == 'cancelled')
        .map((e) => e.source)
        .toSet();
    final entries = lastPlan!.entries
        .where((e) => failed.contains(e.file.source))
        .toList();
    if (entries.isEmpty) return;
    await start(
      retryPlan: ArchivePlan(
        id: uniqueId(),
        source: lastPlan!.source,
        root: lastPlan!.root,
        entries: entries,
        freeBytes: null,
        warnings: [],
        copyMode: lastPlan!.copyMode,
        externalFastCopyPath: lastPlan!.externalFastCopyPath,
      ),
    );
  }

  void cancel() {
    if (!busy) return;
    cancelRequested = true;
    worker.cancel();
    notifyListeners();
  }

  void dismissReport() {
    report = null;
    activity = null;
    notifyListeners();
  }

  void clearError() {
    error = null;
    notifyListeners();
  }

  void showError(Object failure) {
    error = failure.toString();
    notifyListeners();
  }

  String get logText {
    final lines = [...logs];
    if (report != null) {
      lines.addAll(
        report!.entries.map(
          (entry) =>
              '${reportLabel(entry.status)}\t${entry.source}\t'
              '${entry.destination}\t${entry.sha256 ?? ''}\t${entry.error ?? ''}',
        ),
      );
      if (report!.manifestPath.isNotEmpty) {
        lines.add('导入清单：${report!.manifestPath}');
      }
    }
    return lines.join('\r\n');
  }

  Future<void> flushSettings() async {
    _saveTimer?.cancel();
    await persistSettings();
  }

  @override
  void dispose() {
    _disposed = true;
    _previewTimer?.cancel();
    _saveTimer?.cancel();
    super.dispose();
  }
}
