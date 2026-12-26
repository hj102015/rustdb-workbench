#!/usr/bin/env bash
# 从 build.sh / package-cross.sh 生成的平台目录构建 RPM 安装包。
# 用法: scripts/package-rpm.sh [平台目录] [输出目录]
set -euo pipefail
umask 022

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! command -v rpmbuild >/dev/null 2>&1; then
    echo "错误：未找到 rpmbuild。Debian / Ubuntu 可安装 rpm，Fedora / RHEL / 麒麟可安装 rpm-build。" >&2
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
        echo "错误：未找到 dist/RustDBWorkbench-${HOST_PLATFORM}*，请先构建。" >&2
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
    *arm64*|*aarch64*) RPM_ARCH="aarch64" ;;
    *x86_64*|*amd64*) RPM_ARCH="x86_64" ;;
    *) echo "错误：无法从 $SRC 推断 RPM 架构，目录名需包含 x86_64 或 arm64。" >&2; exit 1 ;;
esac

if [ ! -f "$SRC/rustdb-workbench" ] || [ ! -f "$SRC/jdbc-bridge.jar" ]; then
    echo "错误：$SRC 缺少 rustdb-workbench 或 jdbc-bridge.jar。" >&2
    exit 1
fi
# rpmbuild 的 %install 在 BUILD 目录执行，不能使用调用者的相对路径。
SRC="$(cd "$SRC" && pwd)"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/rpm/"{BUILD,RPMS,SOURCES,SPECS,SRPMS}

# RPM 与 deb 使用相同的安装布局，安装后均可通过 /usr/bin/rustdb-workbench 启动。
# /usr/bin/java 由常见 OpenJDK 包提供，确保安装后 JDBC 桥接有运行时可用。
cat > "$WORK/rpm/SPECS/rustdb-workbench.spec" <<EOF
Name: rustdb-workbench
Version: $VERSION
Release: 1
Summary: Lightweight cross-platform JDBC database workbench
License: Apache-2.0
URL: https://github.com/hj102015/rustdb-workbench
Requires: glibc >= 2.31
Requires: libgcc
Requires: /usr/bin/java

%description
RustDB Workbench is a lightweight JDBC database workbench built with Rust and
CPUI. The UI is software rendered and JDBC runs in a separate Java process.

%prep
%build
%install
rm -rf %{buildroot}
mkdir -p %{buildroot}/usr/bin
mkdir -p %{buildroot}/usr/lib/rustdb-workbench
mkdir -p %{buildroot}/usr/share/applications
mkdir -p %{buildroot}/usr/share/icons/hicolor/scalable/apps
mkdir -p %{buildroot}/usr/share/doc/rustdb-workbench
mkdir -p %{buildroot}/usr/share/licenses/rustdb-workbench
install -m 0755 "$SRC/rustdb-workbench" %{buildroot}/usr/lib/rustdb-workbench/rustdb-workbench
install -m 0644 "$SRC/jdbc-bridge.jar" %{buildroot}/usr/lib/rustdb-workbench/jdbc-bridge.jar
if [ -f "$SRC/JdbcBridge.java" ]; then
    install -m 0644 "$SRC/JdbcBridge.java" %{buildroot}/usr/lib/rustdb-workbench/JdbcBridge.java
fi
install -m 0644 "$SRC/README.md" %{buildroot}/usr/share/doc/rustdb-workbench/README.md
install -m 0644 "$ROOT/LICENSE" %{buildroot}/usr/share/licenses/rustdb-workbench/LICENSE
install -m 0644 "$ROOT/packaging/rustdb-workbench.desktop" %{buildroot}/usr/share/applications/rustdb-workbench.desktop
install -m 0644 "$ROOT/packaging/rustdb-workbench.svg" %{buildroot}/usr/share/icons/hicolor/scalable/apps/rustdb-workbench.svg
cat > %{buildroot}/usr/bin/rustdb-workbench <<'LAUNCHER'
#!/bin/sh
exec /usr/lib/rustdb-workbench/rustdb-workbench "\$@"
LAUNCHER
chmod 0755 %{buildroot}/usr/bin/rustdb-workbench

%post
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi

%postun
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi

%files
/usr/bin/rustdb-workbench
/usr/lib/rustdb-workbench
/usr/share/applications/rustdb-workbench.desktop
/usr/share/icons/hicolor/scalable/apps/rustdb-workbench.svg
/usr/share/doc/rustdb-workbench/README.md
/usr/share/licenses/rustdb-workbench/LICENSE
EOF

# 不设置 BuildArch，由 --target 指定包架构：这样在 x86_64 主机上也能封装
# 已编译好的 aarch64 二进制，而不会触发 rpmbuild 的 BuildArch 宿主兼容检查。
rpmbuild -bb --target "$RPM_ARCH-linux" \
    --define "_topdir $WORK/rpm" \
    "$WORK/rpm/SPECS/rustdb-workbench.spec"

BUILT="$(find "$WORK/rpm/RPMS" -type f -name '*.rpm' -print -quit)"
if [ -z "$BUILT" ]; then
    echo "错误：rpmbuild 未生成 RPM 文件。" >&2
    exit 1
fi
OUT="$OUT_DIR/rustdb-workbench-${VERSION}-1.${RPM_ARCH}.rpm"
cp "$BUILT" "$OUT"
echo "已生成 RPM 安装包: $OUT"
