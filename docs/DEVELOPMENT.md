# Development and Windows builds

CAM 2.2.0 uses Flutter / Dart for its interface and application logic.
Windows FFI handles drive information and safe file commits.
The optional embedded FastCopy core runs as a separate GPL C++ helper.

## Requirements

- Windows x64.
- Flutter supporting the Dart constraint in `pubspec.yaml`. The delivered build
  was tested with Flutter 3.47.9 / Dart 3.13.7.
- Visual Studio 2022 or Build Tools with Desktop development with C++,
  CMake, and a Windows SDK.
- MSVC v143 and Windows SDK 10.0.26100.0 were used for the published build.

Keep dependencies pinned with `pubspec.lock`.

## Run and build

```powershell
flutter pub get
flutter analyze
flutter test test
flutter run -d windows
flutter build windows --release
```

The Windows CMake build also builds and installs the embedded helper.
The pinned upstream source is included in `third_party/`; building the helper
does not require downloading a different FastCopy version.

Project scripts can locate Flutter from `FLUTTER_SDK`, PATH, or a sibling
`CAM-Toolchains/flutter` directory:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/flutter.ps1 -Task get
powershell -ExecutionPolicy Bypass -File scripts/flutter.ps1 -Task run
powershell -ExecutionPolicy Bypass -File scripts/package.ps1
```

`scripts/package.ps1` creates `release/CAM-2.2.0-win64/` and its ZIP,
including the complete corresponding native helper source and licenses.

## Tests

```powershell
flutter analyze
flutter test test
flutter test integration_test/appearance_desktop_test.dart -d windows
flutter test integration_test/desktop_test.dart -d windows
```

Optional engine/network tests require explicit fixtures:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test-copy-engines.ps1 `
  -ExternalFastCopy 'C:\Tools\FastCopy\FastCopy.exe' -Network
```

The external executable must be supplied by the developer and is not bundled.
Network tests require an already accessible local SMB administrative share for
their newly created temporary fixtures. They do not create a share, change
credentials, or alter firewall rules. Missing optional prerequisites are skipped;
do not report skipped tests as passed.

Published 2.2.0 verification: static analysis clean, 91 core/widget tests passed
with native, external, and SMB test paths enabled; Windows appearance integration
passed with real copy/hash verification. Tested window sizes: 1280x800,
1920x1080 and 1000x720. These checks do not replace physical-device/NAS testing.

## Layout

```text
lib/
  main.dart               App bootstrap and system/light/dark themes
  app_controller.dart     Shared state, preferences, selection and task control
  core/                   Scan, archive rules, copy adapters, SHA-256 and Windows I/O
  ui/                     Theme, workspace, rules, logs, settings and dialogs
native/fastcopy/           GPL helper glue and CMake build
third_party/              Complete pinned upstream source and original archive
windows/                  Flutter Windows runner
test/                     Core and widget tests
integration_test/         Windows desktop integration tests
scripts/                  Development, build, package and smoke checks
docs/                     User guide and development notes
licenses/                 Third-party license texts
```

`CAM_FLUTTER_DATA` selects an isolated configuration directory for testing.
`CAM_FLUTTER_VERIFICATION` selects an output directory for integration evidence.
Do not publish raw local verification logs, personal configuration, or real media.

See `native/fastcopy/README.md` for the helper protocol, upstream commit and
licensing. `THIRD-PARTY-NOTICES.md` documents the bundled dependencies.
