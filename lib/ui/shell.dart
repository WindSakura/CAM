import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:path/path.dart' as p;
import 'package:window_manager/window_manager.dart';

import '../app_controller.dart';
import '../core/models.dart';
import '../core/storage_paths.dart';
import 'clipboard.dart';
import 'pages.dart';
import 'paths_dialog.dart';
import 'theme.dart';
import 'widgets.dart';
import 'workspace.dart';

class CamShell extends StatefulWidget {
  final AppController controller;
  const CamShell({super.key, required this.controller});
  @override
  State<CamShell> createState() => _CamShellState();
}

class _CamShellState extends State<CamShell> with WindowListener {
  AppController get vm => widget.controller;
  String? _soundedReport;
  bool _closing = false;
  String _previousOperation = '';
  int _previousPage = 0;
  Brightness? _windowBrightness;

  @override
  void initState() {
    super.initState();
    windowManager.addListener(this);
    windowManager.setPreventClose(true);
    vm.addListener(_onUpdate);
  }

  void _onUpdate() {
    if ((vm.busy && _previousOperation.isEmpty) || vm.page != _previousPage) {
      ScaffoldMessenger.of(context).clearSnackBars();
    }
    _previousOperation = vm.operation;
    _previousPage = vm.page;
    final report = vm.report;
    if (report != null && report.id != _soundedReport) {
      _soundedReport = report.id;
      if (report.status == 'completed' && vm.settings.sound) {
        SystemSound.play(SystemSoundType.alert);
      }
    }
    if (mounted) setState(() {});
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final brightness = Theme.of(context).brightness;
    if (_windowBrightness == brightness) return;
    _windowBrightness = brightness;
    unawaited(windowManager.setBrightness(brightness));
    unawaited(
      windowManager.setBackgroundColor(
        camTheme(brightness: brightness).colorScheme.surface,
      ),
    );
  }

  @override
  void dispose() {
    vm.removeListener(_onUpdate);
    windowManager.removeListener(this);
    super.dispose();
  }

