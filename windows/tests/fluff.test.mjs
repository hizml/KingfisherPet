// 只读仓库里的真实主题帧表。在 Node 里运行页面代码，音轨和图片解码用桩代替，离线验证时序。
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { runInNewContext } from "node:vm";
import ts from "typescript";

const root = new URL("../", import.meta.url);
const read = name => readFileSync(new URL(name, root));
const sheet = theme => JSON.parse(read(`public/Sprites/${theme}/sprites.json`));
const themes = ["fluff", "flat", "clay", "pixel", "neon", "ink", "watercolor"];

function moduleFor(name, stubs = {}) {
  const source = read("src/" + name + ".ts").toString().replaceAll("import.meta.env.BASE_URL", '"/"');
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2021, module: ts.ModuleKind.CommonJS },
  });
  const exports = {};
  runInNewContext(outputText, { exports, console, ...stubs });
  return exports;
}

function renderer() {
  const requests = [];
  class Image {
    async decode() { requests.push(this.src); }
    getAttribute(key) { return this[key]; }
  }
  const fetch = async url => ({ ok: true, json: async () => JSON.parse(read("public" + url)) });
  const { SpriteLibrary, stagePlayer } = moduleFor("sprite", { Image, fetch });
  return { Image, requests, lib: new SpriteLibrary(), stagePlayer };
}

test("唯一图集 25 个动作、完整命中遮罩和本地声音与前端一致", () => {
  const shell = read("src-tauri/src/lib.rs").toString();
  const settings = read("settings.html").toString();
  const manifest = sheet("fluff");
  const states = Object.keys(manifest.fps);
  assert.equal(states.length,25);
  assert.deepEqual(readdirSync(new URL("public/Sprites/",root), {withFileTypes:true}).filter(i => i.isDirectory()).map(i=>i.name), ["fluff"]);
  assert.ok(!shell.includes('"theme_flat"') && !settings.includes('id="themes"'));
  assert.ok(["dailyTab","weatherTab","neighborsTab","audition"].every(id=>settings.includes('id="'+id+'"')));
  const masks = read("../Resources/Sprites/fluff/frames-hit.bin");
  assert.equal(masks.toString("ascii",0,4),"KFF2");
  let bytes = 4 + 22*4;
  for (const [id,state] of states.entries()) {
    const sequence = manifest.sequences[state];
    assert.ok(sequence.length && manifest.fps[state] > 0);
    if (id < 22) {
      assert.equal(masks.readUInt16LE(4+4*id),sequence.length,state);
      assert.equal(masks.readUInt16LE(6+4*id),manifest.fps[state],state);
      bytes += 800*sequence.length;
    }
    for (const name of new Set(sequence)) {
      const png = read("public/Sprites/fluff/"+name+".png");
      assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20), png[25]], [320, 320, 6], name);
    }
  }
  assert.equal(masks.length,bytes);
  assert.ok(shell.includes('"miss" => tell(Event::Menu(MenuAction::Miss))'));
  assert.ok(shell.includes("&fish, &miss,"));
  assert.equal(manifest.sequences.miss.length,99);
  assert.equal(manifest.fps.miss,15);
  const sounds = readdirSync(new URL("public/",root)).filter(i=>i.endsWith(".wav"));
  assert.equal(sounds.length,14);
  for (const sound of sounds) {
    const wav=read("public/"+sound);
    const data=wav.indexOf("data");
    assert.equal(wav.toString("ascii",0,4),"RIFF");
    assert.ok(data>0 && wav.readUInt32LE(data+4)>100);
    if (sound === "miss.wav") assert.equal(wav.readUInt32LE(data+4)/wav.readUInt32LE(28),6.6);
  }
});

test("按需预取，每张翻车帧在一遍播放中只取一次，末帧不会回绕", async () => {
  const { lib, requests } = renderer();
  await lib.load("fluff");
  assert.equal(requests.length, 0);
  const seq = sheet("fluff").sequences.miss;
  for (let i = 0; i < seq.length; i++) {
    const url = lib.frameURL("miss", (i + 0.1) / 15);
    assert.equal(url, `/Sprites/fluff/${seq[i]}.png`);
    assert.equal(lib.frameURL("miss", (i + 0.5) / 15), url);
    assert.ok(lib.ahead.size <= 7);
    assert.equal(requests.length, Math.min(i + 7, 99));
  }
  assert.equal(lib.frameURL("miss", 6.64), "/Sprites/fluff/" + seq.at(-1) + ".png");
  assert.equal(requests.length, 99);
});

