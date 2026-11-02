import 'package:flutter/material.dart';

import '../core/models.dart';
import 'theme.dart';

class SectionPanel extends StatelessWidget {
  final String title;
  final Widget? trailing;
  final Widget child;
  final EdgeInsets padding;
  const SectionPanel({
    super.key,
    required this.title,
    required this.child,
    this.trailing,
    this.padding = const EdgeInsets.all(16),
  });
  @override
  Widget build(BuildContext context) => Container(
    padding: padding,
    decoration: BoxDecoration(
      color: context.tones.panel,
      borderRadius: BorderRadius.circular(12),
      border: Border.all(color: context.tones.border),
    ),
    child: Material(
      type: MaterialType.transparency,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  title,
                  style: Theme.of(context).textTheme.titleMedium,
                ),
              ),
              ?trailing,
            ],
          ),
          const SizedBox(height: 12),
          child,
        ],
      ),
    ),
  );
}

class BoundField extends StatefulWidget {
  final String label;
  final String value;
  final String? hint;
  final String? helper;
  final bool enabled;
  final bool monospace;
  final bool inline;
  final ValueChanged<String> onChanged;
  final VoidCallback? onBrowse;
  const BoundField({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
    this.hint,
    this.helper,
    this.enabled = true,
    this.monospace = false,
    this.inline = false,
    this.onBrowse,
  });
  @override
  State<BoundField> createState() => _BoundFieldState();
}

class _BoundFieldState extends State<BoundField> {
  late final TextEditingController controller;
  @override
  void initState() {
    super.initState();
    controller = TextEditingController(text: widget.value);
  }

  @override
  void didUpdateWidget(covariant BoundField oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (controller.text != widget.value) controller.text = widget.value;
  }

  @override
  void dispose() {
    controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final field = Semantics(
      label: widget.label,
      child: TextField(
        controller: controller,
        enabled: widget.enabled,
        onChanged: widget.onChanged,
        style: TextStyle(
          fontSize: 14,
          fontFamily: widget.monospace ? 'Consolas' : null,
          fontFamilyFallback: const ['Microsoft YaHei UI'],
        ),
        decoration: InputDecoration(
          hintText: widget.hint,
          contentPadding: widget.inline
              ? const EdgeInsets.symmetric(horizontal: 10, vertical: 11)
              : null,
          suffixIcon: widget.onBrowse == null
              ? null
              : IconButton(
                  tooltip: '浏览${widget.label}',
                  icon: const Icon(Icons.folder_open_rounded, size: 20),
                  onPressed: widget.enabled ? widget.onBrowse : null,
                ),
        ),
      ),
    );
    final label = Text(
      widget.label,
      style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600),
    );
    return Padding(
      padding: EdgeInsets.only(bottom: widget.inline ? 10 : 14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (widget.inline)
            Row(
              children: [
                SizedBox(width: 76, child: label),
                Expanded(child: field),
              ],
            )
          else ...[
            label,
            const SizedBox(height: 7),
            field,
          ],
          if (widget.helper != null)
            Padding(
              padding: EdgeInsets.only(top: 6, left: widget.inline ? 76 : 0),
              child: Text(
                widget.helper!,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
        ],
      ),
    );
  }
}

class ToneBadge extends StatelessWidget {
  final String label;
  final Color? color;
  final Color? background;
  const ToneBadge({
    super.key,
    required this.label,
    this.color,
    this.background,
  });
  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
    decoration: BoxDecoration(
      color: background ?? context.colors.surfaceContainerLow,
      borderRadius: BorderRadius.circular(20),
    ),
    child: Text(
      label,
      style: TextStyle(fontSize: 12, color: color ?? context.colors.primary),
    ),
  );
}

class EmptyContent extends StatelessWidget {
  final IconData icon;
  final String title;
  final String message;
  final Widget? action;
  const EmptyContent({
    super.key,
    required this.icon,
    required this.title,
    required this.message,
    this.action,
  });
  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final compact =
          constraints.hasBoundedHeight && constraints.maxHeight < 220;
      return SingleChildScrollView(
        padding: EdgeInsets.symmetric(
          horizontal: 18,
          vertical: compact ? 12 : 38,
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (!compact)
              Container(
                width: 64,
                height: 64,
                decoration: BoxDecoration(
                  color: context.colors.surfaceContainerLow,
                  borderRadius: BorderRadius.circular(22),
                ),
                child: Icon(icon, color: context.colors.primary, size: 28),
              ),
            if (!compact) const SizedBox(height: 18),
            Text(
              title,
              style: Theme.of(context).textTheme.titleMedium,
              textAlign: TextAlign.center,
            ),
            const SizedBox(height: 8),
            Text(
              message,
              style: Theme.of(context).textTheme.bodySmall,
              textAlign: TextAlign.center,
            ),
            if (action != null) ...[const SizedBox(height: 20), action!],
          ],
        ),
      );
    },
  );
}

class SafetyNotes extends StatelessWidget {
  const SafetyNotes({super.key});
  @override
  Widget build(BuildContext context) => Column(
    children: [
      _row(context, Icons.shield_outlined, '保留来源文件', '只复制，不删除存储卡中的素材。'),
      _row(
        context,
        Icons.copy_all_outlined,
        '同名内容一致才跳过',
        '使用 SHA-256 确认，不凭文件名判断。',
      ),
      _row(context, Icons.fact_check_outlined, '复制后逐文件校验', '内容校验与复制进度分开呈现。'),
    ],
  );
  Widget _row(
    BuildContext context,
    IconData icon,
    String title,
    String subtitle,
  ) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 9),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Icon(icon, size: 19, color: context.colors.primary),
        const SizedBox(width: 12),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                title,
                style: const TextStyle(
                  fontSize: 12,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(height: 4),
              Text(
                subtitle,
                style: TextStyle(
                  fontSize: 12,
                  color: context.colors.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
      ],
    ),
  );
}

String entrySummary(ImportReport report) =>
    '成功 ${report.count('success')}   跳过 ${report.count('skipped')}   '
    '失败 ${report.count('failed')}   取消 ${report.count('cancelled')}';

Color logForeground(BuildContext context, String line) {
  final message = line.replaceFirst(RegExp(r'^\d{4}-\d{2}-\d{2}T\S+\s+'), '');
  if (message.startsWith('全部校验完成') ||
      message.startsWith('校验成功 · ') ||
      message.startsWith('一致，已跳过 · ')) {
    return context.tones.success;
  }
  if (RegExp(r'^(失败(?:[：: ·]|$)|扫描失败|后台传输失败|导入清单保存失败|部分文件失败)')
      .hasMatch(message)) {
    return context.colors.error;
  }
  if (message.startsWith('任务已取消') ||
      message.startsWith('扫描已取消') ||
      message.startsWith('暂存目录未能清理')) {
    return context.tones.warning;
  }
  return context.colors.onSurfaceVariant;
}