  @override
  void onWindowClose() async {
    if (_closing) return;
    if (vm.busy || vm.planning) {
      if (!mounted) return;
      await showDialog<void>(
        context: context,
        builder: (context) => AlertDialog(
          title: const Text('任务仍在进行'),
          content: const Text('请等待任务完成，或先取消当前任务，再关闭程序。'),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: const Text('返回任务'),
            ),
          ],
        ),
      );
      return;
    }
    _closing = true;
    await vm.flushSettings();
    // Let Windows destroy the window before the Flutter engine is torn down.
    await windowManager.setPreventClose(false);
    await windowManager.close();
  }

  Future<void> _browse(bool source) async {
    if (vm.busy || (source && vm.planning)) return;
    try {
      final existing = source ? vm.sourcePath : vm.settings.destination;
      final path = await getDirectoryPath(
        initialDirectory: await Directory(existing).exists() ? existing : null,
        confirmButtonText: source ? '选择素材目录' : '选择素材库',
      );
      if (path == null) return;
      source
          ? vm.setSource(path)
          : vm.updateSettings((settings) => settings.destination = path);
    } catch (error) {
      vm.showError('无法选择目录：$error');
    }
  }

  Future<void> _openDirectory(String path) async {
    try {
      if (path == vm.dataDirectory) {
        await Directory(path).create(recursive: true);
      }
      if (!await Directory(path).exists()) {
        throw const FileSystemException('目录尚不存在');
      }
      await Process.start('explorer.exe', [p.normalize(p.absolute(path))]);
    } catch (error) {
      vm.showError('打开目录失败：$error');
    }
  }

  Future<void> _browseFastCopy() async {
    if (vm.busy || vm.planning) return;
    try {
      final file = await openFile(
        acceptedTypeGroups: [
          const XTypeGroup(label: 'FastCopy 程序', extensions: ['exe']),
        ],
      );
      if (file != null) {
        vm.updateSettings((s) => s.externalFastCopyPath = file.path);
      }
    } catch (error) {
      vm.showError('选择 FastCopy 失败：$error');
    }
  }

  Future<void> _copyLogs() async {
    final copied = await copyText(context, vm.logText);
    if (mounted && copied) {
      ScaffoldMessenger.of(context)
          .showSnackBar(const SnackBar(content: Text('传输日志已复制')));
    }
  }

  Future<void> _exportLogs() async {
    try {
      final location = await getSaveLocation(
        suggestedName: 'CAM-Flutter-log-${dateKey(DateTime.now())}.txt',
        acceptedTypeGroups: [
          const XTypeGroup(label: '文本日志', extensions: ['txt']),
        ],
      );
      if (location == null) return;
      await File(location.path).writeAsString(vm.logText, flush: true);
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(const SnackBar(content: Text('日志已导出')));
      }
    } catch (error) {
      vm.showError('日志导出失败：$error');
    }
  }

  Future<void> _importLegacy() async {
    try {
      final file = await openFile(
        acceptedTypeGroups: [
          const XTypeGroup(label: 'CAM 设置', extensions: ['json']),
        ],
      );
      if (file == null) return;
      final settings = AppSettings.fromJson(
        jsonDecode(await file.readAsString()) as Map<String, dynamic>,
      );
      vm.updateSettings((current) {
        current.destination = settings.destination;
        current.project = settings.project;
        current.device = settings.device;
        current.gapMinutes = settings.gapMinutes;
        current.categories = settings.categories;
        current.rules = settings.rules;
        current.sound = settings.sound;
        current.bindings = settings.bindings;
      });
      await vm.persistSettings();
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(const SnackBar(content: Text('设置已导入，新旧版本的配置保持独立')));
      }
    } catch (error) {
      vm.showError('设置导入失败：$error');
    }
  }

  Future<void> _paths() async {
    final plan = vm.plan;
    if (plan == null) return;
    await showDialog<void>(
      context: context,
      builder: (context) => PathsDialog(plan: plan),
    );
  }

  Future<void> _showReport(ImportReport report) => showDialog<void>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(reportLabel(report.status)),
      content: SizedBox(
        width: 950,
        height: 520,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(entrySummary(report), style: const TextStyle(fontSize: 13)),
            Text(
              '复制方式：${copyModeLabel(report.copyMode)}',
              style: const TextStyle(fontSize: 12),
            ),
            const SizedBox(height: 12),
            Expanded(
              child: ListView.builder(
                itemCount: report.entries.length,
                itemBuilder: (_, index) {
                  final entry = report.entries[index];
                  return Padding(
                    padding: const EdgeInsets.symmetric(vertical: 12),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          '${reportLabel(entry.status)} · ${p.basename(entry.source)}',
                          style: TextStyle(
                            fontWeight: FontWeight.w600,
                            fontSize: 13,
                            color:
                                entry.status == 'success' ||
                                    entry.status == 'skipped'
                                ? context.tones.success
                                : context.colors.error,
                          ),
                        ),
                        const SizedBox(height: 5),
                        SelectableText(
                          '来源：${entry.source}\n目标：${entry.destination}'
                          '${entry.sha256 == null ? '' : '\nSHA-256：${entry.sha256}'}'
                          '${entry.error == null ? '' : '\n${entry.error}'}',
                          style: const TextStyle(fontSize: 12, height: 1.8),
                        ),
                      ],
                    ),
                  );
                },
              ),
            ),
            if (report.manifestError != null)
              Text(
                report.manifestError!,
                style: TextStyle(color: context.colors.error),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => _openDirectory(report.root),
          child: const Text('打开目标目录'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('关闭'),
        ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final compact = constraints.maxWidth < 1180;
      return Row(
        children: [
          _navigation(compact),
          Expanded(
            child: Scaffold(
              bottomNavigationBar: Padding(
                padding: const EdgeInsets.fromLTRB(20, 8, 20, 12),
                child: _dock(context),
              ),
              body: Padding(
                padding: const EdgeInsets.fromLTRB(20, 18, 20, 0),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    _header(context),
                    const SizedBox(height: 14),
                    if (vm.error != null) ...[
                      _errorBanner(),
                      const SizedBox(height: 10),
                    ],
                    if (vm.page == 0) ...[
                      _routeSummary(),
                      const SizedBox(height: 12),
                    ],
                    Expanded(
                      child: switch (vm.page) {
                        0 => Workspace(
                          vm: vm,
                          browse: _browse,
                          showPaths: _paths,
                        ),
                        1 => RulesPage(vm: vm),
                        2 => LogsPage(
                          vm: vm,
                          copy: _copyLogs,
                          export: _exportLogs,
                          showReport: _showReport,
                        ),
                        _ => SettingsPage(
                          vm: vm,
                          openDirectory: _openDirectory,
                          browse: _browse,
                          importLegacy: _importLegacy,
                          browseFastCopy: _browseFastCopy,
                        ),
                      },
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      );
    },
  );

  Widget _navigation(bool compact) => Material(
    color: context.colors.surfaceContainerLow,
    child: SizedBox(
      width: compact ? 76 : 168,
      child: Padding(
        padding: EdgeInsets.symmetric(
          horizontal: compact ? 8 : 12,
          vertical: 22,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10),
              child: Row(
                children: [
                  Icon(
                    Icons.camera_rounded,
                    size: 26,
                    color: context.colors.primary,
                  ),
                  if (!compact) ...[
                    const SizedBox(width: 10),
                    const Text(
                      'CAM',
                      style: TextStyle(
                        fontSize: 20,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ],
                ],
              ),
            ),
            const SizedBox(height: 30),
            for (final (index, icon, label) in [
              (0, Icons.file_download_outlined, '素材导入'),
              (1, Icons.folder_copy_outlined, '归档规则'),
              (2, Icons.receipt_long_outlined, '传输日志'),
              (3, Icons.settings_outlined, '软件设置'),
            ])
              Padding(
                padding: const EdgeInsets.only(bottom: 8),
                child: Semantics(
                  selected: vm.page == index,
                  button: true,
                  label: compact ? label : null,
                  child: Tooltip(
                    message: compact ? label : '',
                    child: Ink(
                      decoration: BoxDecoration(
                        color: vm.page == index
                            ? context.colors.primaryContainer
                            : Colors.transparent,
                        borderRadius: BorderRadius.circular(10),
                      ),
                      child: InkWell(
                        key: ValueKey('nav-$index'),
                        borderRadius: BorderRadius.circular(10),
                        onTap: () => vm.changePage(index),
                        child: Padding(
                          padding: EdgeInsets.symmetric(
                            horizontal: compact ? 18 : 14,
                            vertical: 15,
                          ),
                          child: Row(
                            children: [
                              Icon(
                                icon,
                                size: 20,
                                color: vm.page == index
                                    ? context.colors.onPrimaryContainer
                                    : context.colors.onSurfaceVariant,
                              ),
                              if (!compact) ...[
                                const SizedBox(width: 12),
                                Text(
                                  label,
                                  style: TextStyle(
                                    color: vm.page == index
                                        ? context.colors.onPrimaryContainer
                                        : context.colors.onSurfaceVariant,
                                    fontSize: 14,
                                    fontWeight: vm.page == index
                                        ? FontWeight.w700
                                        : FontWeight.w500,
                                  ),
                                ),
                              ],
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            const Spacer(),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10),
              child: Row(
                children: [
                  Icon(
                    Icons.storage_outlined,
                    size: 19,
                    color: context.colors.primary,
                  ),
                  if (!compact) ...[
                    const SizedBox(width: 10),
                    Text(
                      '本地处理',
                      style: TextStyle(
                        fontSize: 12,
                        color: context.colors.onSurfaceVariant,
                      ),
                    ),
                  ],
                ],
              ),
            ),
            const SizedBox(height: 14),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10),
              child: Text(
                appVersion,
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
            ),
          ],
        ),
      ),
    ),
  );

  Widget _header(BuildContext context) {
    const titles = ['素材导入', '归档规则', '传输日志', '软件设置'];
    const subtitles = [
      '选择素材，预览归档路径后开始导入。',
      '调整目录层级、分类与文件命名。',
      '复制与校验分别记录，结果清晰可查。',
      '偏好、设备记忆与版本信息。',
    ];
    return Row(
      children: [
        Expanded(
          child: LayoutBuilder(
            builder: (context, constraints) => Row(
              children: [
                Text(
                  titles[vm.page],
                  style: Theme.of(context).textTheme.headlineLarge,
                ),
                if (constraints.maxWidth > 660) ...[
                  const SizedBox(width: 18),
                  Expanded(
                    child: Text(
                      subtitles[vm.page],
                      style: TextStyle(
                        fontSize: 13,
                        color: context.colors.onSurfaceVariant,
                      ),
                    ),
                  ),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(width: 16),
        OutlinedButton.icon(
          onPressed: vm.busy || vm.planning ? null : vm.refreshDrives,
          icon: const Icon(Icons.refresh_rounded, size: 18),
          label: const Text('刷新设备'),
        ),
      ],
    );
  }

  Widget _routeSummary() => Container(
    key: const ValueKey('route-summary'),
    padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
    decoration: BoxDecoration(
      color: context.tones.panel,
      borderRadius: BorderRadius.circular(12),
      border: Border.all(color: context.tones.border),
    ),
    child: Row(
      children: [
        Expanded(
          child: _routeLocation(
            isUncPath(vm.sourcePath) || vm.sourceDrive?.network == true
                ? Icons.dns_outlined
                : Icons.sd_storage_outlined,
            vm.sourceDrive?.label ??
                (isUncPath(vm.sourcePath) ? '网络素材来源' : '素材来源'),
            vm.sourcePath.isEmpty ? '尚未选择来源' : vm.sourcePath,
          ),
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 18),
          child: Icon(
            Icons.arrow_forward_rounded,
            color: context.colors.primary,
            size: 20,
          ),
        ),
        Expanded(
          child: _routeLocation(
            Icons.folder_outlined,
            '目标素材库',
            vm.plan?.root ??
                (vm.settings.destination.isEmpty
                    ? '尚未设置目标'
                    : vm.settings.destination),
          ),
        ),
        const SizedBox(width: 18),
        Column(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            Text(
              '可用空间',
              style: TextStyle(
                fontSize: 12,
                color: context.colors.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 4),
            Text(
              vm.plan?.freeBytes == null
                  ? '待预览'
                  : bytesLabel(vm.plan!.freeBytes!),
              style: TextStyle(
                fontSize: 15,
                fontWeight: FontWeight.w600,
                color: context.colors.primary,
              ),
            ),
          ],
        ),
      ],
    ),
  );

  Widget _routeLocation(IconData icon, String title, String path) => Row(
    children: [
      Container(
        padding: const EdgeInsets.all(10),
        decoration: BoxDecoration(
          color: context.colors.surfaceContainerLow,
          borderRadius: BorderRadius.circular(8),
        ),
        child: Icon(icon, color: context.colors.primary, size: 22),
      ),
      const SizedBox(width: 12),
      Expanded(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600),
            ),
            const SizedBox(height: 4),
            Tooltip(
              message: path,
              child: Text(
                path,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 12,
                  fontFamily: 'Consolas',
                  color: context.colors.onSurfaceVariant,
                ),
              ),
            ),
          ],
        ),
      ),
    ],
  );

  Widget _errorBanner() => Material(
    key: const ValueKey('error-banner'),
    color: context.colors.errorContainer,
    borderRadius: BorderRadius.circular(14),
    child: Padding(
      padding: const EdgeInsets.fromLTRB(14, 6, 4, 6),
      child: Row(
        children: [
          Icon(
            Icons.error_outline_rounded,
            size: 19,
            color: context.colors.onErrorContainer,
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Text(
              vm.error!,
              maxLines: 3,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 12,
                color: context.colors.onErrorContainer,
              ),
            ),
          ),
          IconButton(
            tooltip: '关闭提示',
            onPressed: vm.clearError,
            icon: Icon(
              Icons.close_rounded,
              size: 18,
              color: context.colors.onErrorContainer,
            ),
          ),
        ],
      ),
    ),
  );

  Widget _dock(BuildContext context) => Container(
    padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
    decoration: BoxDecoration(
      color: context.tones.panel,
      borderRadius: BorderRadius.circular(12),
      border: Border.all(color: context.tones.border),
    ),
    child: vm.busy
        ? _activeDock(context)
        : vm.report != null
        ? _reportDock(context)
        : _readyDock(context),
  );

  Widget _readyDock(BuildContext context) => Row(
    children: [
      Expanded(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              '已选 ${vm.selected.length} 个素材 · ${bytesLabel(vm.selectedBytes)}',
              style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w600),
            ),
            const SizedBox(height: 5),
            Text(
              vm.planning
                  ? '正在生成目标路径…'
                  : vm.plan == null
                  ? '选择素材并配置目标素材库'
                  : '复制后执行 SHA-256 校验 · 保留来源文件',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 12,
                color: context.colors.onSurfaceVariant,
              ),
            ),
          ],
        ),
      ),
      const SizedBox(width: 12),
      OutlinedButton(
        key: const ValueKey('preview-paths'),
        onPressed: vm.plan == null || vm.planning ? null : _paths,
        child: const Text('预览路径'),
      ),
      const SizedBox(width: 10),
      FilledButton.icon(
        key: const ValueKey('start-import'),
        onPressed: vm.plan == null || vm.planning ? null : vm.start,
        icon: const Icon(Icons.arrow_forward_rounded, size: 20),
        label: const Text('开始导入'),
      ),
    ],
  );

  Widget _activeDock(BuildContext context) {
    final activity = vm.activity;
    final scan = vm.operation == 'scan';
    final progress = activity?.progress ?? 0;
    final externalCopy =
        vm.lastPlan?.copyMode == copyModeExternal && activity?.kind == 'copy';
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            const SizedBox(
              width: 19,
              height: 19,
              child: CircularProgressIndicator(strokeWidth: 2),
            ),
            const SizedBox(width: 12),
            Text(
              activity?.label ?? '正在处理',
              style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 14),
            ),
            const SizedBox(width: 14),
            Expanded(
              child: Text(
                activity?.current ?? '',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
            ),
            const SizedBox(width: 12),
            OutlinedButton(
              key: const ValueKey('cancel-task'),
              onPressed: vm.cancelRequested ? null : vm.cancel,
              child: Text(vm.cancelRequested ? '正在取消…' : '取消任务'),
            ),
          ],
        ),
        const SizedBox(height: 12),
        LinearProgressIndicator(
          value: scan ? null : progress,
          minHeight: 7,
          borderRadius: BorderRadius.circular(8),
        ),
        const SizedBox(height: 8),
        Row(
          children: [
            Text(
              scan
                  ? '已识别 ${activity?.count ?? 0} 个素材'
                  : '整体 ${(progress * 100).floor()}% · ${activity?.index ?? 0}/${activity?.count ?? 0} 个文件',
              style: TextStyle(fontSize: 12, color: context.colors.primary),
            ),
            const Spacer(),
            Text(
              scan
                  ? '仅读取来源'
                  : externalCopy
                  ? '外部引擎复制中 · 无实时字节计数'
                  : '平均复制 ${bytesLabel(activity?.speed ?? 0)}/s',
              style: TextStyle(
                fontSize: 12,
                color: context.colors.onSurfaceVariant,
              ),
            ),
          ],
        ),
        if (!scan &&
            activity != null &&
            activity.kind != 'manifest' &&
            activity.kind != 'log') ...[
          const SizedBox(height: 9),
          Row(
            children: [
              Text(
                '${activity.label} · 当前文件',
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: LinearProgressIndicator(
                  key: ValueKey('${activity.kind}:${activity.index}'),
                  value: externalCopy
                      ? null
                      : activity.fileTotal == 0
                      ? 0
                      : (activity.fileBytes / activity.fileTotal).clamp(0, 1),
                  minHeight: 3,
                  borderRadius: BorderRadius.circular(3),
                ),
              ),
              const SizedBox(width: 12),
              Text(
                '${bytesLabel(activity.fileBytes)} / ${bytesLabel(activity.fileTotal)}',
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ],
      ],
    );
  }

  Widget _reportDock(BuildContext context) {
    final report = vm.report!;
    final completed = report.status == 'completed';
    final canRetry = report.count('failed') + report.count('cancelled') > 0;
    return Row(
      children: [
        Icon(
          completed ? Icons.verified_outlined : Icons.info_outline_rounded,
          color: completed ? context.tones.success : context.tones.warning,
          size: 26,
        ),
        const SizedBox(width: 14),
        Expanded(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                reportLabel(report.status),
                style: const TextStyle(
                  fontSize: 15,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(height: 5),
              Text(
                entrySummary(report),
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
        if (canRetry)
          TextButton(
            onPressed: () => _openDirectory(report.root),
            child: const Text('打开目标目录'),
          ),
        TextButton(
          onPressed: () => vm.changePage(2),
          child: const Text('查看日志'),
        ),
        FilledButton(
          key: const ValueKey('report-primary'),
          onPressed: canRetry ? vm.retry : () => _openDirectory(report.root),
          child: Text(canRetry ? '重试未完成项' : '打开目标目录'),
        ),
        const SizedBox(width: 6),
        IconButton(
          tooltip: '关闭结果',
          onPressed: vm.dismissReport,
          icon: const Icon(Icons.close_rounded, size: 18),
        ),
      ],
    );
  }
}
