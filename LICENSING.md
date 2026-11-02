# Licensing

This repository contains components with different licensing terms.

## CAM application

No separate open-source license has been selected for the CAM Flutter
application and other original files unless an individual file or directory
states otherwise. Publishing the source does not itself grant an MIT, Apache,
GPL, or other blanket license for those files.

## Embedded FastCopy helper

`native/fastcopy/worker.cpp`, the native helper glue, and the embedded helper
are distributed under GPL-3.0-only. See `native/fastcopy/LICENSE`.

The complete pinned upstream FastCopy source is in `third_party/fastcopy-source`,
with the unchanged upstream archive and provenance record alongside it.
Upstream copyright and license notices remain intact.
The upstream xxHash component retains its own BSD license.

The portable binary includes the helper's complete corresponding source,
build files and licenses under `source/` and `licenses/`.

## Other dependencies

Flutter, Dart, resolved packages and Microsoft runtime files retain their own
terms. See `THIRD-PARTY-NOTICES.md`, `licenses/`, and the generated Flutter
`data/flutter_assets/NOTICES.Z` in the portable distribution.

The external FastCopy option does not include the user's chosen external
executable or transfer that executable's license.
