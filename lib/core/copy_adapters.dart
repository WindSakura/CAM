import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:path/path.dart' as p;

import 'models.dart';
import 'windows_io.dart';

const embeddedFastCopyCommit = '72655443c775af09a69cc2fd2aa6a602b4d987c9';

String embeddedFastCopyPath() =>
    Platform.environment['CAM_FASTCOPY_WORKER'] ??
    p.join(
      p.dirname(Platform.resolvedExecutable),
      'engines',
      'fastcopy',
      'cam_fastcopy_worker.exe',
    );

Future<void> checkCopyEngine(String mode, String externalPath) async {
  if (mode == copyModeDart) return;
  if (!{copyModeExternal, copyModeEmbedded}.contains(mode)) {
    throw const FormatException('未知复制引擎，未开始任务');
  }
  final executable = mode == copyModeExternal
      ? externalPath.trim()
      : embeddedFastCopyPath();
  if (!p.isAbsolute(executable) || !await File(executable).exists()) {
    throw FileSystemException(
      mode == copyModeExternal
          ? '未找到外部 FastCopy.exe，请在设置中选择程序'
          : '未找到 CAM 内置 FastCopy 引擎，请运行构建脚本或重新安装',
      executable,
    );
  }
}

class NativeCopyResult {
  final String? verifiedHash;
  const NativeCopyResult(this.verifiedHash);
}

/// The destination is an exclusive, empty directory owned by this import.
/// Never pass the user's actual archive directory to an external copy tool.
Future<NativeCopyResult> copyWithNativeEngine({
  required String mode,
  required String externalPath,
  required String source,
  required String stage,
  required int size,
  required bool Function() cancelled,
  required void Function(String kind, int bytes) progress,
}) async {
  await checkCopyEngine(mode, externalPath);
  source = storagePath(source);
  stage = storagePath(stage);
  final embedded = mode == copyModeEmbedded;
  final executable = embedded ? embeddedFastCopyPath() : externalPath.trim();
  final arguments = embedded
      ? [source, stage]
      : [
          '/cmd=noexist_only',
          '/no_ui',
          '/error_stop=FALSE',
          '/force_start',
          '/speed=full',
          '/verify=FALSE',
          '/log=FALSE',
          '/filelog=FALSE',
          '/postproc=FALSE',
          source,
          '/to=$stage', // FastCopy requires /to to be the final argument.
        ];
  final process = await Process.start(executable, arguments, runInShell: false);
  String? hash;
  String? protocolError;
  String? failedPath;
  int? winError;
  var doneEvents = 0;
  final outputDone = () async {
    try {
      await for (final line
          in process.stdout
              .transform(const Utf8Decoder(allowMalformed: true))
              .transform(const LineSplitter())) {
        if (!embedded) continue;
        try {
          final event = jsonDecode(line) as Map<String, dynamic>;
          switch (event['event']) {
            case 'progress':
              final copied = (event['copied'] as num).toInt().clamp(0, size);
              final verified = (event['verified'] as num).toInt().clamp(
                0,
                size,
              );
              if (verified > 0) {
                progress('verify', verified);
              } else {
                progress('copy', copied);
              }
            case 'done':
              doneEvents++;
              if (event['verified'] != true ||
                  event['sha256'] is! String ||
                  !RegExp(r'^[a-fA-F0-9]{64}$')
                      .hasMatch(event['sha256'] as String)) {
                protocolError = '内置引擎未提供有效 SHA-256 校验结果';
              } else {
                hash = (event['sha256'] as String).toLowerCase();
              }
            case 'error':
              protocolError = event['message']?.toString() ?? '内置引擎失败';
              failedPath = event['path'] as String?;
              winError = (event['winError'] as num?)?.toInt();
            default:
              protocolError = '内置引擎返回未知消息';
          }
        } catch (_) {
          protocolError = '内置引擎返回了无效消息';
        }
      }
    } catch (error) {
      protocolError = '无法读取复制引擎结果：$error';
    }
  }();
  final errorsDone = () async {
    final error = StringBuffer();
    await for (final chunk in process.stderr.transform(
      const Utf8Decoder(allowMalformed: true),
    )) {
      if (error.length < 8192) error.write(chunk);
    }
    return error.toString();
  }();
  int? exitCode;
  Future<void> closeInput() async {
    try {
      await process.stdin.close();
    } catch (_) {
      /* Child may have exited. */
    }
  }

  try {
    if (!embedded) await closeInput();
    // Native stdin stays open: EOF means the parent died and the worker aborts.
    while (exitCode == null) {
      if (cancelled()) {
        if (embedded) {
          try {
            process.stdin.write('c');
            await process.stdin.flush();
          } catch (_) {
            /* A simultaneous child exit is handled below. */
          }
        } else {
          process.kill();
        }
        exitCode = await process.exitCode.timeout(
          const Duration(seconds: 3),
          onTimeout: () async {
            process.kill();
            return process.exitCode;
          },
        );
        break;
      }
      exitCode = await Future.any<int?>([
        process.exitCode,
        Future<int?>.delayed(const Duration(milliseconds: 40), () => null),
      ]);
    }
    await outputDone;
    final errors = await errorsDone;
    if (cancelled()) throw const FileSystemException('复制已取消');
    if (exitCode != 0 || protocolError != null) {
      final path = failedPath?.isNotEmpty == true
          ? storagePath(failedPath!)
          : source;
      final error = FileSystemException(
        protocolError ??
            '复制引擎退出（代码 $exitCode）${errors.isEmpty ? '' : '：$errors'}',
        path,
        winError == null || winError == 0
            ? null
            : OSError('Windows', winError!),
      );
      throw FileSystemException(
        storageErrorMessage(error, path),
        path,
        error.osError,
      );
    }
    if (embedded && (doneEvents != 1 || hash == null)) {
      throw const FileSystemException('内置引擎缺少完成及校验确认，不能视为成功');
    }
    final output = File(p.join(stage, p.basename(source)));
    if (!await output.exists() || (await output.length()) != size) {
      throw const FileSystemException('复制引擎未生成完整的预期文件');
    }
    progress('copy', size);
    return NativeCopyResult(hash);
  } finally {
    // Wait for all writes to stop before the caller removes its staging folder.
    if (exitCode == null) {
      process.kill();
      await process.exitCode;
    }
    await closeInput();
    await outputDone;
    await errorsDone;
  }
}
