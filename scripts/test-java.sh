#!/usr/bin/env bash
# Runs the JDBC bridge self-tests (pagination dialects, read-only guard, statement
# splitting, CSV quoting). Needs only a JRE 11+ thanks to single-file source mode.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

JAVA_BIN="java"
if [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/java" ]; then
    JAVA_BIN="$JAVA_HOME/bin/java"
fi
if ! command -v "$JAVA_BIN" >/dev/null 2>&1; then
    echo "错误：未找到 java，无法运行 JDBC 桥接自检。" >&2
    exit 1
fi

exec "$JAVA_BIN" java/src/main/java/dev/jdbcworkbench/bridge/JdbcBridge.java --self-test
