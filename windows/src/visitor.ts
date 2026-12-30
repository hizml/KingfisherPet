// Perch beats in animation seconds. Mirrored in VisitorDuet.swift.
export type VisitorStyle = "bow" | "hop" | "echo";

export function visitorPose(style: VisitorStyle, t: number) {
  function beat(start: number, end: number) {
    if (t <= start || t >= end) return 0;
    const u = (t - start) / (end - start);
    return 4 * u * (1 - u);
  }
  const first = style === "hop" ? 0.44 : 0.30;
  const second = style === "echo" && t >= 1.45 && t < 1.98;
  const singing = second || (t >= first && t < (style === "bow" ? 1.15 : 0.94));
  let tilt = 0, lift = 0;
  switch (style) {
    case "bow":
      tilt = -0.14 * beat(0, 0.30) + 0.10 * beat(1.20, 1.94);
      break;
    case "hop":
      tilt = -0.08 * beat(0.30, 0.48);
      lift = 9 * beat(0.04, 0.34) + 5 * beat(1.45, 1.70);
      break;
    case "echo":
      tilt = 0.14 * beat(0.98, 1.43);
      break;
  }
  return { sequence: singing ? "visitor_sing" : "visitor_idle",
    phase: singing ? t - (second ? 1.45 : first) : t, tilt, lift };
}

export class VisitorClock {
  private elapsed = 0;
  private visibleSince?: number;
  private answered = false;

  constructor(private last: number, private speed: number) {}

  advance(now: number, speed = this.speed) {
    // rAF can have a timestamp just before the event that changed the speed.
    const next = Math.max(now, this.last);
    this.elapsed += (next - this.last) * this.speed / 1000;
    this.last = next;
    this.speed = speed;
    return this.elapsed;
  }

  shouldAnswer(t: number, singing: boolean, visible: boolean) {
    if (this.answered || t < 0 || t > 1.25) return false;
    if (!visible) { this.visibleSince = undefined; return false; }
    if (this.visibleSince === undefined) { this.visibleSince = t; return false; }
    if (!singing || t - this.visibleSince < 0.12) return false;
    this.answered = true;
    return true;
  }
}
