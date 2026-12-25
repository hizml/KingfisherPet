// 叫声:4 种 peep_*.wav,随机播。对应 macOS SpriteLibrary.playPeep。
// 什么时候叫、什么时候静音由 Rust 决定(sound / mute / media 事件),这里只管播。
const players: HTMLAudioElement[] = [];
let enabled = true;

export function setupAudio() {
  for (let i = 0; i < 4; i++) {
    const a = new Audio(`${import.meta.env.BASE_URL}peep_${i}.wav`);
    a.preload = "auto";
    players.push(a);
  }
}

export function playPeep() {
  if (!enabled || sleepMuted || mediaMuted || players.length === 0) return;
  const p = players[Math.floor(Math.random() * players.length)];
  p.currentTime = 0;
  p.play().catch(() => {});
}

export function setSoundOn(on: boolean) { enabled = on; }

/** 停掉正在播的叫声(锁屏 / 勿扰 / 系统睡眠前) */
export function stopAllPeeps() { players.forEach(p => p.pause()); }

// 睡眠静音:锁屏/系统睡眠期间不叫(macOS mutedForSleep 同款)
let sleepMuted = false;
export function setSleepMuted(m: boolean) { sleepMuted = m; if (m) stopAllPeeps(); }

// 媒体静音:听歌/看片时鸟不叫(勿扰之二;只影响叫声,其他行为正常)
let mediaMuted = false;
export function setMediaMuted(m: boolean) { mediaMuted = m; if (m) stopAllPeeps(); }
