#!/usr/bin/env bash
# Compile the Java JDBC bridge to a Java 8 compatible jar.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
JAVAC="${JAVAC:-javac}"
JAR="${JAR:-jar}"
BUILD="$ROOT/java/build/classes"
OUT="$ROOT/resources/jdbc-bridge.jar"

if ! command -v "$JAVAC" >/dev/null 2>&1; then
    echo "javac 未找到：跳过 jdbc-bridge.jar 编译，运行时将使用 Java 11+ 单文件源码模式。" >&2
    echo "如需生成 jar，请安装 JDK 8+ 或设置 JAVAC=/path/to/javac。" >&2
    exit 0
fi

rm -rf "$BUILD"
mkdir -p "$BUILD" "$(dirname "$OUT")"

find "$ROOT/java/src/main/java" -name '*.java' -print0 | xargs -0 "$JAVAC" \
    --release 8 -encoding UTF-8 -d "$BUILD"

"$JAR" --create --file "$OUT" -C "$BUILD" .
echo "Built $OUT"
