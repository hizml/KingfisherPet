#!/usr/bin/env bash
# 编译 kf-core(Rust 核心)为 macOS 静态库,供 SwiftPM 链接。
#
# swift build 之前必须先有这份归档——Package.swift 找不到它会直接报错并指向这里。
# build.sh 与 tools/run_tests.sh 都已内置这一步;只有直接敲 swift build / swift run 时需要手动跑。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

TARGET="aarch64-apple-darwin"   # Mac 原生版只出 arm64(已拍板)
OUT="kf-core/target/$TARGET/release/libkf_core.a"

if ! command -v cargo >/dev/null 2>&1; then
  echo "未找到 cargo:kf-core 是 Mac 应用的组成部分,需要 Rust 工具链(https://rustup.rs)。" >&2
  exit 1
fi

# 源码没变就不重编:拿 Cargo.toml、头文件、src/ 的时间戳跟归档比
if [[ -f "$OUT" ]] && [[ -z "$(find kf-core/src kf-core/ffi kf-core/Cargo.toml -newer "$OUT" -print -quit 2>/dev/null)" ]]; then
  echo "kf-core: 归档已是最新"
  exit 0
fi

echo "==> kf-core: cargo build --release --target $TARGET"
# 不接管道:grep 会吞掉 cargo 的失败退出码(PITFALLS「改完必须亲见 Build complete」同款)
if ! cargo build --release --manifest-path kf-core/Cargo.toml --target "$TARGET"; then
  echo "kf-core: 编译失败" >&2
  exit 1
fi
if [[ ! -f "$OUT" ]]; then
  echo "kf-core: cargo 报告成功但找不到归档 $OUT" >&2
  exit 1
fi
echo "kf-core: 完成 $OUT"
