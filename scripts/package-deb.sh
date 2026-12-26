#!/usr/bin/env bash
# Build a Debian package (.deb) from a packaged Linux platform directory.
#
# The platform directory is what build.sh / package-cross.sh produce:
#   dist/RustDBWorkbench-linux-x86_64-glibc2.31/{rustdb-workbench,jdbc-bridge.jar}
#
# Usage:
#   scripts/package-deb.sh [platform-dir] [output-dir]
#
# platform-dir  defaults to the host platform directory under dist/.
# output-dir    defaults to dist/.
#
# Requires dpkg-deb (Debian / Ubuntu / 银河麒麟 / UOS).
set -euo pipefail
umask 022

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

usage() {
    cat <<'EOF'
用法: scripts/package-deb.sh [平台目录] [输出目录]
  平台目录  默认按当前主机架构在 dist/ 下查找，例如
            dist/RustDBWorkbench-linux-x86_64-glibc2.31
  输出目录  默认为 dist/
示例:
  scripts/package-deb.sh
  scripts/package-deb.sh dist/RustDBWorkbench-linux-arm64-glibc2.31
EOF
}

for arg in "$@"; do
    case "$arg" in
        -h|--help) usage; exit 0 ;;
    esac
done

if ! command -v dpkg-deb >/dev/null 2>&1; then
    echo "错误：未找到 dpkg-deb，请在 Debian / Ubuntu / 银河麒麟 / UOS 上打包。" >&2
    exit 1
fi

if [ $# -ge 1 ]; then
    SRC="$1"
else
    case "$(uname -m)" in
        x86_64|amd64) HOST_PLATFORM="linux-x86_64" ;;
        aarch64|arm64) HOST_PLATFORM="linux-arm64" ;;
        *) echo "错误：无法识别主机架构 $(uname -m)，请显式传入平台目录。" >&2; exit 1 ;;
    esac
    SRC=""
    for candidate in \
        "$ROOT/dist/RustDBWorkbench-${HOST_PLATFORM}-glibc2.31" \
        "$ROOT/dist/RustDBWorkbench-${HOST_PLATFORM}"
    do
        if [ -d "$candidate" ]; then SRC="$candidate"; break; fi
    done
    if [ -z "$SRC" ]; then
        echo "错误：未找到 dist/RustDBWorkbench-${HOST_PLATFORM}*，请先运行 scripts/build.sh。" >&2
        exit 1
    fi
fi

OUT_DIR="${2:-$ROOT/dist}"
mkdir -p "$OUT_DIR"

VERSION="$(awk '/^\[package\]/{inside=1; next} /^\[/{inside=0} inside && /^version[[:space:]]*=/ {gsub(/^[^"]*"|".*$/, ""); print; exit}' Cargo.toml)"
if [ -z "$VERSION" ]; then
    echo "错误：无法从 Cargo.toml 读取版本号。" >&2
    exit 1
fi

case "$(basename "$SRC")" in
    *arm64*) DEB_ARCH="arm64" ;;
    *x86_64*|*amd64*) DEB_ARCH="amd64" ;;
    *)
        case "$(uname -m)" in
            x86_64|amd64) DEB_ARCH="amd64" ;;
            aarch64|arm64) DEB_ARCH="arm64" ;;
            *) echo "错误：无法从 $SRC 推断 deb 架构，请重命名目录包含 x86_64 或 arm64。" >&2; exit 1 ;;
        esac
        ;;
esac

BIN="$SRC/rustdb-workbench"
JAR="$SRC/jdbc-bridge.jar"
if [ ! -f "$BIN" ]; then
    echo "错误：$BIN 不存在，请先构建并打包。" >&2
    exit 1
fi
if [ ! -f "$JAR" ]; then
    echo "错误：$JAR 不存在，发布包缺少 JDBC 桥接，请先运行 scripts/build-java.sh。" >&2
    exit 1
fi

PKGROOT="$(mktemp -d)"
trap 'rm -rf "$PKGROOT"' EXIT
chmod 0755 "$PKGROOT"

APP_DIR="$PKGROOT/usr/lib/rustdb-workbench"
DOC_DIR="$PKGROOT/usr/share/doc/rustdb-workbench"
mkdir -p "$APP_DIR" "$DOC_DIR" \
    "$PKGROOT/usr/bin" \
    "$PKGROOT/usr/share/applications" \
    "$PKGROOT/usr/share/icons/hicolor/scalable/apps" \
    "$PKGROOT/DEBIAN"

