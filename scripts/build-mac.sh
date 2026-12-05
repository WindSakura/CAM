#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MODE="${1:-release}"

if [ "$MODE" = "dev" ]; then
  GRADLE_TASK="wasmJsBrowserDevelopmentWebpack"
else
  GRADLE_TASK="wasmJsBrowserDistribution"
fi

chmod +x "$ROOT/gradlew"
"$ROOT/gradlew" -p "$ROOT" "$GRADLE_TASK" --no-daemon --console=plain

DIST="$ROOT/dist-dev"
rm -rf "$DIST"
mkdir -p "$DIST"
if [ "$MODE" = "dev" ]; then
  cp -R "$ROOT/build/processedResources/wasmJs/main/." "$DIST/"
  cp -R "$ROOT/build/kotlin-webpack/wasmJs/developmentExecutable/." "$DIST/"
else
  cp -R "$ROOT/build/dist/wasmJs/productionExecutable/." "$DIST/"
fi

cd "$ROOT"
if [ "$MODE" = "dev" ]; then
  cd "$ROOT/src-tauri"
  cargo build --features tauri/custom-protocol
else
  pnpm exec tauri build
fi