test("历史配置统一归一，乱序请求不会回滚帧表", async () => {
  const { lib } = renderer();
  for (const theme of themes.slice(1)) {
    await lib.load(theme);
    assert.equal(lib.frameURL("idle", 0), `/Sprites/fluff/settle_0.png`);
    assert.equal(lib.frameURL("miss", 2), "/Sprites/fluff/miss_30.png");
    assert.equal(lib.frameURL("egg", 0), `/Sprites/fluff/egg_0.png`);
  }
  assert.deepEqual(await Promise.all([lib.load("ink"), lib.load("fluff")]), [false, true]);
  assert.equal(lib.frameURL("idle", 0), "/Sprites/fluff/settle_0.png");
});

test("访客和破壳特效读取同一份帧表和帧率", async () => {
  const { Image, stagePlayer } = renderer();
  for (const theme of ["fluff", "ink"]) {
    const img = new Image();
    const draw = stagePlayer(img, theme);
    await new Promise(resolve => setImmediate(resolve));
    const { fps, sequences } = sheet("fluff");
    for (const state of ["visitor_fly", "visitor_sing", "visitor_idle", "egg"]) {
      const sequence = sequences[state];
      draw(state, (sequence.length - 0.25) / fps[state]);
      assert.equal(img.src, `/Sprites/fluff/${sequence.at(-1)}.png`);
      if (state === "egg") {
        draw("egg", 1.3, 2.6);
        assert.equal(img.src, `/Sprites/fluff/${sequence[Math.floor(sequence.length/2)]}.png`);
        draw("egg", 2.59, 2.6);
        assert.equal(img.src, `/Sprites/fluff/${sequence.at(-1)}.png`);
      }
    }
  }
});

test("翻车音效随动作变速、打断、静音，重载后可从演出中途继续", () => {
  const players = [];
  class Audio {
    constructor(src) { this.src = src; this.plays = 0; players.push(this); }
    async play() { this.plays++; this.paused = false; }
    pause() { this.paused = true; }
  }
  const a = moduleFor("audio", { Audio });
  let now = 0;
  a.setupAudio(() => now);
  assert.equal(players.length, 14, "原来四种叫声保留");
  const track = players.find(p => p.src === "/miss.wav");
  a.playMiss(1.25, 2.5);
  assert.equal(track.currentTime, 2.5);
  assert.equal(track.playbackRate, 1.25);
  a.setMissSpeed(0.5);
  assert.equal(track.playbackRate, 0.5);
  a.stopMiss();
  assert.ok(track.paused);
  for (const [switchMute, muted] of [[a.setSoundOn, false], [a.setMediaMuted, true], [a.setSleepMuted, true]]) {
    a.playMiss(1, 0);
    assert.equal(track.currentTime, 0);
    assert.ok(!track.paused);
    switchMute(muted);
    const before = track.plays;
    a.playMiss(1, 0);
    assert.equal(track.plays, before);
    assert.ok(track.paused);
    now=3.2;
    switchMute(!muted);
    assert.equal(track.currentTime,now);
    assert.ok(!track.paused);
    a.stopMiss();
  }
});

test("动作匹配音效，拍翅限频，主动试听不改变静音偏好，失败可诊断", async () => {
  const clips = new Map(), errors=[];
  const performance = { now: () => 10000 };
  class Audio {
    constructor(src) { this.src=src; this.count=0; clips.set(src,this); }
    async play() { this.count++; if(this.src==="/peck.wav") throw new Error("decoder"); }
    pause() {}
  }
  const a = moduleFor("audio", { Audio, performance });
  a.setupAudio(undefined, message=>errors.push(message));
  for (const state of ["egg","fly","fly","fly_fish","shake","peck","sing","happy","eat"]) a.playAction(state,1.25);
  for (const key of ["hatch","fly","splash","shake","peck","sing","happy","eat"]) assert.equal(clips.get("/"+key+".wav").count,1,key);
  assert.ok(clips.get("/fly.wav").volume < 0.35);
  a.setSoundOn(false);
  a.playPeep(); a.playPeep(true); a.playPeep();
  a.setSleepMuted(true); a.playPeep(true);
  assert.equal([...clips.values()].filter(p=>p.src.includes("peep")).reduce((acc,p)=>acc+p.count,0),1);
  await new Promise(r=>setImmediate(r));
  assert.match(errors[0],/peck.*decoder/);
});

