import 'package:path/path.dart' as p;

/// The old FastCopy core adds its own extended prefix. Keep stored paths in
/// ordinary Win32 form, and add the prefix only at Windows API boundaries.
String normalWindowsPath(String value) {
  var path = value.trim().replaceAll('/', r'\');
  final lower = path.toLowerCase();
  if (lower.startsWith(r'\\?\unc\')) {
    path = r'\\' + path.substring(8);
  } else if (lower.startsWith(r'\\?\')) {
    path = path.substring(4);
    if (!RegExp(r'^[a-zA-Z]:\\').hasMatch(path)) {
      throw const FormatException('请选择盘符目录或 UNC 共享目录，不支持设备命名空间路径');
    }
  } else if (lower.startsWith(r'\\.\')) {
    throw const FormatException('不支持 Windows 设备命名空间路径');
  }
  return p.windows.normalize(path);
}

String? uncShareRoot(String value) {
  final path = normalWindowsPath(value);
  final match = RegExp(r'^\\\\([^\\]+)\\([^\\]+)(?:\\|$)').firstMatch(path);
  if (match == null) return null;
  return '\\\\${match[1]}\\${match[2]}\\';
}

void validateWindowsStoragePath(String value) {
  final path = normalWindowsPath(value);
  if (path.startsWith(r'\\')) {
    if (uncShareRoot(path) == null) {
      throw const FormatException(r'网络位置需要包含共享名，例如 \\服务器\共享\素材');
    }
  } else if (!RegExp(r'^[a-zA-Z]:\\').hasMatch(path)) {
    throw const FormatException(r'请选择绝对路径，例如 D:\素材 或 \\服务器\共享\素材');
  }
}

String extendedWindowsPath(String value) {
  final path = normalWindowsPath(value);
  validateWindowsStoragePath(path);
  return path.startsWith(r'\\')
      ? r'\\?\UNC\' + path.substring(2)
      : r'\\?\' + path;
}

bool isUncPath(String value) {
  try {
    return uncShareRoot(value) != null;
  } on FormatException {
    return false;
  }
}
