#!/usr/bin/env bash
# Native build for the current Linux host (x86_64 or ARM64).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

"$(dirname "$0")/build-java.sh"

cargo build --release

TARGET="$(rustc -vV | sed -n 's/^host: //p')"
case "$TARGET" in
    x86_64-unknown-linux-gnu) PLATFORM="linux-x86_64" ;;
    aarch64-unknown-linux-gnu) PLATFORM="linux-arm64" ;;
    *) PLATFORM="$TARGET" ;;
esac

DIST="$ROOT/dist/RustDBWorkbench-$PLATFORM"
rm -rf "$DIST"
mkdir -p "$DIST"
cp target/release/rustdb-workbench "$DIST/"
if [ -f resources/jdbc-bridge.jar ]; then cp resources/jdbc-bridge.jar "$DIST/"; fi
cp java/src/main/java/dev/jdbcworkbench/bridge/JdbcBridge.java "$DIST/JdbcBridge.java"
cp README.md "$DIST/"
echo "Packaged: $DIST"