test("九段单次动作收尾停帧且不预取开头，重触发从零重播", async () => {
  const { lib, Image, stagePlayer } = renderer();
  await lib.load("fluff");
  const img = new Image();
  const draw = stagePlayer(img, "fluff");
  await new Promise(resolve => setImmediate(resolve));
  const { fps, sequences } = sheet("fluff");
  const clipNames = ["egg", "miss", "eat", "forage", "shake", "puff", "dive", "fly_fish", "peck"];
  const { playsOnce } = moduleFor("sprite");
  for (const [name, sequence] of Object.entries(sequences)) {
    const once = clipNames.includes(name);
    assert.equal(playsOnce(name),once,name);
    const url = frame => "/Sprites/fluff/" + frame + ".png";
    const first = url(sequence[0]), last = url(sequence.at(-1));
    const lead = {idle:3,sleep:3,fly:4}[name] ?? 0;
    const wait = (lead + 3*(sequence.length-lead) + 0.5) / fps[name];
    const loopStart = url(sequence[lead]);
    assert.equal(lib.frameURL(name, wait),once ? last : loopStart, name);
    draw(name, wait);
    assert.equal(img.src,once ? last : loopStart,name);
    if (lead) {
      for (let i=0; i<sequence.length; i++) {
        assert.equal(lib.frameURL(name,(i+0.5)/fps[name]),url(sequence[i]));
      }
      assert.deepEqual(Array.from(lib.ahead.keys()),[last,...sequence.slice(lead,lead+6).map(url)]);
    }
    if (once) {
      assert.deepEqual(Array.from(lib.ahead.keys()),[last]);
      const nearEnd = Math.max(0,sequence.length-3);
      assert.equal(lib.frameURL(name, (nearEnd+0.5)/fps[name]), url(sequence[nearEnd]));
      assert.deepEqual(Array.from(lib.ahead.keys()), Array.from(new Set(sequence.slice(nearEnd).map(url))));
      assert.equal(lib.frameURL(name, 0),first);
      assert.ok(lib.ahead.size<=7);
      draw(name,0);
      assert.equal(img.src,first);
    }
  }
});

