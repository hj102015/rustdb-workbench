#!/usr/bin/env bash
# Compile the Java JDBC bridge to a Java 8 compatible jar.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
JAVAC="${JAVAC:-javac}"
JAR="${JAR:-jar}"
BUILD="$ROOT/java/build/classes"
OUT="$ROOT/resources/jdbc-bridge.jar"

if ! command -v "$JAVAC" >/dev/null 2>&1; then
    echo "错误：未找到 javac，无法生成 jdbc-bridge.jar。" >&2
    echo "请安装 JDK 8+（运行时只需要 JRE 11+，构建发布包必须有 JDK），或设置 JAVAC=/path/to/javac。" >&2
    echo "仅本地调试可直接运行 scripts/dev.sh，无需构建 jar。" >&2
    exit 1
fi

if ! command -v "$JAR" >/dev/null 2>&1; then
    echo "错误：未找到 jar 工具，无法打包 jdbc-bridge.jar（需要 JDK）。" >&2
    exit 1
fi

rm -rf "$BUILD"
mkdir -p "$BUILD" "$(dirname "$OUT")"

find "$ROOT/java/src/main/java" -name '*.java' -print0 | xargs -0 "$JAVAC" \
    --release 8 -encoding UTF-8 -d "$BUILD"

"$JAR" --create --file "$OUT" -C "$BUILD" .
echo "Built $OUT"
