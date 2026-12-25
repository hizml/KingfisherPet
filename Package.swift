// swift-tools-version: 6.0
import Foundation
import PackageDescription

// kf-core(Rust 核心)的静态库,由 tools/core.sh 用 cargo 产出。缺了它,后面只会报一屏 undefined symbol,
// 所以在这里就拦住,并指向正确的命令。
let coreLibDir = FileManager.default.currentDirectoryPath + "/kf-core/target/aarch64-apple-darwin/release"
if !FileManager.default.fileExists(atPath: coreLibDir + "/libkf_core.a") {
    fatalError("""
        缺 kf-core 静态库:\(coreLibDir)/libkf_core.a
        先编译 Rust 核心:bash tools/core.sh
        """)
}

let package = Package(
    name: "KingfisherPet",
    platforms: [.macOS(.v13)],
    targets: [
        // kf-core 的 C ABI 入口:头文件 + 链接参数,把 libkf_core.a 链进来。
        // 唯一事实之源是 kf-core/ffi/include/kf_core.h(与 Rust 导出层一一对应,tools/check_ffi.sh 核对)。
        // -L 是路径,只能走 unsafeFlags:根包可用,作为依赖被别的包引用时不允许(本项目用不到)。
        .target(
            name: "CKFCore",
            path: "kf-core/ffi",
            publicHeadersPath: "include",
            linkerSettings: [
                .linkedLibrary("kf_core"),
                .unsafeFlags(["-L", coreLibDir]),
            ]
        ),
        // 实现核心(库):拆出来是为了 kf-tests 能链接做纯逻辑单测——
        // executable 依赖 executable 会双 main 撞链接,这是 SwiftPM 的标准解法
        .target(
            name: "KingfisherPetCore",
            dependencies: ["CKFCore"],
            path: "Sources/KingfisherPetCore",
            swiftSettings: [.swiftLanguageMode(.v5)]   // 升 tools 6.0 不开启严格并发
        ),
        // 应用薄壳(组装 + run)
        .executableTarget(
            name: "KingfisherPet",
            dependencies: ["KingfisherPetCore"],
            path: "Sources/KingfisherPet",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        // 纯逻辑单测 runner(零依赖:CLT 无 XCTest/swift-testing):
        // swift run kf-tests,断言失败 exit 1,CI 与本地通用。
        // 起因:版本比较 bug 属"正常流正确、边界态静默错",review 治不了这类,单测才治得了
        .executableTarget(
            name: "kf-tests",
            dependencies: ["KingfisherPetCore"],
            path: "Tests/KingfisherPetTests",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ]
)
