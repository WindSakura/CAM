import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:guizhen_cam/core/storage_paths.dart';
import 'package:guizhen_cam/core/windows_io.dart';
import 'package:guizhen_cam/core/engine.dart';

void main() {
  test(
    'UNC and extended paths normalize once, with case-insensitive prefix',
    () {
      expect(
        normalWindowsPath(r'\\?\UNC\nas\Photos\相机 A\clip.mp4'),
        r'\\nas\Photos\相机 A\clip.mp4',
      );
      expect(
        normalWindowsPath(r'\\?\unc\nas\Photos\a.mp4'),
        r'\\nas\Photos\a.mp4',
      );
      expect(normalWindowsPath(r'\\?\C:\素材\a.mp4'), r'C:\素材\a.mp4');
      expect(normalWindowsPath('//nas/Photos/相机/../A'), r'\\nas\Photos\A');
      for (final value in [r'C:\素材\a.mp4', r'\\nas\Photos\素材\a.mp4']) {
        expect(normalWindowsPath(extendedWindowsPath(value)), value);
        expect(
          extendedWindowsPath(extendedWindowsPath(value)),
          extendedWindowsPath(value),
        );
      }
      expect(uncShareRoot(r'\\nas\Photos\素材'), '\\\\nas\\Photos\\');
      expect(uncShareRoot(r'\\?\UNC\nas\Photos'), '\\\\nas\\Photos\\');
    },
  );
  test('Share names are required and device namespaces are rejected', () {
    for (final value in [
      r'\\nas',
      r'\\nas\',
      r'smb://nas/Photos',
      r'C:relative',
      r'relative',
    ]) {
      expect(() => validateWindowsStoragePath(value), throwsFormatException);
    }
    for (final value in [
      r'\\?\GLOBALROOT\Device\disk',
      r'\\.\PhysicalDrive0',
    ]) {
      expect(() => normalWindowsPath(value), throwsFormatException);
    }
  });
  test('Path guards equate extended aliases and enforce share boundaries', () {
    expect(isWithin(r'\\nas\Photos', r'\\?\UNC\nas\Photos\素材'), isTrue);
    expect(isWithin(r'\\nas\Photos', r'\\nas\Photos-other\素材'), isFalse);
    expect(isWithin(r'\\nas\Photos', r'\\nas\Video\素材'), isFalse);
    expect(isWithin(r'\\nas\Photos\A', r'\\nas\Photos\A\..\B'), isFalse);
    expect(isWithin(r'C:\素材', r'\\?\C:\素材\A.mp4'), isTrue);
  });
  test(
    'Network errors identify permissions or connectivity and keep OS details',
    () {
      for (final code in [53, 64, 67, 1231]) {
        final message = storageErrorMessage(
          FileSystemException(
            'original',
            r'\\nas\Photos\a.mp4',
            OSError('Win32', code),
          ),
          r'\\nas\Photos\a.mp4',
        );
        expect(message, contains('不可达'));
        expect(message, contains('original'));
        expect(message, contains(r'\\nas\Photos\a.mp4'));
      }
      expect(
        storageErrorMessage(
          const FileSystemException(
            'denied',
            r'\\nas\Photos\a.mp4',
            OSError('Win32', 5),
          ),
          r'\\nas\Photos\a.mp4',
        ),
        contains('凭据'),
      );
    },
  );
}
