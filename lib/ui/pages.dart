import 'package:flutter/material.dart';

import '../app_controller.dart';
import '../core/models.dart';
import 'theme.dart';
import 'widgets.dart';

class RulesPage extends StatelessWidget {
  final AppController vm;
  const RulesPage({super.key, required this.vm});
  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const EdgeInsets.only(bottom: 20),
    child: LayoutBuilder(
      builder: (context, constraints) {
        final contents = [_structure(context), _naming(context)];
        if (constraints.maxWidth < 1050) {
          return Column(
            children: [
              contents.first,
              const SizedBox(height: 18),
              contents.last,
            ],
          );
        }
        return Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(child: contents.first),
            const SizedBox(width: 18),
            Expanded(child: contents.last),
          ],
        );
      },
    ),
  );

  Widget _structure(BuildContext context) => SectionPanel(
    title: '目录结构',
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SegmentedButton<String>(
          showSelectedIcon: false,
          segments: const [
            ButtonSegment(
              value: 'organized',
              label: Text('推荐归档'),
              icon: Icon(Icons.layers_outlined),
            ),
            ButtonSegment(
              value: 'original',
              label: Text('原卡结构'),
              icon: Icon(Icons.folder_copy_outlined),
            ),
          ],
          selected: {vm.settings.rules.mode},
          onSelectionChanged: vm.busy
              ? null
              : (values) => vm.updateSettings(
                  (settings) => settings.rules.mode = values.first,
                ),
        ),
        const SizedBox(height: 18),
        Text(
          vm.settings.rules.mode == 'original'
              ? '保留来源的子目录结构，放入项目 / 设备目录下。'
              : '按下列顺序生成目录。使用箭头调整，勾选添加或移除层级。',
          style: Theme.of(context).textTheme.bodySmall,
        ),
        const SizedBox(height: 14),
        for (var index = 0; index < vm.settings.rules.layers.length; index++)
          _layer(context, vm.settings.rules.layers[index], index),
        for (final layer in layerLabels.keys.where(
          (layer) => !vm.settings.rules.layers.contains(layer),
        ))
          _layer(context, layer, -1),
        const Divider(),
        Container(
          width: double.infinity,
          padding: const EdgeInsets.all(16),
          decoration: BoxDecoration(
            color: context.colors.surfaceContainerLow,
            borderRadius: BorderRadius.circular(16),
          ),
          child: Text(
            vm.settings.rules.mode == 'original'
                ? '素材库 / 项目 / 设备 / 原始目录 / 原文件名'
                : '素材库 / ${vm.settings.rules.layers.map((layer) => layerLabels[layer]).join(' / ')}'
                      '${vm.settings.rules.layers.contains('format') ? '' : ' / 文件格式'} / 文件名',
            style: TextStyle(
              fontSize: 12,
              color: context.colors.primary,
              height: 1.8,
            ),
          ),
        ),
        const SizedBox(height: 12),
        Text(
          '未单独选择“文件格式”时，格式分类仍会追加到目录末尾。',
          style: TextStyle(
            fontSize: 12,
            color: context.colors.onSurfaceVariant,
          ),
        ),
      ],
    ),
  );

  Widget _layer(BuildContext context, String layer, int index) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 3),
    child: Material(
      color: index >= 0
          ? context.colors.surfaceContainerLow
          : Colors.transparent,
      borderRadius: BorderRadius.circular(12),
      child: Row(
        children: [
          Checkbox(
            value: index >= 0,
            onChanged: vm.busy || vm.settings.rules.mode == 'original'
                ? null
                : (value) => vm.updateSettings((settings) {
                    value == true
                        ? settings.rules.layers.add(layer)
                        : settings.rules.layers.remove(layer);
                  }),
          ),
          Expanded(
            child: Text(
              layerLabels[layer]!,
              style: const TextStyle(fontSize: 13),
            ),
          ),
          if (index >= 0) ...[
            IconButton(
              tooltip: '上移${layerLabels[layer]}',
              onPressed:
                  vm.busy || index == 0 || vm.settings.rules.mode == 'original'
                  ? null
                  : () => vm.updateSettings((settings) {
                      final value = settings.rules.layers.removeAt(index);
                      settings.rules.layers.insert(index - 1, value);
                    }),
              icon: const Icon(Icons.arrow_upward_rounded, size: 18),
            ),
            IconButton(
              tooltip: '下移${layerLabels[layer]}',
              onPressed:
                  vm.busy ||
                      index == vm.settings.rules.layers.length - 1 ||
                      vm.settings.rules.mode == 'original'
                  ? null
                  : () => vm.updateSettings((settings) {
                      final value = settings.rules.layers.removeAt(index);
                      settings.rules.layers.insert(index + 1, value);
                    }),
              icon: const Icon(Icons.arrow_downward_rounded, size: 18),
            ),
          ],
        ],
      ),
    ),
  );

  Widget _naming(BuildContext context) => SectionPanel(
    title: '文件分类与命名',
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SwitchListTile.adaptive(
          contentPadding: EdgeInsets.zero,
          title: const Text('按照片格式分类', style: TextStyle(fontSize: 13)),
          subtitle: const Text(
            'JPG、ARW、DNG 等分别归档',
            style: TextStyle(fontSize: 12),
          ),
          value: vm.settings.rules.separatePhotos,
          onChanged: vm.busy
              ? null
              : (value) =>
                    vm.updateSettings((s) => s.rules.separatePhotos = value),
        ),
        SwitchListTile.adaptive(
          contentPadding: EdgeInsets.zero,
          title: const Text('单独存放代理与附属文件', style: TextStyle(fontSize: 13)),
          subtitle: const Text(
            'XML、SRT、LRF、XMP 等独立分类',
            style: TextStyle(fontSize: 12),
          ),
          value: vm.settings.rules.separateSidecars,
          onChanged: vm.busy
              ? null
              : (value) =>
                    vm.updateSettings((s) => s.rules.separateSidecars = value),
        ),
        SwitchListTile.adaptive(
          contentPadding: EdgeInsets.zero,
          title: const Text('LRF 重命名为 .mp4', style: TextStyle(fontSize: 13)),
          subtitle: const Text(
            '仅改文件名并添加 _LRF 后缀，不转码',
            style: TextStyle(fontSize: 12),
          ),
          value: vm.settings.rules.renameLrf,
          onChanged: vm.busy
              ? null
              : (value) => vm.updateSettings((s) => s.rules.renameLrf = value),
        ),
        const Divider(),
        BoundField(
          label: '文件名模板',
          value: vm.settings.rules.filename,
          hint: '留空以保留原文件名',
          enabled: !vm.busy,
          helper: '支持 {date}、{time}、{model}、{original}；扩展名自动保留。',
          onChanged: (value) =>
              vm.updateSettings((s) => s.rules.filename = value),
        ),
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children: [
            for (final entry in {
              '保留原名': '',
              '日期 + 原名': '{date}_{original}',
              '日期 + 时间 + 原名': '{date}_{time}_{original}',
            }.entries)
              ActionChip(
                label: Text(entry.key, style: const TextStyle(fontSize: 12)),
                onPressed: vm.busy
                    ? null
                    : () => vm.updateSettings(
                        (s) => s.rules.filename = entry.value,
                      ),
              ),
          ],
        ),
        const Divider(),
        const SafetyNotes(),
        const SizedBox(height: 12),
        Text(
          '无效路径字符会替换为下划线。同名但内容不同的文件自动添加序号；'
          '与磁盘已有文件的最终冲突在传输时检测，以结果清单为准。',
          style: TextStyle(
            fontSize: 12,
            color: context.colors.onSurfaceVariant,
          ),
        ),
      ],
    ),
  );
}

