#!/usr/bin/env bash
# 头文件(kf-core/ffi/include/kf_core.h)与导出层(kf-core/src/ffi.rs)双向核对函数名。
# 两边各写一份就会漂移:少声明一个,Swift 侧编译不过尚能发现;多声明一个而 Rust 没实现,
# 要到链接时才报 undefined symbol。CI(lint.yml 的 core-check)与本地通用。
set -uo pipefail
cd "$(dirname "$0")/.."

H=$(grep -oE '\bkf_[a-z0-9_]+[[:space:]]*\(' kf-core/ffi/include/kf_core.h | sed -E 's/[[:space:]]*\($//' | sort -u)
R=$(grep -oE 'extern "C" fn kf_[a-z0-9_]+' kf-core/src/ffi.rs | awk '{print $NF}' | sort -u)

if [[ -z "$H" || -z "$R" ]]; then
  echo "::error::check_ffi: 没抓到函数名(头文件 $(echo "$H" | grep -c .) 个,ffi.rs $(echo "$R" | grep -c .) 个)"
  exit 1
fi

if diff <(echo "$H") <(echo "$R") >/tmp/kf_ffi_diff.txt; then
  echo "check_ffi: 头文件与导出函数一致($(echo "$H" | grep -c .) 个)"
else
  echo "::error::kf_core.h 与 ffi.rs 的函数名不一致(< 头文件独有,> Rust 独有):"
  cat /tmp/kf_ffi_diff.txt
  exit 1
fi
