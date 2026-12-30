import Foundation

/// One short exchange at the perch. Local time begins at touchdown.
/// Keep beat lengths and amplitude in sync with windows/src/visitor.ts.
package struct VisitorDuet {
    package enum Style: CaseIterable { case bow, hop, echo }
    package let style: Style
    private var visibleSince: Double?
    private var answered = false

    package init(style: Style) { self.style = style }

    /// Tilt is measured clockwise in the unmirrored left-facing sprite.
    package func pose(at t: Double) -> (sequence: String, phase: Double, tilt: Double, lift: Double) {
        func beat(_ start: Double, _ end: Double) -> Double {
            guard t > start && t < end else { return 0 }
            let u = (t - start) / (end - start)
            return 4 * u * (1 - u)
        }
        let first = style == .hop ? 0.44 : 0.30
        let second = style == .echo && t >= 1.45 && t < 1.98
        let singing = second || (t >= first && t < (style == .bow ? 1.15 : 0.94))
        let tilt: Double
        let lift: Double
        switch style {
        case .bow:
            tilt = -0.14 * beat(0, 0.30) + 0.10 * beat(1.20, 1.94)
            lift = 0
        case .hop:
            tilt = -0.08 * beat(0.30, 0.48)
            lift = 9 * beat(0.04, 0.34) + 5 * beat(1.45, 1.70)
        case .echo:
            tilt = 0.14 * beat(0.98, 1.43)
            lift = 0
        }
        return (singing ? "visitor_sing" : "visitor_idle", singing ? t - (second ? 1.45 : first) : t, tilt, lift)
    }

    /// A stalled first frame must not turn into a phantom duet at takeoff.
    package mutating func shouldAnswer(at t: Double, singing: Bool, visible: Bool) -> Bool {
        guard !answered, t >= 0, t <= 1.25 else { return false }
        guard visible else { visibleSince = nil; return false }
        guard let start = visibleSince else { visibleSince = t; return false }
        guard singing, t - start >= 0.12 else { return false }
        answered = true
        return true
    }
}
