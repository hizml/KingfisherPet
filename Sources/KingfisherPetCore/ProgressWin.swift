import AppKit

/// Diagnostic demonstrations use exactly the same canvas as a live update.
final class ProgressWin {
    private var dialog: KFDialog?
    init() {
        let title = Language.t("update.downloading")
        let panel = KFDialog.show(title: title, message: "", buttons: []) { [weak self] _ in
            self?.dialog = nil
        }
        dialog = panel
        panel.enterProgress(title: title)
    }
    func update(_ pct: Int) { dialog?.updateProgress(pct) }
    func close() { dialog?.close() }
}
