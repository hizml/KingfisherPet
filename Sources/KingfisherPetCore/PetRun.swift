import Foundation

/// KF_TEST 自动隔离，手工验收可单独开 KF_ISOLATED=1。测试进程不读写正式版偏好。
package enum PetRun {
    private static let environment = ProcessInfo.processInfo.environment
    package static let isIsolated = environment["KF_TEST"] != nil ||
        environment["KF_ISOLATED"] == "1" || ProcessInfo.processInfo.processName == "kf-tests"
    static let canPlayAudio = !isIsolated || environment["KF_AUDIO"] == "1"
    // Automated scenarios never inspect the foreground app or system playback.
    // The preview opts into those services without sharing the installed app's preferences.
    package static func servicesAllowed(_ environment: [String:String], process: String) -> Bool {
        guard process != "kf-tests", environment["KF_TEST"] == nil else { return false }
        return environment["KF_ISOLATED"] != "1" || environment["KF_PREVIEW_SERVICES"] == "1"
    }
    static let canUseServices = servicesAllowed(environment, process: ProcessInfo.processInfo.processName)
    private static let suite = "kf-tests.\(UUID().uuidString)"
    package static let defaults: UserDefaults = {
        guard isIsolated else { return .standard }
        guard let d = UserDefaults(suiteName: suite) else { fatalError("无法建立测试专用偏好域") }
        return d
    }()

    package static func clearIsolatedDefaults() {
        if isIsolated { defaults.removePersistentDomain(forName: suite) }
    }

    static let debugDirectory: URL = {
        if isIsolated, let path = environment["KF_SNAPSHOT_DIR"], path.hasPrefix("/") {
            let dir = URL(fileURLWithPath: path, isDirectory: true)
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            return dir
        }
        return URL(fileURLWithPath: "/tmp", isDirectory: true)
    }()
}