test("主窗从重载位置继续，重复动作重启画面与对应声音，循环待机不会被重置", async () => {
  let now = 1000, tick;
  const screen = { style:{} }, events = new Map(), logs = [], clips = new Map();
  const { fps, sequences } = sheet("fluff");
  const performance = { now:() => now };
  class Audio {
    constructor(src) { this.plays = 0; clips.set(src,this); }
    async play() { this.plays++; }
    pause() {}
  }
  const app = {
    invoke: async cmd => cmd === "renderer_state" ? {anim:"eat",anim_elapsed_ms:520} : null,
    getCurrentWindow: () => ({}),
    listen: (event,cb) => events.set(event,cb),
    emit: async (event,detail) => { if (event==="log") logs.push(detail); }
  };
  const audio = moduleFor("audio",{ Audio, performance });
  const sprite = moduleFor("sprite", {
    Image: class { async decode() {} },
    fetch: async () => ({ ok:true,json:async()=>sheet("fluff") })
  });
  moduleFor("main", {
    performance, window:{addEventListener() {},clearTimeout(){tick=null},setTimeout(fn){tick=fn;return 1}},
    document:{getElementById:() => screen,addEventListener() {}},
    requestAnimationFrame:fn=>{tick=fn;}, setInterval(){}, localStorage:{},
    require:id=>id==="./audio" ? audio : id==="./sprite" ? sprite : app,
  });
  await new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(logs,[]);
  const url = frame => "/Sprites/fluff/"+frame+".png";
  assert.equal(screen.src,url(sequences.eat[Math.floor(.52*fps.eat)]));
  const send = payload => events.get("anim")({payload});
  const advance = seconds => {now+=seconds*1000;tick(now);};
  for (const [key,voice] of Object.entries({egg:"hatch",miss:"miss",eat:"eat",forage:null,shake:"shake",puff:null,dive:null,fly_fish:"splash"})) {
    send(key);
    const seq = sequences[key];
    assert.equal(screen.src,url(seq[0]),key);
    advance((seq.length+1.25)/fps[key]);
    assert.equal(screen.src,url(seq.at(-1)),key);
    const player = clips.get("/"+voice+".wav");
    const before = player?.plays;
    send(key);
    assert.equal(screen.src,url(seq[0]),key);
    if (voice) assert.equal(player.plays,before+1,key);
    advance(1.25/fps[key]);
    assert.equal(screen.src,url(seq[1]),key);
  }
  send("idle");
  advance(1.25/fps.idle);
  send("idle");
  assert.equal(screen.src,url(sequences.idle[1]));
  events.get("sleeping")({payload:true});
  assert.equal(tick,null);
  now+=300000;
  events.get("sleeping")({payload:false});
  assert.equal(screen.src,url(sequences.idle[1]));
  assert.equal(typeof tick,"function");
  assert.deepEqual(logs,["anim: miss","anim: miss","anim: fly_fish","anim: fly_fish"]);
});

test("渲染定时器只等下一帧，末帧与隐藏时停止，变速不漂移", async () => {
  const { lib } = renderer();
  await lib.load("fluff");
  assert.equal(lib.delayMs("idle",0,1),125);
  assert.equal(lib.delayMs("sleep",0,1),250);
  assert.equal(lib.delayMs("idle",0.5,0.5),250);
  assert.equal(lib.delayMs("idle",1.05,1.5),50);
  assert.equal(lib.delayMs("miss",98/15,1),undefined);
  assert.equal(lib.delayMs("dead",0,1),undefined);
  assert.equal(lib.delayMs("pre-hide",0,1),undefined);
  for (const speed of [0.5,1,1.5]) {
    let time=0,frames=[];
    for(let i=0;i<110;i++){
      frames.push(lib.frameURL("miss",time));
      let d=lib.delayMs("miss",time,speed);
      if(d===undefined)break;
      time+=d/1000*speed;
    }
    assert.equal(frames.length,99);
    assert.equal(new Set(frames).size,99);
  }
});

test("主窗读取旧快照期间的最后一次锁屏或唤醒优先，勿扰仍静音", async () => {
  for (const [wasSleeping,changes,dnd] of [
    [true,[false],false], [false,[true],false],
    [true,[false,true,false],false], [true,[false],true],
  ]) {
    const events = new Map(), errors = [], screen = { style:{} };
    let tick, plays = 0, now = 1000;
    const performance = { now:() => now };
    class Audio { async play(){ plays++; } pause(){} }
    const app = {
      getCurrentWindow: () => ({}),
      listen: async (event,cb) => events.set(event,cb),
      emit: async (event,detail) => { if (event==="log") errors.push(detail); },
      invoke: async cmd => {
        if (cmd !== "renderer_state") return null;
        const old = { anim:"sleep", sleeping:wasSleeping, dnd };
        await Promise.resolve();
        for (const payload of changes) events.get("sleeping")?.({payload});
        return old;
      }
    };
    const audio = moduleFor("audio",{ Audio, performance });
    const sprite = moduleFor("sprite", {
      Image: class { async decode(){} },
      fetch: async () => ({ok:true,json:async()=>sheet("fluff")})
    });
    moduleFor("main", {
      performance, window:{addEventListener(){},clearTimeout(){tick=null},setTimeout(fn){tick=fn;return 1}},
      document:{getElementById:()=>screen,addEventListener(){}},setInterval(){},localStorage:{},
      require:id=>id==="./audio"?audio:id==="./sprite"?sprite:app,
    });
    await new Promise(resolve=>setImmediate(resolve));
    const asleep = changes.at(-1);
    events.get("anim")({payload:"eat"});
    assert.equal(typeof tick==="function",!asleep);
    assert.equal(plays,asleep||dnd?0:1);
    if (!asleep) {
      const first=screen.src;
      now+=180;
      tick();
      assert.notEqual(screen.src,first);
    }
    assert.deepEqual(errors,[]);
  }
});

