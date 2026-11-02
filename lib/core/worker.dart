import 'dart:async';
import 'dart:isolate';

import 'engine.dart';
import 'models.dart';

void _workerMain(Map<String, dynamic> message) async {
  final send = message['send'] as SendPort;
  final commands = ReceivePort();
  final token = CancelToken();
  commands.listen((command) {
    if (command == 'cancel') token.cancelled = true;
  });
  send.send(commands.sendPort);
  try {
    void emit(TransferActivity activity) => send.send(activity);
    final Object result;
    switch (message['kind']) {
      case 'scan':
        result = await scanMedia(
          message['source'] as String,
          cancel: token,
          emit: emit,
        );
      case 'plan':
        result = await buildPlan(
          source: message['source'] as String,
          files: message['files'] as List<MediaFile>,
          settings: message['settings'] as AppSettings,
        );
      case 'import':
        result = await runImport(
          message['plan'] as ArchivePlan,
          message['manifests'] as String,
          cancel: token,
          emit: emit,
        );
      default:
        throw StateError('未知后台任务');
    }
    send.send({'result': result});
  } catch (error, stack) {
    send.send({'error': error.toString(), 'stack': stack.toString()});
  } finally {
    commands.close();
  }
}

class TaskWorker {
  bool active = false;
  SendPort? _commands;
  bool _cancelPending = false;
  void cancel() {
    _cancelPending = true;
    _commands?.send('cancel');
  }

  Future<T> run<T>(
    String kind,
    Map<String, dynamic> data, {
    ActivityCallback? onActivity,
  }) async {
    if (active) throw StateError('已有任务正在运行');
    active = true;
    _cancelPending = false;
    final messages = ReceivePort();
    final result = Completer<T>();
    void fail(Object error) {
      if (!result.isCompleted) result.completeError(error);
    }

    final subscription = messages.listen((message) {
      if (message is SendPort) {
        _commands = message;
        if (_cancelPending) message.send('cancel');
      } else if (message is TransferActivity) {
        onActivity?.call(message);
      } else if (message is Map && message.containsKey('result')) {
        if (!result.isCompleted) result.complete(message['result'] as T);
      } else if (message is Map && message.containsKey('error')) {
        fail(StateError(message['error'] as String));
      } else if (message is List) {
        fail(StateError('后台任务异常：$message'));
      } else if (message == null && !result.isCompleted) {
        fail(StateError('后台任务意外退出'));
      }
    });
    Isolate? isolate;
    try {
      isolate = await Isolate.spawn(
        _workerMain,
        {'kind': kind, ...data, 'send': messages.sendPort},
        onError: messages.sendPort,
        onExit: messages.sendPort,
        errorsAreFatal: true,
      );
      return await result.future;
    } finally {
      await subscription.cancel();
      messages.close();
      isolate?.kill(priority: Isolate.immediate);
      active = false;
      _commands = null;
    }
  }
}
