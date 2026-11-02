import 'package:flutter/material.dart';

import '../core/models.dart';
import 'clipboard.dart';

class PathsDialog extends StatefulWidget {
  final ArchivePlan plan;
  const PathsDialog({super.key, required this.plan});

  @override
  State<PathsDialog> createState() => _PathsDialogState();
}

class _PathsDialogState extends State<PathsDialog> {
  final search = TextEditingController();
  @override
  void dispose() {
    search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final entries = widget.plan.entries
        .where(
          (entry) => entry.destination.toLowerCase().contains(
            search.text.toLowerCase(),
          ),
        )
        .toList();
    return AlertDialog(
      title: const Text('完整目标路径'),
      content: SizedBox(
        width: 900,
        height: 520,
        child: Column(
          children: [
            TextField(
              controller: search,
              autofocus: true,
              onChanged: (_) => setState(() {}),
              decoration: const InputDecoration(
                hintText: '筛选目录或文件名',
                prefixIcon: Icon(Icons.search),
              ),
            ),
            const SizedBox(height: 12),
            Expanded(
              child: ListView.builder(
                itemCount: entries.length,
                itemBuilder: (_, index) => ListTile(
                  dense: true,
                  leading: const Icon(
                    Icons.insert_drive_file_outlined,
                    size: 18,
                  ),
                  title: SelectableText(
                    entries[index].destination,
                    style: const TextStyle(
                      fontSize: 12,
                      fontFamily: 'Consolas',
                    ),
                  ),
                  subtitle: Text(
                    '${entries[index].file.dateLabel} · ${bytesLabel(entries[index].file.size)}',
                    style: const TextStyle(fontSize: 12),
                  ),
                  trailing: IconButton(
                    tooltip: '复制路径',
                    icon: const Icon(Icons.copy_outlined, size: 17),
                    onPressed: () =>
                        copyText(context, entries[index].destination),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
      actions: [
        Text('${entries.length} 个目标文件', style: const TextStyle(fontSize: 12)),
        TextButton(
          onPressed: () => copyText(
            context,
            entries.map((entry) => entry.destination).join('\r\n'),
          ),
          child: const Text('复制筛选结果'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('关闭'),
        ),
      ],
    );
  }
}
