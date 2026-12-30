import AppKit

/// Palette of the riverside scene. Resolve the packaged palette once.
final class ThemeColors {
    static let shared = ThemeColors()
    private let colors:[String:[Int]]
    private init() {
        if let url = Bundle.main.url(forResource: "colors", withExtension: "json", subdirectory: "Sprites/fluff"),
           let data = try? Data(contentsOf:url),
           let values = try? JSONDecoder().decode([String:[Int]].self,from:data) {
            colors=values.filter { $0.value.allSatisfy { (0...255).contains($0) } }
        } else {
            colors=[:]
        }
    }
    func color(_ name: String, fallback: NSColor = .white) -> NSColor {
        guard let c = colors[name], c.count >= 3 else { return fallback }
        let r = CGFloat(c[0]) / 255
        let g = CGFloat(c[1]) / 255
        let b = CGFloat(c[2]) / 255
        let a = c.count >= 4 ? CGFloat(c[3]) / 255 : 1
        return NSColor(calibratedRed: r, green: g, blue: b, alpha: a)
    }

    /// 便利:直接拿 CGColor
    func cgColor(_ name: String, fallback: NSColor = .white) -> CGColor {
        color(name, fallback: fallback).cgColor
    }
}
