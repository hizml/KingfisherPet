/* SwiftPM 的 C 目标要求至少一个源文件。真正的实现在 Rust 里(libkf_core.a),
 * 由 Package.swift 的 linkerSettings 链进来;这里只需要把 include/kf_core.h 编成 clang module。 */
#include "include/kf_core.h"

int kf_core_shim(void) { return (int)sizeof(KfThinkBands); }
