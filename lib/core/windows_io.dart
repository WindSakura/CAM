import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';
import 'package:path/path.dart' as p;

import 'models.dart';
import 'storage_paths.dart';

typedef _MoveNative = Int32 Function(Pointer<Utf16>, Pointer<Utf16>, Uint32);
typedef _MoveDart = int Function(Pointer<Utf16>, Pointer<Utf16>, int);
typedef _ErrorNative = Uint32 Function();
typedef _ErrorDart = int Function();
typedef _AttributesNative = Uint32 Function(Pointer<Utf16>);
typedef _AttributesDart = int Function(Pointer<Utf16>);
typedef _SpaceNative = Int32 Function(
  Pointer<Utf16>,
  Pointer<Uint64>,
  Pointer<Uint64>,
  Pointer<Uint64>,
);
typedef _SpaceDart = int Function(
  Pointer<Utf16>,
  Pointer<Uint64>,
  Pointer<Uint64>,
  Pointer<Uint64>,
);
typedef _DrivesNative = Uint32 Function(Uint32, Pointer<Utf16>);
typedef _DrivesDart = int Function(int, Pointer<Utf16>);
typedef _TypeNative = Uint32 Function(Pointer<Utf16>);
typedef _TypeDart = int Function(Pointer<Utf16>);
typedef _VolumeNative = Int32 Function(
  Pointer<Utf16>,
  Pointer<Utf16>,
  Uint32,
  Pointer<Uint32>,
  Pointer<Uint32>,
  Pointer<Uint32>,
  Pointer<Utf16>,
  Uint32,
);
typedef _VolumeDart = int Function(
  Pointer<Utf16>,
  Pointer<Utf16>,
  int,
  Pointer<Uint32>,
  Pointer<Uint32>,
  Pointer<Uint32>,
  Pointer<Utf16>,
  int,
);

final _kernel = Platform.isWindows ? DynamicLibrary.open('kernel32.dll') : null;
final _mpr = Platform.isWindows ? DynamicLibrary.open('mpr.dll') : null;
typedef _ConnectionNative = Uint32 Function(
  Pointer<Utf16>,
  Pointer<Utf16>,
  Pointer<Uint32>,
);
typedef _ConnectionDart = int Function(
  Pointer<Utf16>,
  Pointer<Utf16>,
  Pointer<Uint32>,
);

String _extended(String path) {
  return extendedWindowsPath(p.absolute(normalWindowsPath(path)));
}

/// Resolve a mapped drive in the current user's session without connecting or
/// collecting credentials. Direct UNC paths also avoid elevation-dependent maps.
String storagePath(String value) {
  if (!Platform.isWindows) return p.normalize(value.trim());
  final path = normalWindowsPath(value);
  if (!RegExp(r'^[a-zA-Z]:\\').hasMatch(path)) return path;
  final drive = path.substring(0, 2).toNativeUtf16();
  var capacity = 1024;
  try {
    while (capacity <= 32768) {
      final remote = calloc<Uint16>(capacity).cast<Utf16>();
      final length = calloc<Uint32>()..value = capacity;
      try {
        final code = _mpr!.lookupFunction<_ConnectionNative, _ConnectionDart>(
          'WNetGetConnectionW',
        )(drive, remote, length);
        if (code == 0) {
          return normalWindowsPath(
            p.windows.join(remote.toDartString(), path.substring(3)),
          );
        }
        if (code != 234 || length.value <= capacity) break; // ERROR_MORE_DATA
        capacity = length.value;
      } finally {
        calloc.free(remote);
        calloc.free(length);
      }
    }
    return path;
  } finally {
    calloc.free(drive);
  }
}

String storageErrorMessage(Object error, String path, {String? role}) {
  final code = error is FileSystemException ? error.osError?.errorCode : null;
  final network =
      isUncPath(path) || (Platform.isWindows && isUncPath(storagePath(path)));
  final prefix = role == null ? '' : '$role：';
  if (network) {
    final reason = switch (code) {
      5 || 65 || 86 || 1326 || 1219 => '无权访问网络共享或登录凭据不可用。请先在资源管理器中登录共享，再重试。',
      53 ||
      64 ||
      67 ||
      121 ||
      1231 ||
      1232 ||
      2250 => '网络共享不可达或连接已断开。请检查服务器、共享名和网络连接，再重试。',
      _ => '网络位置访问失败。请确认共享仍在线且当前 Windows 用户具有相应权限。',
    };
    return '$prefix$reason\n路径：$path\n原始错误：$error';
  }
  return '$prefix$error';
}

Future<void> ensureNetworkShare(String path) async {
  final root = uncShareRoot(path);
  if (root == null) return;
  try {
    await Directory(root).resolveSymbolicLinks();
  } on FileSystemException catch (error) {
    throw FileSystemException(
      storageErrorMessage(error, root),
      root,
      error.osError,
    );
  }
}

