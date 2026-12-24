#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MODE="${1:-release}"

cd "$ROOT"
case "$MODE" in
  dev) exec pnpm exec tauri build --debug --no-bundle ;;
  release) exec pnpm exec tauri build ;;
  *) printf 'Usage: %s [dev|release]\n' "$0" >&2; exit 2 ;;
esac