test("访客在慢机器上保留未解码的首帧，解码后直接追到实时时刻", async () => {
 const {stagePlayer,Image,requests}=renderer();
 const img=new Image();
 img.src="/Sprites/fluff/visitor_fly_2.png";img.complete=false;
 const draw=stagePlayer(img,"fluff");
 await new Promise(resolve=>setImmediate(resolve));
 for(let t=0;t<2;t+=0.03)draw("visitor_fly",t);
 assert.equal(img.src,"/Sprites/fluff/visitor_fly_2.png");
 assert.equal(requests.length,0);
 img.complete=true;draw("visitor_sing",0);
 assert.match(img.src,/visitor_sing/);
 draw("visitor_sing",0);assert.equal(requests.length,1);
 img.complete=false;draw("visitor_fly",0);assert.match(img.src,/visitor_sing/);
 img.complete=true;draw("visitor_fly",0);assert.match(img.src,/visitor_fly/);
});

test("访客在帧表与图片都阻塞时仍飞入、停留、对唱，不接受上一阶段迟到的图片",async()=>{
 let resolveSheet,resolveFrame;
 const data={visitor_fly_2:"fly1",visitor_fly_8:"fly2",visitor_sing_1:"sing1",visitor_sing_6:"sing2",visitor_idle_0:"land"};
 const fetch=()=>new Promise(r=>resolveSheet=()=>r({ok:true,json:async()=>sheet("fluff")}));
 let requested=0;
 class Image {
  getAttribute(k){return this[k]}
  decode(){requested++;return new Promise(r=>resolveFrame=r)}
 }
 const {stagePlayer}=moduleFor("sprite",{Image,fetch});
 const img=new Image(), play=stagePlayer(img,"fluff",data);
 play("visitor_fly",0); assert.equal(img.src,"fly1");
 play("visitor_fly",0.2); assert.equal(img.src,"fly2");
 resolveSheet();await new Promise(setImmediate);
 for(let i=0;i<45;i++)play("visitor_fly",i/45);
 assert.equal(requested,1);
 play("visitor_idle",0);assert.equal(img.src,"land");
 resolveFrame();await new Promise(setImmediate);
 play("visitor_sing",0);assert.equal(img.src,"sing1");
 play("visitor_sing",0.2);assert.equal(img.src,"sing2");
 resolveFrame();await new Promise(setImmediate);
 play("visitor_sing",0.4);assert.match(img.src,/visitor_sing/);
 play("visitor_fly",0.2);assert.equal(img.src,"fly2");
});

test("串门三套动作在落地后应答一次，离开前收回姿态", () => {
  const { VisitorClock, visitorPose } = moduleFor("visitor");
  for (const style of ["bow", "hop", "echo"]) {
    const clock = new VisitorClock(0, 1);
    const replies = [];
    for (let i = 0; i < 220; ++i) {
      const t = i / 100;
      const pose = visitorPose(style, t);
      assert.ok(pose.phase >= 0 && Math.abs(pose.tilt) <= 0.15 && pose.lift >= 0 && pose.lift <= 9);
      if (clock.shouldAnswer(t, pose.sequence === "visitor_sing", true)) replies.push(t);
    }
    assert.deepEqual(replies, [style === "hop" ? 0.44 : 0.30]);
    assert.equal(Math.abs(visitorPose(style, 2.19).tilt), 0);
    assert.equal(visitorPose(style, 2.19).lift, 0);
  }
  assert.ok(visitorPose("bow", 0.15).tilt < 0);
  assert.ok(visitorPose("hop", 0.18).lift > 8);
  assert.equal(visitorPose("echo", 1.65).sequence, "visitor_sing");
});

