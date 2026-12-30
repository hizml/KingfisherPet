import AppKit
import KingfisherPetCore

/// Resolve the real design colours under each drawing appearance. No windows,
/// system preference changes or user data are needed.
enum RiverContrast {
    private typealias R = RiverStyle

    private static func luminance(_ color: NSColor) -> Double? {
        guard let c = color.usingColorSpace(.sRGB), c.alphaComponent == 1 else { return nil }
        func linear(_ value: CGFloat) -> Double {
            let x = Double(value)
            return x <= 0.04045 ? x / 12.92 : pow((x + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * linear(c.redComponent) + 0.7152 * linear(c.greenComponent) + 0.0722 * linear(c.blueComponent)
    }

    static func check() -> [String] {
        var issues: [String] = []
        var reference: [Double]?
        for name in [NSAppearance.Name.aqua, .darkAqua, .vibrantDark, .accessibilityHighContrastDarkAqua,
                     .accessibilityHighContrastAqua, .vibrantLight] {
            guard let appearance = NSAppearance(named: name) else {
                issues.append(name.rawValue)
                continue
            }
            appearance.performAsCurrentDrawingAppearance {
                if R.paperAppearance?.name != .aqua { issues.append("paper appearance") }
                var values = [Double]()
                func checkPair(_ text: NSColor, _ fill: NSColor, _ label: String, minimum: Double = 4.5) {
                    guard let a = luminance(text), let b = luminance(fill) else {
                        issues.append("\(label) translucent")
                        return
                    }
                    values.append(contentsOf: [a,b])
                    let ratio = (max(a,b) + 0.05) / (min(a,b) + 0.05)
                    if ratio < minimum { issues.append("\(label) \(ratio)") }
                }
                for background in [R.cream, R.paper, R.mint, R.reed, .white] {
                    checkPair(R.buttonText(dark:false, enabled:true), background, "menu")
                    checkPair(R.buttonText(dark:false, enabled:false), background, "disabled")
                    checkPair(R.muted, background, "detail")
                    checkPair(R.moss, background, "settings")
                }
                for fill in [R.ink, R.jade, R.moss, R.muted] {
                    for enabled in [true,false] {
                        checkPair(R.buttonText(dark:true, enabled:enabled), fill, "primary")
                    }
                }
                checkPair(.white, R.offTrack, "switch", minimum: 3)
                if let reference, reference != values { issues.append("appearance changed colours") }
                reference = values
                let menu = RiverMenuPalette(appearance: appearance)
                let dark = [NSAppearance.Name.darkAqua, .vibrantDark, .accessibilityHighContrastDarkAqua].contains(name)
                if menu.night != dark || (menu.background == R.cream) == dark {
                    issues.append("wrong menu palette for \(name.rawValue)")
                }
                for background in [menu.background, menu.card, menu.hover, menu.pressed, menu.chip, menu.warning] {
                    checkPair(menu.text, background, "menu title")
                    checkPair(menu.detail, background, "menu detail")
                    checkPair(menu.icon, background, "back and icons")
                    checkPair(menu.disabled, background, "disabled menu")
                }
                checkPair(menu.thumb, menu.accent, "selected and enabled", minimum: 3)
                checkPair(menu.thumb, menu.off, "off", minimum: 3)
                if dark {
                    checkPair(menu.amber, menu.pressed, "quit icon", minimum: 3)
                    // Brightest possible artwork under the gradient at the text edge.
                    if let wash = menu.background.blended(withFraction: 1 - RiverMenuPalette.headerOpacity, of: .white) {
                        checkPair(menu.text, wash, "night header")
                        checkPair(menu.detail, wash, "night header detail")
                    } else {
                        issues.append("night header wash")
                    }
                }
            }
        }
        return issues
    }
}