install -m 0755 "$BIN" "$APP_DIR/rustdb-workbench"
install -m 0644 "$JAR" "$APP_DIR/jdbc-bridge.jar"
if [ -f "$SRC/JdbcBridge.java" ]; then
    install -m 0644 "$SRC/JdbcBridge.java" "$APP_DIR/JdbcBridge.java"
fi
if [ -f "$SRC/README.md" ]; then
    install -m 0644 "$SRC/README.md" "$DOC_DIR/README.md"
fi

# The binary looks for jdbc-bridge.jar next to itself, so /usr/bin is a thin launcher.
cat > "$PKGROOT/usr/bin/rustdb-workbench" <<'LAUNCHER'
#!/bin/sh
# Debian launcher: the real binary and jdbc-bridge.jar live together in /usr/lib.
exec /usr/lib/rustdb-workbench/rustdb-workbench "$@"
LAUNCHER
chmod 0755 "$PKGROOT/usr/bin/rustdb-workbench"

install -m 0644 packaging/rustdb-workbench.desktop \
    "$PKGROOT/usr/share/applications/rustdb-workbench.desktop"
install -m 0644 packaging/rustdb-workbench.svg \
    "$PKGROOT/usr/share/icons/hicolor/scalable/apps/rustdb-workbench.svg"

{
    echo "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/"
    echo "Upstream-Name: rustdb-workbench"
    echo "Source: https://github.com/hj102015/rustdb-workbench"
    echo
    echo "Files: *"
    echo "Copyright: RustDB Workbench contributors"
    echo "License: Apache-2.0"
    if [ -f LICENSE ]; then
        sed -e 's/^$/./' -e 's/^/ /' LICENSE
    else
        echo " On Debian systems the full text of the Apache-2.0 license is available in"
        echo " /usr/share/common-licenses/Apache-2.0."
    fi
} > "$DOC_DIR/copyright"

cat > "$PKGROOT/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q /usr/share/applications || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
    fi
fi
exit 0
POSTINST
chmod 0755 "$PKGROOT/DEBIAN/postinst"

cat > "$PKGROOT/DEBIAN/postrm" <<'POSTRM'
#!/bin/sh
set -e
if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q /usr/share/applications || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
    fi
fi
exit 0
POSTRM
chmod 0755 "$PKGROOT/DEBIAN/postrm"

INSTALLED_KB="$(du -sk "$PKGROOT/usr" | cut -f1)"
# control 文件不支持注释行（dpkg-deb 会报「字段名 # 后必须跟冒号」），说明只能写在脚本里：
# 桥接必须要有 Java 运行时，光靠 Recommends 装完只会得到一个打不开的窗口，所以放进 Depends。
cat > "$PKGROOT/DEBIAN/control" <<EOF
Package: rustdb-workbench
Version: $VERSION
Section: utils
Priority: optional
Architecture: $DEB_ARCH
Maintainer: RustDB Workbench Maintainers <hj102015@users.noreply.github.com>
Installed-Size: $INSTALLED_KB
Depends: libc6 (>= 2.31), libgcc1 | libgcc-s1, default-jre-headless | java8-runtime-headless | java11-runtime-headless | java17-runtime-headless | java21-runtime-headless
Homepage: https://github.com/hj102015/rustdb-workbench
Description: Lightweight cross-platform JDBC database workbench
 RustDB Workbench is a lightweight JDBC database workbench built with
 Rust and CPUI. The UI is software rendered (no GPU or WebView), and JDBC
 runs in a separate Java process, so it works on Windows, Linux and
 domestic (信创) platforms such as 银河麒麟 V10 SP1 ARM and 统信 UOS.
EOF

# md5sums (Debian policy recommends it; apt does not require it).
(
    cd "$PKGROOT"
    find . -path ./DEBIAN -prune -o -type f -print | sed 's|^\./||' | sort | xargs -r md5sum
) > "$PKGROOT/DEBIAN/md5sums"

OUT="$OUT_DIR/rustdb-workbench_${VERSION}_${DEB_ARCH}.deb"
dpkg-deb --root-owner-group -Zxz --build "$PKGROOT" "$OUT" >/dev/null
echo "已生成 Debian 安装包: $OUT"
