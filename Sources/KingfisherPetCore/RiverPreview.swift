import AppKit

/// Draw only the application's own views. No screen capture or account state.
enum RiverPreview {
    private(set) static var isCapturing = false
    static func capture(in directory: URL) -> Bool {
        guard PetRun.isIsolated else { return false }
        isCapturing = true
        defer { isCapturing = false }
        var results = [String: Bool]()
        func save(_ view: NSView?, _ name: String) {
            results[name] = false
            guard let view else { return }
            view.layoutSubtreeIfNeeded()
            guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
            view.cacheDisplay(in: view.bounds, to: rep)
            guard let png = rep.representation(using: .png, properties: [:]), png.count > 9_000 else { return }
            do {
                try png.write(to: directory.appendingPathComponent("ui-" + name + ".png"), options: .atomic)
                results[name] = true
            } catch { kfLog("ui: failed to save \(name)") }
        }
        let prefs = SettingsWindowController()
        for (n, key) in ["settings", "weather", "neighbors"].enumerated() {
            guard prefs.previewPage(n) else { return false }
            save(prefs.previewView, key)
        }
        prefs.closeWindow()

        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "dev"
        let about = KFDialog.show(title: Language.t("about.title"), message: Language.t("about.body"),
                                  buttons: [Language.t("about.ok"), Language.t("about.github")], width: 400) { _ in }
        save(about.previewView, "about")
        about.close()

        let update = KFDialog.show(title: Language.t("menu.checkUpdate"), message: Language.t("update.checkingBody"),
                                   buttons: []) { _ in }
        update.refresh(title: Language.t("update.found") + "  ·  v2.1.1",
                       message: String(format: Language.t("update.downloadBody"), version),
                       buttons: [Language.t("update.install"), Language.t("update.openReleases"), Language.t("update.later")],
                       noAutoCloseButton: 0)
        save(update.previewView, "update")
        update.enterProgress(title: Language.t("update.downloading"))
        update.updateProgress(62)
        save(update.previewView, "progress")
        update.close()

        let access = AccessNotice.show(path: "/Applications/KingfisherPet.app") { _ in }
        save(access.previewView, "access")
        access.close()
        let pair = KFDialog.show(title: String(format: Language.t("lan.pairTitle"), "翠鸟-2407"),
                                 message: Language.t("lan.pairBody"), buttons: [Language.t("lan.allow"), Language.t("lan.deny")],
                                 width: 420) { _ in }
        save(pair.previewView, "pair")
        pair.close()
        kfLog("ui: \(results)")
        return results.count == 8 && results.values.allSatisfy { $0 }
    }
}
