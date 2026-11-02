# Third-party notices

This application uses Flutter and Dart, Flutter's Material icon font, and the
dependencies resolved in `pubspec.lock`. Their license texts are included in
the Flutter-generated `data/flutter_assets/NOTICES.Z` and in the accompanying
`licenses` directory where provided.

Direct packages: Flutter / flutter_localizations (BSD-3-Clause), crypto
(BSD-3-Clause), path (BSD-3-Clause), ffi (BSD-3-Clause), file_selector
(BSD-3-Clause), exif (MIT), and window_manager (MIT).

The Windows portable bundle includes Microsoft Visual C++ runtime DLLs from the
installed Visual Studio Build Tools redistributable runtime. Those files retain
their original signatures and are governed by Microsoft's accompanying terms.

Microsoft YaHei UI, Microsoft YaHei, Segoe UI and Consolas are referenced as
system-installed fonts; their font files are not redistributed.

The display name is CAM. Existing internal package, executable and configuration
identifiers are preserved for compatibility. The icon uses Flutter Material icons
and the user's existing project assets. Magpie informed the visual direction;
no Magpie source code, branding or image assets are distributed in this program.

CAM 2.1.0 includes a separate `cam_fastcopy_worker.exe` built from the historical
FastCopy GPL 3.x source (Copyright H. Shirouzu and FastCopy Lab, LLC.), pinned to
`72655443c775af09a69cc2fd2aa6a602b4d987c9` in https://github.com/shirouzu/FastCopy.
This helper and CAM-specific native glue are GPL-3.0-only. Full corresponding
helper source, CMake files, build script and pinned upstream source are included
in `source/` of the portable distribution, not merely linked online. The full
GPLv3 license and upstream xxHash BSD license are in `licenses/`.
The upstream archive is also preserved unchanged for provenance.

The external FastCopy setting invokes the user's own installation. No current
commercial FastCopy executable or license key is redistributed. Its current
license is separate from the historical GPL source and remains the user's
responsibility. FastCopy is a third-party name, not CAM's own branding.
