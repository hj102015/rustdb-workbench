#!/usr/bin/env bash
# Build Linux x86_64 and ARM64 binaries compatible with glibc 2.31
# (银河麒麟 V10 SP1 ARM / 统信 UOS / Ubuntu 20.04 and later).
#
# Prerequisites:
#   cargo install cargo-zigbuild
#   rustup target add x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
#   zig (https://ziglang.org/download/, 建议 0.15.x) 加入 PATH
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# Resolve the script directory before cd: "$0" stays relative to the caller's cwd,
# so "cd scripts && ./package-cross.sh" would otherwise look for ./build-java.sh in $ROOT.
SCRIPTS="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"

"$SCRIPTS/build-java.sh"

if [ ! -f resources/jdbc-bridge.jar ]; then
    echo "错误：resources/jdbc-bridge.jar 未生成，发布包缺少 JDBC 桥接。" >&2
    exit 1
fi

for TARGET in x86_64-unknown-linux-gnu.2.31 aarch64-unknown-linux-gnu.2.31; do
    cargo zigbuild --release --locked --target "$TARGET"
done

package() {
    local TARGET="$1" PLATFORM="$2"
    local DIST="$ROOT/dist/RustDBWorkbench-$PLATFORM"
    rm -rf "$DIST"
    mkdir -p "$DIST"
    cp "target/${TARGET%.2.31}/release/rustdb-workbench" "$DIST/"
    cp resources/jdbc-bridge.jar "$DIST/"
    cp java/src/main/java/dev/jdbcworkbench/bridge/JdbcBridge.java "$DIST/JdbcBridge.java"
    cp README.md "$DIST/"
    echo "Packaged: $DIST (glibc 2.31)"
    if command -v dpkg-deb >/dev/null 2>&1; then
        "$SCRIPTS/package-deb.sh" "$DIST"
    else
        echo "提示：未找到 dpkg-deb，跳过 .deb 打包" >&2
    fi
    if command -v rpmbuild >/dev/null 2>&1; then
        "$SCRIPTS/package-rpm.sh" "$DIST"
    else
        echo "提示：未找到 rpmbuild，跳过 .rpm 打包" >&2
    fi
}

package x86_64-unknown-linux-gnu.2.31 linux-x86_64-glibc2.31
package aarch64-unknown-linux-gnu.2.31 linux-arm64-glibc2.31