test("访客计时变速连续，解码迟到和未画出时不抢答", () => {
  const { VisitorClock } = moduleFor("visitor");
  const clock = new VisitorClock(100, 0.5);
  assert.equal(clock.advance(2100, 1.5), 1);
  assert.equal(clock.advance(2090), 1);
  assert.equal(clock.advance(3100), 2.5);
  assert.equal(clock.shouldAnswer(0.35, true, false), false);
  assert.equal(clock.shouldAnswer(0.40, true, true), false);
  assert.equal(clock.shouldAnswer(0.48, true, true), false);
  assert.equal(clock.shouldAnswer(0.54, true, true), true);
  assert.equal(clock.shouldAnswer(0.60, true, true), false);
  const stalled = new VisitorClock(0, 1);
  assert.equal(stalled.shouldAnswer(0.83, true, true), false);
  assert.equal(stalled.shouldAnswer(1.65, true, true), false);
});

test("距离只会衰减，入水和拍翅限幅，连续鸣叫避开上一条",()=>{
  const heard=[];
  class Audio {
    constructor(src){this.src=src;}
    async play(){heard.push([this.src,this.volume])}
    pause(){}
  }
  const a=moduleFor("audio",{Audio,performance:{now:()=>12345}});
  a.setupAudio();
  a.setProximity(1);a.playAction('fly_fish',1);
  a.setProximity(.1);a.playAction('fly_fish',1);
  assert.ok(heard[0][1]<=.61 && heard[1][1]<heard[0][1] && heard[1][1]>=.43);
  for(let i=0;i<50;i++)a.playPeep(true);
  for(let i=3;i<heard.length;i++)assert.notEqual(heard[i-1][0],heard[i][0]);
});

test("真实舞台处理器只回报当前画出的访客，替换、撤场和隐藏使旧回调失效", async () => {
  const html = read("poop.html").toString();
  const handlers = {}, nodes = new Set(), frames = [], calls = [], errors = [];
  let now = 0;
  class Element {
    style = {};
    dataset = {};
    complete = true;
    naturalWidth = 256;
    get isConnected() { return nodes.has(this); }
    remove() { nodes.delete(this); }
  }
  const document = {
    hidden: false,
    body: { appendChild: el => nodes.add(el) },
    createElement: () => new Element(),
    querySelectorAll: () => [...nodes],
  };
  const start = html.indexOf("let flight = null;");
  const end = html.indexOf('} else if (kind === "toast")', start);
  assert.ok(start > 0 && end > start);
  await runInNewContext("(async () => {\n" + html.slice(start, end) + "\n}\n});\n})();", {
    ...moduleFor("visitor"), document, Image: Element,
    guestArt: {visitor_fly_2:"fly"}, stagePlayer: img => state => { img.src = state; },
    theme: "fluff", DPR: 1, stageX: 0, stageY: 0, innerWidth: 1600, innerHeight: 900,
    listen: async (name, cb) => { handlers[name] = cb; },
    invoke: async (name, args) => { calls.push([name, args.token, args.tagged]); },
    emit: (_, error) => { errors.push(error); }, noteOnce() {}, clearPond() {},
    requestAnimationFrame: cb => frames.push(cb), performance: {now: () => now},
  });
  const launch = token => handlers.fx({payload: {kind:"visitor", token, tag:"访客", x:950, y:500, spd:1}});
  function advance(ms) {
    for (const endTime = now + ms; now < endTime;) {
      now += 20;
      frames.splice(0).forEach(cb => cb(now));
    }
  }
  launch(41);
  advance(3000);
  assert.equal(nodes.size, 2);
  assert.deepEqual(calls, []);
  launch(42);
  handlers["visitor-dismiss"]({payload:41});
  advance(2900);
  assert.deepEqual(calls, []);
  advance(1600);
  assert.deepEqual(calls, [["visitor_landed", 42, true]]);
  handlers["visitor-dismiss"]({payload:42});
  assert.equal(nodes.size, 0);
  launch(43);
  document.hidden = true;
  advance(5100);
  document.hidden = false;
  handlers["visitors-clear"]();
  advance(100);
  assert.equal(nodes.size, 0);
  assert.equal(frames.length, 0);
  assert.deepEqual(calls, [["visitor_landed", 42, true]]);
  assert.deepEqual(errors, []);
});
