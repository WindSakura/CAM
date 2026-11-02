import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

Future<bool> copyText(BuildContext context, String text) async {
  for (var attempt = 0; attempt < 3; attempt++) {
    try {
      await Clipboard.setData(ClipboardData(text: text));
      return true;
    } on PlatformException {
      if (attempt < 2) {
        await Future<void>.delayed(Duration(milliseconds: 60 * (attempt + 1)));
      }
    }
  }
  if (context.mounted) {
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(const SnackBar(content: Text('剪贴板暂不可用，请稍后重试；日志也可以导出为文件。')));
  }
  return false;
}
