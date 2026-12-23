#!/usr/bin/env bash
# Launch the UI directly for debugging, without the release build / jar / dist packaging.
# Reuses target/debug/rustdb-workbench when it is newer than the sources; otherwise
# runs an incremental debug `cargo build` automatically.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

BIN="$ROOT/target/debug/rustdb-workbench"
FORCE_BUILD=0
NO_BUILD=0
QUIET=0

usage() {
    cat <<'EOF'
用法: scripts/dev.sh [选项]
  --build     强制增量编译 debug 二进制后再启动
  --no-build  只启动已有 debug 二进制，不编译（不存在或源码更新时报错）
  --quiet     不显示 Java 桥接 stderr（默认显示，便于调试）
  -h, --help  显示帮助
EOF
}

for arg in "$@"; do
    case "$arg" in
        --build) FORCE_BUILD=1 ;;
        --no-build) NO_BUILD=1 ;;
        --quiet) QUIET=1 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "未知参数: $arg" >&2; usage >&2; exit 2 ;;
    esac
done

needs_build() {
    if [ ! -x "$BIN" ]; then return 0; fi
    if [ "$FORCE_BUILD" -eq 1 ]; then return 0; fi
    [ -n "$(find src Cargo.toml Cargo.lock -newer "$BIN" -print -quit 2>/dev/null)" ]
}

if needs_build; then
    if [ "$NO_BUILD" -eq 1 ]; then
        echo "debug 二进制不存在或源码已更新；--no-build 模式不会编译，请先运行 scripts/dev.sh --build" >&2
        exit 1
    fi
    echo "[dev] 增量编译 debug 二进制（不打包 release / jar）..."
    cargo build
fi

if [ "$QUIET" -eq 0 ]; then
    export RUSTDBWORKBENCH_DEBUG=1
else
    unset RUSTDBWORKBENCH_DEBUG
fi

echo "[dev] 启动界面: $BIN"
exec "$BIN"