/// MoveFileExW without REPLACE_EXISTING commits on the same volume and refuses
/// a concurrent destination. Dart File.rename would replace an existing file.
void publishWithoutOverwrite(String temporary, String destination) {
  if (!Platform.isWindows) {
    throw UnsupportedError('此版本的安全文件提交目前仅支持 Windows。');
  }
  final source = _extended(temporary).toNativeUtf16();
  final target = _extended(destination).toNativeUtf16();
  try {
    final move = _kernel!.lookupFunction<_MoveNative, _MoveDart>('MoveFileExW');
    if (move(source, target, 0) == 0) {
      final code = _kernel!.lookupFunction<_ErrorNative, _ErrorDart>(
        'GetLastError',
      )();
      throw FileSystemException(
        code == 80 || code == 183 ? '目标文件在传输期间被创建，已停止提交，未覆盖已有文件' : '无法提交已复制文件',
        destination,
        OSError('MoveFileExW', code),
      );
    }
  } finally {
    calloc.free(source);
    calloc.free(target);
  }
}

bool isReparsePoint(String path) {
  if (!Platform.isWindows) {
    return FileSystemEntity.typeSync(path, followLinks: false) ==
        FileSystemEntityType.link;
  }
  final pointer = _extended(path).toNativeUtf16();
  try {
    final attributes = _kernel!
        .lookupFunction<_AttributesNative, _AttributesDart>(
          'GetFileAttributesW',
        )(pointer);
    return attributes != 0xffffffff && attributes & 0x400 != 0;
  } finally {
    calloc.free(pointer);
  }
}

({int free, int total})? diskSpace(String path) {
  if (!Platform.isWindows) return null;
  final pointer = _extended(path).toNativeUtf16();
  final available = calloc<Uint64>();
  final total = calloc<Uint64>();
  final free = calloc<Uint64>();
  try {
    final ok = _kernel!.lookupFunction<_SpaceNative, _SpaceDart>(
      'GetDiskFreeSpaceExW',
    )(pointer, available, total, free);
    return ok == 0 ? null : (free: available.value, total: total.value);
  } finally {
    calloc.free(pointer);
    calloc.free(available);
    calloc.free(total);
    calloc.free(free);
  }
}

List<StorageDrive> listDrives() {
  if (!Platform.isWindows) return [];
  final buffer = calloc<Uint16>(1024).cast<Utf16>();
  final volumeName = calloc<Uint16>(261).cast<Utf16>();
  final serial = calloc<Uint32>();
  final maxComponent = calloc<Uint32>();
  final flags = calloc<Uint32>();
  final filesystem = calloc<Uint16>(261).cast<Utf16>();
  try {
    final length = _kernel!.lookupFunction<_DrivesNative, _DrivesDart>(
      'GetLogicalDriveStringsW',
    )(1024, buffer);
    if (length == 0 || length >= 1024) return [];
    final names = String.fromCharCodes(
      buffer.cast<Uint16>().asTypedList(length),
    ).split('\u0000').where((s) => s.isNotEmpty);
    final result = <StorageDrive>[];
    for (final path in names) {
      final pointer = path.toNativeUtf16();
      try {
        final type = _kernel!.lookupFunction<_TypeNative, _TypeDart>(
          'GetDriveTypeW',
        )(pointer);
        if (type != 2 && type != 3 && type != 4) continue;
        final remote = type == 4;
        // A disconnected mapped disk may block volume probing for a long time.
        // Enumerate it by mapping; scan/import will report reachability errors.
        if (remote) {
          result.add(
            StorageDrive(
              path: path,
              label: storagePath(path),
              serial: '',
              removable: false,
              network: true,
              free: 0,
              total: 0,
            ),
          );
          continue;
        }
        volumeName.cast<Uint16>().value = 0;
        serial.value = 0;
        _kernel!.lookupFunction<_VolumeNative, _VolumeDart>(
          'GetVolumeInformationW',
        )(
          pointer,
          volumeName,
          261,
          serial,
          maxComponent,
          flags,
          filesystem,
          261,
        );
        final space = diskSpace(path);
        result.add(
          StorageDrive(
            path: path,
            label: volumeName.toDartString().isNotEmpty
                ? volumeName.toDartString()
                : (type == 2 ? '可移动磁盘' : '本地磁盘'),
            serial: serial.value == 0 ? '' : serial.value.toRadixString(16),
            removable: type == 2,
            free: space?.free ?? 0,
            total: space?.total ?? 0,
          ),
        );
      } finally {
        calloc.free(pointer);
      }
    }
    return result;
  } finally {
    calloc.free(buffer);
    calloc.free(volumeName);
    calloc.free(serial);
    calloc.free(maxComponent);
    calloc.free(flags);
    calloc.free(filesystem);
  }
}