class LogsPage extends StatelessWidget {
  final AppController vm;
  final VoidCallback copy;
  final VoidCallback export;
  final void Function(ImportReport) showReport;
  const LogsPage({
    super.key,
    required this.vm,
    required this.copy,
    required this.export,
    required this.showReport,
  });
  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const EdgeInsets.only(bottom: 20),
    child: Column(
      children: [
        SectionPanel(
          title: '本次传输',
          trailing: Wrap(
            spacing: 8,
            children: [
              TextButton.icon(
                onPressed: vm.logText.isEmpty ? null : copy,
                icon: const Icon(Icons.copy_outlined, size: 16),
                label: const Text('复制日志'),
              ),
              OutlinedButton.icon(
                onPressed: vm.logText.isEmpty ? null : export,
                icon: const Icon(Icons.file_download_outlined, size: 17),
                label: const Text('导出日志'),
              ),
            ],
          ),
          child: vm.logs.isEmpty && vm.report == null
              ? const Center(
                  child: EmptyContent(
                    icon: Icons.fact_check_outlined,
                    title: '每一次归档，都有记录',
                    message: '完成扫描或导入后，文件日志和校验结果会显示在这里。',
                  ),
                )
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (vm.report != null) ...[
                      Row(
                        children: [
                          ToneBadge(
                            label: reportLabel(vm.report!.status),
                            color: vm.report!.status == 'completed'
                                ? context.tones.success
                                : context.tones.warning,
                            background: vm.report!.status == 'completed'
                                ? context.tones.successContainer
                                : context.tones.warningContainer,
                          ),
                          const SizedBox(width: 14),
                          Expanded(
                            child: Text(
                              entrySummary(vm.report!),
                              style: const TextStyle(fontSize: 12),
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      if (vm.report!.manifestPath.isNotEmpty)
                        SelectableText(
                          '导入清单：${vm.report!.manifestPath}',
                          style: TextStyle(
                            fontSize: 12,
                            color: context.colors.onSurfaceVariant,
                          ),
                        ),
                      const Divider(),
                    ],
                    SizedBox(
                      height: 310,
                      child: DecoratedBox(
                        decoration: BoxDecoration(
                          color: context.colors.surfaceContainerLow,
                          borderRadius: BorderRadius.circular(14),
                        ),
                        child: ListView.builder(
                          primary: false,
                          padding: const EdgeInsets.all(14),
                          itemCount: vm.logs.length,
                          itemBuilder: (_, index) => Padding(
                            padding: const EdgeInsets.symmetric(vertical: 5),
                            child: SelectableText(
                              vm.logs[index],
                              style: TextStyle(
                                fontSize: 12,
                                fontFamily: 'Consolas',
                                color: logForeground(context, vm.logs[index]),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                    if (vm.report != null) ...[
                      const SizedBox(height: 14),
                      TextButton(
                        onPressed: () => showReport(vm.report!),
                        child: const Text('查看逐文件结果与 SHA-256'),
                      ),
                    ],
                  ],
                ),
        ),
        const SizedBox(height: 18),
        SectionPanel(
          title: '导入记录',
          trailing: ToneBadge(label: '${vm.history.length} 条'),
          child: vm.history.isEmpty
              ? Padding(
                  padding: const EdgeInsets.symmetric(vertical: 20),
                  child: Text(
                    '暂无导入记录。任务清单只保存在这台电脑。',
                    style: TextStyle(color: context.colors.onSurfaceVariant),
                  ),
                )
              : Column(
                  children: [
                    for (final report in vm.history)
                      ListTile(
                        contentPadding: EdgeInsets.zero,
                        leading: Icon(
                          report.status == 'completed'
                              ? Icons.verified_outlined
                              : Icons.error_outline,
                          color: report.status == 'completed'
                              ? context.tones.success
                              : context.tones.warning,
                        ),
                        title: Text(
                          report.root,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(fontSize: 13),
                        ),
                        subtitle: Text(
                          '${DateTime.parse(report.started).toLocal()} · ${entrySummary(report)}',
                          style: const TextStyle(fontSize: 12),
                        ),
                        trailing: const Icon(Icons.chevron_right),
                        onTap: () => showReport(report),
                      ),
                  ],
                ),
        ),
      ],
    ),
  );
}

class SettingsPage extends StatelessWidget {
  final AppController vm;
  final Future<void> Function(String) openDirectory;
  final Future<void> Function(bool) browse;
  final Future<void> Function() importLegacy;
  final Future<void> Function() browseFastCopy;
  const SettingsPage({
    super.key,
    required this.vm,
    required this.openDirectory,
    required this.browse,
    required this.importLegacy,
    required this.browseFastCopy,
  });
  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const EdgeInsets.only(bottom: 20),
    child: Column(
      children: [
        SectionPanel(
          title: '外观',
          trailing: const ToneBadge(label: '蓝灰色'),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SegmentedButton<String>(
                key: const ValueKey('theme-mode-selector'),
                showSelectedIcon: false,
                segments: const [
                  ButtonSegment(
                    value: themeModeSystem,
                    icon: Icon(Icons.brightness_auto_outlined, size: 18),
                    label: Text('跟随系统'),
                  ),
                  ButtonSegment(
                    value: themeModeLight,
                    icon: Icon(Icons.light_mode_outlined, size: 18),
                    label: Text('浅色'),
                  ),
                  ButtonSegment(
                    value: themeModeDark,
                    icon: Icon(Icons.dark_mode_outlined, size: 18),
                    label: Text('深色'),
                  ),
                ],
                selected: {vm.settings.themeMode},
                onSelectionChanged: (values) => vm.setThemeMode(values.first),
              ),
              const SizedBox(height: 12),
              Text(
                '立即切换并自动保存。选择“跟随系统”时，与 Windows 的应用颜色设置保持一致。',
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
        const SizedBox(height: 18),
        SectionPanel(
          title: '复制方式',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                '任务开始后锁定引擎。三种方式均保留源文件、禁止静默覆盖，并由 CAM 最终校验 SHA-256。',
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 12),
              RadioGroup<String>(
                groupValue: vm.settings.copyMode,
                onChanged: (value) {
                  if (!vm.busy && value != null) {
                    vm.updateSettings((s) => s.copyMode = value);
                  }
                },
                child: Column(
                  children: [
                    for (final entry in copyModeLabels.entries)
                      RadioListTile<String>(
                        key: ValueKey('copy-mode-${entry.key}'),
                        value: entry.key,
                        enabled: !vm.busy,
                        contentPadding: EdgeInsets.zero,
                        title: Text(
                          entry.value,
                          style: const TextStyle(fontSize: 14),
                        ),
                        subtitle: Text(switch (entry.key) {
                          copyModeExternal =>
                            '调用你选择的 FastCopy.exe；需要自行安装并确认适用许可。',
                          copyModeEmbedded =>
                            '独立后台程序，集成固定提交的开源 FastCopy GPL 3.x C++ 核心。',
                          _ => '现有 Dart 流式复制引擎，无需额外程序，默认推荐。',
                        }, style: const TextStyle(fontSize: 12)),
                      ),
                  ],
                ),
              ),
              if (vm.settings.copyMode == copyModeExternal) ...[
                const SizedBox(height: 10),
                BoundField(
                  label: '外部 FastCopy.exe 路径',
                  value: vm.settings.externalFastCopyPath,
                  onBrowse: browseFastCopy,
                  enabled: !vm.busy,
                  onChanged: (value) =>
                      vm.updateSettings((s) => s.externalFastCopyPath = value),
                  helper: '只对本次任务的独立暂存目录执行复制，不修改 CAM 归档规则。',
                ),
              ],
              const SizedBox(height: 10),
              Text(
                '引擎不可用会明确报错，不会自动切换。FastCopy 模式逐文件调用，额外执行 CAM 内容校验；实际速度取决于文件与磁盘，不保证更快。外部模式不伪造文件内字节进度。',
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                  height: 1.7,
                ),
              ),
            ],
          ),
        ),
        const SizedBox(height: 18),
        SectionPanel(
          title: '偏好设置',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 740),
                child: BoundField(
                  label: '常用目标素材库',
                  value: vm.settings.destination,
                  onBrowse: () => browse(false),
                  enabled: !vm.busy,
                  onChanged: (value) =>
                      vm.updateSettings((s) => s.destination = value),
                  helper: '与归档规则、分类偏好一起保存在本机。',
                ),
              ),
              SwitchListTile.adaptive(
                contentPadding: EdgeInsets.zero,
                title: const Text('完成提示音', style: TextStyle(fontSize: 14)),
                subtitle: const Text(
                  '全部校验完成后播放系统提示音',
                  style: TextStyle(fontSize: 12),
                ),
                value: vm.settings.sound,
                onChanged: vm.busy
                    ? null
                    : (value) => vm.updateSettings((s) => s.sound = value),
              ),
              const Divider(),
              Wrap(
                spacing: 12,
                runSpacing: 12,
                children: [
                  OutlinedButton.icon(
                    onPressed: () => openDirectory(vm.dataDirectory),
                    icon: const Icon(Icons.folder_open_outlined, size: 18),
                    label: const Text('打开配置目录'),
                  ),
                  OutlinedButton.icon(
                    onPressed: vm.busy || vm.planning ? null : importLegacy,
                    icon: const Icon(
                      Icons.settings_backup_restore_rounded,
                      size: 18,
                    ),
                    label: const Text('导入 Electron 版设置'),
                  ),
                ],
              ),
              const SizedBox(height: 14),
              SelectableText(
                vm.dataDirectory,
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 8),
              Text(
                '新旧版本使用独立配置目录。导入设置只读取你选择的 JSON 文件。',
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
        const SizedBox(height: 18),
        SectionPanel(
          title: '存储卡与设备记忆',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                '通过磁盘卷序列号记住设备名称。格式化存储卡后可能需要重新绑定。',
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 14),
              OutlinedButton.icon(
                onPressed:
                    vm.busy ||
                        vm.sourceDrive?.serial.isNotEmpty != true ||
                        vm.settings.device.trim().isEmpty
                    ? null
                    : () => vm.updateSettings(
                        (s) => s.bindings[vm.sourceDrive!.serial] = s.device
                            .trim(),
                      ),
                icon: const Icon(Icons.link_rounded, size: 17),
                label: const Text('将当前来源绑定到设备名称'),
              ),
              if (vm.settings.bindings.isEmpty)
                const Padding(
                  padding: EdgeInsets.only(top: 18),
                  child: Text(
                    '暂无绑定。先在工作台选择来源并填写设备名称。',
                    style: TextStyle(fontSize: 12),
                  ),
                ),
              for (final binding in vm.settings.bindings.entries)
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  leading: const Icon(Icons.sd_storage_outlined),
                  title: Text(
                    binding.value,
                    style: const TextStyle(fontSize: 13),
                  ),
                  subtitle: Text(
                    '卷序列号 ${binding.key}',
                    style: const TextStyle(fontSize: 12),
                  ),
                  trailing: TextButton(
                    onPressed: vm.busy
                        ? null
                        : () => vm.updateSettings(
                            (s) => s.bindings.remove(binding.key),
                          ),
                    child: const Text('解除绑定'),
                  ),
                ),
            ],
          ),
        ),
        const SizedBox(height: 18),
        SectionPanel(
          title: '关于 CAM',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                'Flutter 迭代版 · $appVersion',
                style: TextStyle(fontSize: 15, fontWeight: FontWeight.w600),
              ),
              const SizedBox(height: 10),
              Text(
                '面向摄影与剪辑的本地素材归档工具。\n'
                '蓝灰色 Material 3 主题 · 扫描、复制、校验和设置均在本机完成。',
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                  height: 1.9,
                ),
              ),
            ],
          ),
        ),
      ],
    ),
  );
}
