# CAM FastCopy helper

This helper links the historical FastCopy GPL 3.x C++ copy/verification core into
a separate background executable. It does not link the core into Flutter's runner
and does not use or redistribute the current commercial FastCopy binaries.

Upstream: https://github.com/shirouzu/FastCopy
Commit: `72655443c775af09a69cc2fd2aa6a602b4d987c9`
Archive SHA-256: `E4D1CC0B42B98190FCC536ECD05CC36B179B2AACE90FC7950786BB2BDA7B3BB7`
The pinned source headers identify 3.62 while the bundled readme identifies 3.63;
CAM deliberately identifies this helper as "FastCopy GPL 3.x" plus the commit.

The helper and CAM-specific native glue are distributed under GPL-3.0-only.
Copyright for upstream code remains with its authors; see upstream file headers,
`third_party/fastcopy-source/doc/license-gpl3.txt`, and xxHash's license.
No upstream source files are modified. CAM adds worker.cpp and CMakeLists.txt.
The binary distribution includes complete corresponding source for this helper,
all required upstream source, license texts, and its build script in `source/`.

## Build

Install Visual Studio 2022 Build Tools with Desktop C++ tools and a Windows SDK,
and CMake 3.20 or newer. From the source root:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build-fastcopy.ps1
```

Alternatively `cmake -S native/fastcopy -B build/fastcopy -A x64`, then
`cmake --build build/fastcopy --config Release`. Source is supplied offline.
MSVC v143 / Windows SDK 10.0.26100.0 are used for the delivered binary.
Flutter's Windows CMake build also builds and installs this helper automatically.

## Protocol 1

`cam_fastcopy_worker.exe --version` prints protocol, engine and source commit JSON.
`cam_fastcopy_worker.exe SOURCE_FILE EMPTY_STAGING_DIRECTORY` copies exactly one
regular file and uses FastCopy's SHA-256 verification. JSONL stdout contains
`progress` (`copied`, `verified` byte counters), `done` (`sha256`, `verified`) or
`error`. A zero exit is necessary but not sufficient; CAM requires one valid done
event and independently hashes both source and final destination.

Keep stdin open while copying. Send `c` to cancel; EOF means the parent died and
the worker aborts. CAM waits for worker exit before cleaning its staging directory.
CAM falls back to terminating the tracked child after a cancellation grace period.

Adapter revision 2 (CAM 2.1.1) accepts ordinary or extended local/UNC paths.
The wrapper removes an existing `\\?\` / `\\?\UNC\` prefix before registering
paths with FastCopy, since the historical core adds its own prefix. It also emits
the affected media path and `winError` in error events. The upstream core source
is unchanged. Dart normalizes mapped drives into current-session UNC paths before
launching either copy backend; credentials and share creation are managed by Windows.

The worker never moves or deletes sources. CAM publishes the staged file using
MoveFileExW without REPLACE_EXISTING, then independently checks SHA-256. Existing
archive conflicts, duplicate checks, manifests and retry remain CAM's responsibility.
Zero-byte source hashes are explicitly normalized to SHA-256(empty), because the
historical core counts those as verified without populating its digest buffer.

The source is old. Current commercial performance/security features are not
implied. Per-file process startup plus independent CAM verification may be slower
than the default engine; no comparative speed claim has been validated.
