import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;

import '../app_controller.dart';
import '../core/models.dart';
import 'theme.dart';
import 'widgets.dart';

class Workspace extends StatefulWidget {
  final AppController vm;
  final Future<void> Function(bool source) browse;
  final VoidCallback showPaths;
  const Workspace({
    super.key,
    required this.vm,
    required this.browse,
    required this.showPaths,
  });
  @override
  State<Workspace> createState() => _WorkspaceState();
}

class _WorkspaceState extends State<Workspace> {
  AppController get vm => widget.vm;
  Future<void> Function(bool source) get browse => widget.browse;
  VoidCallback get showPaths => widget.showPaths;
  int _menuRevision = 0;
  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final wide = constraints.maxWidth >= 1040;
      return ClipRRect(
        borderRadius: BorderRadius.circular(12),
        child: Material(
          color: context.tones.panel,
          shape: RoundedRectangleBorder(
            side: BorderSide(color: context.tones.border),
            borderRadius: BorderRadius.circular(12),
          ),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(
                width: wide
                    ? (constraints.maxWidth * .29).clamp(280, 350)
                    : 300,
                child: SingleChildScrollView(
                  key: const ValueKey('source-scroll'),
                  padding: const EdgeInsets.all(16),
                  child: _sourcePanel(context),
                ),
              ),
              const VerticalDivider(width: 1),
              Expanded(child: _batchPanel(context)),
              if (wide) ...[
                const VerticalDivider(width: 1),
                SizedBox(
                  width: (constraints.maxWidth * .27).clamp(270, 390),
                  child: _previewPanel(context),
                ),
              ],
            ],
          ),
        ),
      );
    },
  );

  Widget _sourcePanel(BuildContext context) {
    final drive = vm.sourceDrive;
    final colors = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('来源与导入配置', style: Theme.of(context).textTheme.titleMedium),
        const SizedBox(height: 18),
        if (vm.drives.isNotEmpty) ...[
          LayoutBuilder(
            builder: (context, constraints) => DropdownMenu<String>(
              key: ValueKey(
                'source-drive-${drive?.path}-${drive?.label}-$_menuRevision',
              ),
              initialSelection: drive?.path,
              enabled: !vm.busy && !vm.planning,
              selectOnly: true,
              requestFocusOnTap: true,
              label: const Text('素材来源'),
              hintText: '选择存储卡、磁盘或网络位置',
              leadingIcon: const Icon(Icons.sd_storage_outlined),
              trailingIcon: const Icon(Icons.keyboard_arrow_down_rounded),
              selectedTrailingIcon: const Icon(Icons.keyboard_arrow_up_rounded),
              enableSearch: false,
              width: constraints.maxWidth,
              textStyle: Theme.of(context).textTheme.bodyMedium,
              inputDecorationTheme: InputDecorationTheme(
                filled: true,
                fillColor: colors.surfaceContainerLow,
                contentPadding: const EdgeInsets.symmetric(
                  horizontal: 14,
                  vertical: 12,
                ),
                border: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(12),
                  borderSide: BorderSide.none,
                ),
                enabledBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(12),
                  borderSide: BorderSide.none,
                ),
                focusedBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(12),
                  borderSide: BorderSide(color: colors.primary, width: 2),
                ),
              ),
              menuStyle: MenuStyle(
                backgroundColor: WidgetStatePropertyAll(
                  colors.brightness == Brightness.dark
                      ? colors.surfaceContainerHigh
                      : colors.surfaceContainerLow,
                ),
                surfaceTintColor: const WidgetStatePropertyAll(
                  Colors.transparent,
                ),
                elevation: const WidgetStatePropertyAll(3),
                padding: const WidgetStatePropertyAll(EdgeInsets.all(8)),
                maximumSize: WidgetStatePropertyAll(
                  Size(constraints.maxWidth, 320),
                ),
                shape: WidgetStatePropertyAll(
                  RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(12),
                  ),
                ),
              ),
              dropdownMenuEntries: [
                ...vm.drives.map(
                  (d) => DropdownMenuEntry<String>(
                    value: d.path,
                    label:
                        '${d.path} ${d.label}${d.network
                            ? ' · 网络'
                            : d.removable
                            ? ' · 可移动'
                            : ''}',
                    leadingIcon: Icon(
                      d.network
                          ? Icons.dns_outlined
                          : d.removable
                          ? Icons.sd_storage_outlined
                          : Icons.storage_outlined,
                    ),
                    trailingIcon: d.path == drive?.path
                        ? Icon(
                            Icons.check_rounded,
                            color: colors.onSecondaryContainer,
                          )
                        : null,
                    style: ButtonStyle(
                      minimumSize: const WidgetStatePropertyAll(Size(0, 48)),
                      shape: WidgetStatePropertyAll(
                        RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(12),
                        ),
                      ),
                      backgroundColor: d.path == drive?.path
                          ? WidgetStatePropertyAll(colors.secondaryContainer)
                          : null,
                      foregroundColor: WidgetStatePropertyAll(
                        d.path == drive?.path
                            ? colors.onSecondaryContainer
                            : colors.onSurface,
                      ),
                    ),
                  ),
                ),
                const DropdownMenuEntry<String>(
                  value: '__pick_folder__',
                  label: '选择本地文件夹…',
                  leadingIcon: Icon(Icons.folder_open_outlined),
                ),
                const DropdownMenuEntry<String>(
                  value: '__network_folder__',
                  label: '网络共享文件夹…',
                  leadingIcon: Icon(Icons.dns_outlined),
                ),
              ],
              onSelected: vm.busy || vm.planning
                  ? null
                  : (value) async {
                      if (value == '__pick_folder__' ||
                          value == '__network_folder__') {
                        await browse(true);
                        if (mounted) setState(() => _menuRevision++);
                      } else if (value != null) {
                        vm.setSource(value);
                      }
                    },
            ),
          ),
          const SizedBox(height: 16),
        ],
        BoundField(
          label: '素材目录',
          inline: true,
          value: vm.sourcePath,
          hint: r'本地目录或 \\服务器\共享\素材',
          enabled: !vm.busy && !vm.planning,
          onChanged: vm.setSource,
          monospace: true,
          onBrowse: () => browse(true),
        ),
        Row(
          children: [
            Expanded(
              child: Text(
                vm.scanResult == null
                    ? r'支持本地目录、映射盘及 \\服务器\共享'
                    : '${vm.files.length} 个素材 · ${bytesLabel(vm.scanResult!.totalBytes)}',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
            TextButton.icon(
              key: const ValueKey('scan-button'),
              onPressed: vm.busy || vm.planning || vm.sourcePath.trim().isEmpty
                  ? null
                  : vm.scan,
              icon: const Icon(Icons.document_scanner_outlined, size: 16),
              label: Text(vm.scanResult == null ? '扫描素材' : '重新扫描'),
            ),
          ],
        ),
        const Divider(),
        BoundField(
          label: '目标素材库',
          inline: true,
          value: vm.settings.destination,
          hint: r'本地目录或 \\服务器\共享\归档',
          enabled: !vm.busy,
          monospace: true,
          onChanged: (text) => vm.updateSettings((s) => s.destination = text),
          onBrowse: () => browse(false),
          helper: vm.plan?.freeBytes == null
              ? null
              : '目标磁盘可用 ${bytesLabel(vm.plan!.freeBytes!)}',
        ),
        BoundField(
          label: '项目名称',
          inline: true,
          value: vm.settings.project,
          hint: '例如：秋日山野',
          enabled: !vm.busy,
          onChanged: (text) => vm.updateSettings((s) => s.project = text),
        ),
        BoundField(
          label: '设备名称',
          inline: true,
          value: vm.settings.device,
          hint: '例如：Sony A7M4',
          enabled: !vm.busy,
          onChanged: (text) => vm.updateSettings((s) => s.device = text),
        ),
        const SizedBox(height: 4),
        SizedBox(
          width: double.infinity,
          child: SegmentedButton<String>(
            showSelectedIcon: false,
            style: const ButtonStyle(
              visualDensity: VisualDensity.compact,
              textStyle: WidgetStatePropertyAll(TextStyle(fontSize: 12)),
            ),
            segments: const [
              ButtonSegment(value: 'organized', label: Text('推荐归档')),
              ButtonSegment(value: 'original', label: Text('保留原结构')),
            ],
            selected: {vm.settings.rules.mode},
            onSelectionChanged: vm.busy
                ? null
                : (values) => vm.updateSettings(
                    (settings) => settings.rules.mode = values.first,
                  ),
          ),
        ),
        const SizedBox(height: 8),
        ListTile(
          contentPadding: EdgeInsets.zero,
          dense: true,
          title: const Text('文件命名', style: TextStyle(fontSize: 12)),
          subtitle: Text(
            vm.settings.rules.filename.isEmpty
                ? '保留原文件名'
                : vm.settings.rules.filename,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(fontSize: 13, color: context.colors.primary),
          ),
          trailing: const Icon(Icons.chevron_right_rounded, size: 19),
          onTap: () => vm.changePage(1),
        ),
      ],
    );
  }

  Widget _batchPanel(BuildContext context) => Padding(
    padding: const EdgeInsets.all(16),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('日期与批次', style: Theme.of(context).textTheme.titleMedium),
        const SizedBox(height: 4),
        Text(
          '已扫描 ${vm.files.length} 个文件',
          style: Theme.of(context).textTheme.bodySmall,
        ),
        const SizedBox(height: 12),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Wrap(
                spacing: 6,
                runSpacing: 6,
                children: categoryLabels.entries.map((entry) {
                  final checked = vm.settings.categories.contains(entry.key);
                  final count = vm.files
                      .where((f) => f.category == entry.key)
                      .length;
                  return FilterChip(
                    label: Text(
                      '${entry.key == 'photo'
                          ? '照片'
                          : entry.key == 'sidecar'
                          ? '附属'
                          : entry.value} $count',
                    ),
                    selected: checked,
                    showCheckmark: false,
                    selectedColor: context.colors.primaryContainer,
                    backgroundColor: context.colors.surface,
                    labelStyle: TextStyle(
                      fontSize: 12,
                      color: checked
                          ? context.colors.onPrimaryContainer
                          : context.colors.onSurfaceVariant,
                    ),
                    side: BorderSide(
                      color: checked
                          ? context.colors.primaryContainer
                          : context.tones.border,
                    ),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                    ),
                    onSelected: vm.busy
                        ? null
                        : (selected) => vm.updateSettings((settings) {
                            selected
                                ? settings.categories.add(entry.key)
                                : settings.categories.remove(entry.key);
                          }),
                  );
                }).toList(),
              ),
              const SizedBox(height: 12),
              Row(
                children: [
                  TextButton(
                    onPressed: vm.busy
                        ? null
                        : () => vm.selectFiles(vm.files, true),
                    child: const Text('全选'),
                  ),
                  TextButton(
                    onPressed: vm.busy
                        ? null
                        : () => vm.selectFiles(vm.files, false),
                    child: const Text('清空'),
                  ),
                  const Spacer(),
                  PopupMenuButton<int>(
                    tooltip: '设置拍摄批次间隔',
                    enabled: !vm.busy,
                    initialValue: vm.settings.gapMinutes,
                    onSelected: (value) => vm.updateSettings(
                      (settings) => settings.gapMinutes = value,
                    ),
                    itemBuilder: (_) =>
                        ({30, 60, 90, 120, 180, vm.settings.gapMinutes}.toList()
                              ..sort())
                            .map(
                              (value) => CheckedPopupMenuItem<int>(
                                value: value,
                                checked: value == vm.settings.gapMinutes,
                                child: Text('$value 分钟'),
                              ),
                            )
                            .toList(),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(vertical: 10),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Text(
                            '${vm.settings.gapMinutes} 分钟',
                            style: TextStyle(
                              fontSize: 12,
                              color: context.colors.primary,
                            ),
                          ),
                          const Icon(Icons.expand_more_rounded, size: 18),
                        ],
                      ),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 8),
              Expanded(
                child: vm.files.isEmpty
                    ? Center(
                        child: EmptyContent(
                          icon: vm.operation == 'scan'
                              ? Icons.radar_rounded
                              : Icons.photo_library_outlined,
                          title: vm.operation == 'scan'
                              ? '正在读取素材'
                              : vm.scanResult == null
                              ? '等待扫描素材'
                              : '没有可识别的素材',
                          message: vm.operation == 'scan'
                              ? '正在识别格式与拍摄日期，请稍候。'
                              : vm.scanResult == null
                              ? '选择左侧来源目录并扫描，\n即可按日期和拍摄批次筛选。'
                              : '支持照片、RAW、视频及附属文件。\n可以更换来源目录后重试。',
                        ),
                      )
                    : _batchList(context),
              ),
              if (vm.files.any((f) => f.dateSource == 'modified'))
                Container(
                  width: double.infinity,
                  margin: const EdgeInsets.only(top: 12),
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(
                    color: context.tones.warningContainer,
                    borderRadius: BorderRadius.circular(12),
                  ),
                  child: Row(
                    children: [
                      Icon(
                        Icons.info_outline_rounded,
                        size: 15,
                        color: context.tones.warning,
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          '${vm.files.where((f) => f.dateSource == 'modified').length} 个素材使用文件修改时间（备用）',
                          style: TextStyle(
                            fontSize: 12,
                            color: context.tones.warning,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              const Divider(),
              Row(
                children: [
                  Icon(Icons.circle, size: 7, color: context.colors.primary),
                  const SizedBox(width: 7),
                  Text(
                    '已选 ${vm.selected.length} 个素材',
                    style: const TextStyle(fontSize: 12),
                  ),
                  const Spacer(),
                  Text(
                    bytesLabel(vm.selectedBytes),
                    style: const TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w700,
                    ),
                  ),
                ],
              ),
            ],
          ),
        ),
      ],
    ),
  );

  Widget _batchList(BuildContext context) {
    final days = <String, List<MediaFile>>{};
    for (final file in vm.files) {
      if (vm.settings.categories.contains(file.category)) {
        days.putIfAbsent(file.date, () => []).add(file);
      }
    }
    final rows = <({String? date, MediaBatch? batch, int index})>[];
    String? previousDate;
    var index = 0;
    for (final batch in vm.batches) {
      final date = batch.files.first.date;
      if (date != previousDate) {
        rows.add((date: date, batch: null, index: 0));
        previousDate = date;
        index = 0;
      }
      rows.add((date: null, batch: batch, index: ++index));
    }
    return ListView.separated(
      primary: false,
      itemCount: rows.length,
      separatorBuilder: (_, index) => const SizedBox(height: 8),
      itemBuilder: (context, index) {
        final row = rows[index];
        return row.date == null
            ? _batch(context, row.batch!, row.index)
            : _dateRow(row.date!, days[row.date] ?? []);
      },
    );
  }

  Widget _dateRow(String date, List<MediaFile> dayFiles) {
    final count = dayFiles.where((f) => vm.selectedIds.contains(f.id)).length;
    return Row(
      children: [
        Checkbox(
          tristate: true,
          value: count == 0
              ? false
              : count == dayFiles.length
              ? true
              : null,
          onChanged: vm.busy || dayFiles.isEmpty
              ? null
              : (_) => vm.selectFiles(dayFiles, count != dayFiles.length),
        ),
        Expanded(
          child: Text(
            date,
            style: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600),
          ),
        ),
        Text(
          '${dayFiles.length} 个',
          style: TextStyle(
            fontSize: 12,
            color: context.colors.onSurfaceVariant,
          ),
        ),
      ],
    );
  }

  Widget _batch(BuildContext context, MediaBatch batch, int index) {
    final visible = batch.files
        .where((f) => vm.settings.categories.contains(f.category))
        .toList();
    final count = visible.where((f) => vm.selectedIds.contains(f.id)).length;
    final checked = visible.isNotEmpty && count == visible.length;
    return Material(
      color: count > 0
          ? context.tones.selectedSurface
          : context.colors.surfaceContainerLow,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(8),
        side: BorderSide(
          color: count > 0
              ? context.tones.selectedOutline
              : context.tones.border,
        ),
      ),
      child: ExpansionTile(
        key: PageStorageKey(batch.id),
        initiallyExpanded: false,
        tilePadding: const EdgeInsets.only(left: 4, right: 12),
        shape: const Border(),
        collapsedShape: const Border(),
        leading: Checkbox(
          tristate: true,
          value: checked
              ? true
              : count > 0
              ? null
              : false,
          onChanged: vm.busy || visible.isEmpty
              ? null
              : (_) => vm.selectFiles(visible, !checked),
        ),
        title: Text(
          '批次 ${index.toString().padLeft(2, '0')}',
          style: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600),
        ),
        subtitle: Text(
          '${clock(batch.files.first.captured)}—${clock(batch.files.last.captured)}'
          ' · ${visible.length} 个素材 · ${bytesLabel(visible.fold<int>(0, (sum, f) => sum + f.size))}',
          style: const TextStyle(fontSize: 12),
        ),
        children: [
          ...visible.map(
            (file) => CheckboxListTile(
              dense: true,
              controlAffinity: ListTileControlAffinity.leading,
              contentPadding: const EdgeInsets.only(left: 4, right: 12),
              value: vm.selectedIds.contains(file.id),
              onChanged: vm.busy
                  ? null
                  : (value) => vm.selectFiles([file], value == true),
              title: Tooltip(
                message: file.source,
                child: Text(
                  file.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: 14),
                ),
              ),
              subtitle: Text(
                '${file.dateLabel} · ${bytesLabel(file.size)}',
                style: const TextStyle(fontSize: 12),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _previewPanel(BuildContext context) {
    final plan = vm.plan;
    return Padding(
      key: const ValueKey('inline-preview'),
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('目标路径预览', style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: 4),
          Text(
            vm.settings.rules.mode == 'original' ? '保留原结构' : '推荐归档',
            style: Theme.of(context).textTheme.bodySmall,
          ),
          const Divider(),
          Expanded(
            child: plan == null
                ? Center(
                    child: EmptyContent(
                      icon: vm.planning
                          ? Icons.hourglass_top_rounded
                          : Icons.account_tree_outlined,
                      title: vm.planning ? '正在生成预览' : '等待目标路径',
                      message: '扫描并选择素材，填写目标素材库后，即可预览归档路径。',
                    ),
                  )
                : Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Tooltip(
                        message: plan.root,
                        child: Text(
                          plan.root,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontFamily: 'Consolas',
                            fontSize: 12,
                            color: context.colors.primary,
                          ),
                        ),
                      ),
                      const SizedBox(height: 12),
                      Expanded(
                        child: ListView(primary: false, children: _tree(plan)),
                      ),
                    ],
                  ),
          ),
          if (plan != null && plan.warnings.isNotEmpty)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 8),
              child: Text(
                plan.warnings.first,
                style: TextStyle(fontSize: 12, color: context.tones.warning),
              ),
            ),
          const Divider(),
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(
                Icons.info_outline_rounded,
                size: 16,
                color: context.colors.primary,
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  '同名文件先校验，不静默覆盖。',
                  style: TextStyle(
                    fontSize: 12,
                    color: context.colors.onSurfaceVariant,
                  ),
                ),
              ),
            ],
          ),
          Align(
            alignment: Alignment.centerRight,
            child: TextButton(
              onPressed: plan == null ? null : showPaths,
              child: const Text('完整路径'),
            ),
          ),
        ],
      ),
    );
  }

  List<Widget> _tree(ArchivePlan plan) {
    final root = _TreeNode('');
    for (final entry in plan.entries.take(350)) {
      var current = root;
      for (final segment in p.split(
        p.relative(entry.destination, from: plan.root),
      )) {
        current = current.children.putIfAbsent(
          segment,
          () => _TreeNode(segment),
        );
      }
      current.file = entry;
    }
    final rows = <Widget>[];
    void walk(_TreeNode node, int depth) {
      if (rows.length >= 350) return;
      final isFile = node.file != null;
      rows.add(
        Padding(
          padding: EdgeInsets.only(
            left: (depth * 15).clamp(0, 75).toDouble(),
            top: 7,
            bottom: 7,
          ),
          child: Row(
            children: [
              Icon(
                isFile
                    ? Icons.insert_drive_file_outlined
                    : Icons.folder_open_outlined,
                size: 15,
                color: context.colors.primary,
              ),
              const SizedBox(width: 7),
              Expanded(
                child: Tooltip(
                  message: node.file?.destination ?? node.name,
                  child: Text(
                    node.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 12,
                      fontFamily: isFile ? 'Consolas' : null,
                    ),
                  ),
                ),
              ),
              if (isFile) ...[
                const SizedBox(width: 5),
                Text(
                  bytesLabel(node.file!.file.size),
                  style: TextStyle(
                    fontSize: 12,
                    color: context.colors.onSurfaceVariant,
                  ),
                ),
              ],
            ],
          ),
        ),
      );
      for (final child in node.children.values) {
        walk(child, depth + 1);
      }
    }

    for (final child in root.children.values) {
      walk(child, 0);
    }
    if (rows.length >= 350) {
      rows.add(
        const Padding(
          padding: EdgeInsets.all(12),
          child: Text('树预览已折叠，请查看完整路径列表。', style: TextStyle(fontSize: 12)),
        ),
      );
    }
    return rows;
  }
}

class _TreeNode {
  final String name;
  final Map<String, _TreeNode> children = {};
  PlannedFile? file;
  _TreeNode(this.name);
}
