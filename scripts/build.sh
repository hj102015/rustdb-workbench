#!/usr/bin/env bash
# Native build for the current Linux host (x86_64 or ARM64).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# Resolve the script directory before cd: "$0" stays relative to the caller's cwd,
# so "cd scripts && ./build.sh" would otherwise look for ./build-java.sh in $ROOT.
SCRIPTS="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"

"$SCRIPTS/build-java.sh"

if [ ! -f resources/jdbc-bridge.jar ]; then
    echo "错误：resources/jdbc-bridge.jar 未生成，发布包缺少 JDBC 桥接。" >&2
    exit 1
fi

cargo build --release --locked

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
cp resources/jdbc-bridge.jar "$DIST/"
cp java/src/main/java/dev/jdbcworkbench/bridge/JdbcBridge.java "$DIST/JdbcBridge.java"
cp README.md "$DIST/"
echo "Packaged: $DIST"

if command -v dpkg-deb >/dev/null 2>&1; then
    "$SCRIPTS/package-deb.sh" "$DIST"
else
    echo "提示：未找到 dpkg-deb，跳过 .deb 打包（$DIST 仍可直接运行）" >&2
fi

if command -v rpmbuild >/dev/null 2>&1; then
    "$SCRIPTS/package-rpm.sh" "$DIST"
else
    echo "提示：未找到 rpmbuild，跳过 .rpm 打包" >&2
fi
