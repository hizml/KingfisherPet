// Local clips only. All automatic sounds respect the same three gates.
const clips = ["peep_0", "peep_1", "peep_2", "peep_3", "miss", "hatch", "fly", "shake",
               "eat", "forage", "peck", "splash", "happy", "sing"] as const;
type Clip = typeof clips[number];
let proximity = 1, lastChirp = -1;
export function setProximity(gain:number) {
  proximity = Number.isFinite(gain) ? Math.min(1,Math.max(.72,gain)) : 1;
}
const levels:Partial<Record<Clip,number>> = {
  fly:.27, peck:.50, splash:.61, miss:.75, shake:.63, forage:.66, eat:.68,
  sing:.79, happy:.86, hatch:.68
};
const players = new Map<Clip, HTMLAudioElement>();
let enabled = true, sleepMuted = false, mediaMuted = false;
let activeMiss = false, missStart = 0, lastFlight = -Infinity, lastCue = -Infinity;
let currentTime: (() => number) | undefined;
let notify = (message: string) => console.warn(message);
const allowed = () => enabled && !sleepMuted && !mediaMuted;

export function setupAudio(clock?: () => number, onError?: (message: string) => void) {
  currentTime = clock;
  if (onError) notify = onError;
  for (const key of clips) {
    if (players.has(key)) continue;
    const audio = new Audio(import.meta.env.BASE_URL + key + ".wav");
    audio.preload = key === "hatch" ? "auto" : "none";
    audio.volume = levels[key] ?? .80;
    players.set(key, audio);
  }
}

function play(key: Clip, elapsed = 0, preview=false) {
  const p = players.get(key);
  if (!p || (Number.isFinite(p.duration) && elapsed >= p.duration)) return;
  const fail = (e: unknown) => {
    // Calling pause() on a pending play is intentional during interruptions.
    if ((e as { name?: string })?.name !== "AbortError") notify("audio " + key + ": " + String(e));
  };
  try {
    const energy = key==="fly" || key==="peck" || key==="shake" ? Math.min(1,.84+.12*(p.playbackRate||1)) : 1;
    p.volume = preview ? .80 : (levels[key] ?? .80) * proximity * energy;
    p.currentTime = Math.max(0, elapsed);
    void p.play().catch(fail);
  } catch (e) { fail(e); }
}

function rate(speed: number) {
  return Number.isFinite(speed) ? Math.min(1.5, Math.max(0.5, speed)) : 1;
}

export function setMissSpeed(speed: number) {
  const p = players.get("miss");
  if (p) p.playbackRate = rate(speed);
}

export function playMiss(speed: number, elapsed: number) {
  activeMiss = true;
  missStart = elapsed;
  players.forEach(p => p.pause());
  setMissSpeed(speed);
  if (allowed()) play("miss", elapsed);
}

export function stopMiss() {
  activeMiss = false;
  players.get("miss")?.pause();
}

const effects: Readonly<Partial<Record<string, Clip>>> = {
  egg: "hatch", fly: "fly", fly_fish: "splash", shake: "shake", eat: "eat",
  forage: "forage", peck: "peck", happy: "happy", sing: "sing"
};

export function playAction(state: string, speed: number, elapsed = 0) {
  if (state !== "forage") players.get("forage")?.pause();
  if (state !== "sing") players.get("sing")?.pause();
  if (state !== "egg") players.get("hatch")?.pause();
  const key = effects[state];
  if (!key || !allowed() || activeMiss) return;
  const now = performance.now();
  if (key === "fly") {
    if (now - lastFlight < 9000) return;
    lastFlight = now;
  } else {
    lastCue = now;
  }
  const p = players.get(key);
  if (p) p.playbackRate = rate(speed);
  play(key, elapsed);
}

export function playPeep(preview = false) {
  if (sleepMuted || (!preview && (!allowed() || activeMiss || performance.now() - lastCue < 420))) return;
  if (lastChirp>=0) players.get(clips[lastChirp])?.pause();
  lastChirp=lastChirp<0 ? Math.floor(Math.random()*4) : (lastChirp+1+Math.floor(Math.random()*3))%4;
  play(clips[lastChirp],0,preview);
}

export function stopAllPeeps() { players.forEach(p => p.pause()); }
function refresh(wasAllowed: boolean) {
  if (!allowed()) { stopAllPeeps(); return; }
  // A paused 6.6 s track must resume at the *visual* position. Never replay short cues.
  if (!wasAllowed && activeMiss) {
    const t = currentTime?.() ?? missStart;
    if (t < 6.6) play("miss", t);
  }
}
export function setSoundOn(on: boolean) { const old = allowed(); enabled = on; refresh(old); }
export function setSleepMuted(on: boolean) { const old = allowed(); sleepMuted = on; refresh(old); }
export function setMediaMuted(on: boolean) { const old = allowed(); mediaMuted = on; refresh(old); }
