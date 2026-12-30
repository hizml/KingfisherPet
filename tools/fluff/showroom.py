"""把本地翠鸟逐帧原图和音效装进可直接打开的动作图鉴。"""
import base64,json
from pathlib import Path
base=Path(__file__).resolve().parents[2] / "Resources"
art=base/"Sprites/fluff"
data=json.loads((art/"sprites.json").read_text())
seq=data["sequences"]
names=[
 ("miss","捕鱼翻车","鱼没抓到，刘海倒是洗了。",45),
 ("fly_fish","叼鱼归来","这次，晚饭稳了。",3),
 ("eat","吞小鱼","一口，两口，没了。",9),
 ("forage","捉小虫","今天换换口味。",12),
 ("dive","俯冲","盯紧水面，一头扎下去。",3),
 ("idle","发会儿呆","我没走神，我在等鱼。",3),
 ("walk","小碎步","腿短也能走得很忙。",4),
 ("fly","振翅","借一阵风，去看看远处。",5),
 ("hover","悬停","风在跑，我不动。",5),
 ("watch","张望","刚刚是谁喊我？",7),
 ("sing","唱一曲","早安，今天也要开嗓。",5),
 ("happy","害羞","再夸一句，我就要飞起来啦。",4),
 ("sun","晒太阳","把小肚皮晒得暖烘烘。",7),
 ("sleep","打盹","嘘，梦里有一整条河。",4),
 ("egg","破壳","先探个头，看看外面。",8),
 ("hide","躲雨","翅膀借我当一下伞。",5),
 ("shake","甩水","离远点，要溅你一身啦。",6),
 ("shiver","打哆嗦","今天的风有点凉。",2),
 ("puff","炸毛","我现在有平时两倍大！",6),
 ("peck","啄一下","轻轻敲两下，有人在吗？",3),
 ("visitor_idle","邻居来了","认一认，这身绿羽毛是邻居。",1),
 ("visitor_fly","来串门","隔壁的小家伙飞来啦。",3),
 ("visitor_sing","邻居唱歌","你唱上一句，我接下一句。",6),
 ("poop","便便","咳，麻烦看向别处。",5),
 ("dead","装死","碰瓷现场，目击者只有你。",0)]
assert set(k[0] for k in names)==set(seq) and len(names)==25
def uri(f,mime):
 return 'data:'+mime+';base64,'+base64.b64encode(f.read_bytes()).decode()
images={n:uri(art/(n+".png"),'image/png') for s in seq.values() for n in s}
# Each action starts its own sound, including the short single-frame and visitor poses.
cues = {
    'miss':'miss', 'fly_fish':'fly', 'eat':'eat', 'forage':'forage', 'dive':'splash',
    'idle':'peep_0', 'walk':'peep_1', 'fly':'fly', 'hover':'fly', 'watch':'peep_2',
    'sing':'sing', 'happy':'happy', 'sun':'peep_2', 'sleep':'peep_3', 'egg':'hatch',
    'hide':'peep_3', 'shake':'shake', 'shiver':'peep_1', 'puff':'happy', 'peck':'peck',
    'visitor_idle':'peep_1', 'visitor_fly':'fly', 'visitor_sing':'sing',
    'poop':'peep_3', 'dead':'peep_0'
}
assert set(cues) == set(seq)
sounds = {key:uri(base/(key+'.wav'), 'audio/wav') for key in sorted(set(cues.values()))}
page=r'''<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline';script-src 'unsafe-inline';img-src data:;media-src data:">
<title>翡 2 · 小毛团的动作图鉴</title>
<style>
:root{--cream:#FFF9ED;--paper:#FFFDF7;--ink:#123F49;--jade:#087F79;--moss:#076865;--reed:#D9E5DB;--muted:#506D70;--orange:#E97D39}
*{box-sizing:border-box}
body{margin:0;color:var(--ink);background:var(--cream);font:15px/1.45 ui-rounded,"PingFang SC","Microsoft YaHei",sans-serif;-webkit-text-size-adjust:100%}
h1,h2,p{margin:0}
button,select,input{font:inherit;color:inherit;cursor:pointer;touch-action:manipulation}
button,select{display:inline-flex;gap:7px;align-items:center;justify-content:center;white-space:nowrap;padding:0;border:0;background:none;font-weight:550;-webkit-tap-highlight-color:transparent}
button:focus-visible,select:focus-visible,input:focus-visible{outline:3px solid var(--orange);outline-offset:3px}
button:active{opacity:.82}
svg{flex-shrink:0;fill:none;stroke:currentColor;stroke-linecap:round;stroke-linejoin:round;stroke-width:1.95;width:21px;height:21px}
[hidden]{display:none!important}
.wrap{width:min(1140px,92%);margin-inline:auto}
.player{background:var(--cream)}
#stage{position:relative;isolation:isolate;overflow:hidden;--height:clamp(304px,30vw,399px);height:var(--height);background:#c3e5d7}
#stage[data-bg="1"]{background:#fff8e6}
#stage[data-bg="2"]{background:#143746;color:#fff9ed}
#stage[data-bg="3"]{background:repeating-conic-gradient(#dae4de 0 25%,white 0 50%) 0 0/28px 28px}
#scene{position:absolute;z-index:-2;inset:0;width:100%;height:100%;object-fit:cover;object-position:50% 65%;pointer-events:none}
#stage:not([data-bg="0"]) #scene{display:none}
#stage:before{content:"";position:absolute;inset:0;z-index:-1;background:linear-gradient(90deg,rgba(255,249,237,.98),rgba(255,249,237,.75) 23%,rgba(255,249,237,0) 49%)}
#stage[data-bg="2"]:before{display:none}
#stage .wrap{position:relative;height:100%}
header,h1,#sound,.brand,.tools,.rail,.actions,.palette,.book-head,.book-head h2{display:flex;align-items:center}
header{position:relative;justify-content:space-between;padding-top:clamp(14px,2vw,24px);pointer-events:none}
h1{gap:11px;font-size:clamp(15px,1.3vw,18px);font-weight:650}
.brand{gap:7px;font-size:1.28em}
.brand img{width:39px;height:35px;object-fit:contain}
h1 span+span{border-left:1px solid #94b3a8;padding-left:13px;letter-spacing:.04em}
#sound{pointer-events:auto;height:44px;border-radius:999px;padding:0 19px;color:white;background:var(--moss);font-size:15px;font-weight:650}
#sound[aria-pressed=true]{background:var(--paper);color:var(--ink);box-shadow:0 1px 6px #0650491e}
#sound[aria-pressed=true] #mute-mark,#sound:not([aria-pressed=true]) #waves{display:none}
#sound[data-start] #mute-mark{display:none}
#sound[data-start] #waves{display:block}
.caption{position:absolute;top:51%;left:0;transform:translateY(-50%)}
#title{font-size:clamp(36px,4.1vw,54px);letter-spacing:.035em;line-height:1.2}
#line{font-size:clamp(15px,1.5vw,18px);font-weight:550;margin-top:12px}
#notice{position:absolute;bottom:12px;left:0;padding:6px 11px;border-radius:9px;background:var(--paper);color:#843406;font-size:14px}
#perform{position:absolute;top:0;left:54%;transform:translateX(-50%);width:var(--height);height:100%;display:grid;place-items:center;outline-offset:-4px}
#bird{width:107%;height:auto;position:absolute;bottom:-4%;pointer-events:none}
#perform:active{opacity:1}
#tools{padding-block:18px;border-bottom:1px solid #cddcd2;display:flex;gap:16px}
.tools,.actions{gap:8px}
.rail{flex:1;gap:18px;min-width:0}
#toggle,.actions button,.actions select,#again{height:42px;border-radius:13px;padding-inline:13px}
#toggle{background:var(--jade);color:white;min-width:94px}
#toggle svg{width:17px;height:17px;fill:currentColor}
#toggle[aria-pressed=true] #play,#toggle[aria-pressed=false] #pause{display:none}
#seek{min-width:0;margin:0;flex:1;width:100%;height:39px;background:transparent;-webkit-appearance:none;appearance:none;accent-color:var(--jade)}
#seek::-webkit-slider-runnable-track{height:7px;border-radius:6px;background:linear-gradient(to right,var(--jade) 0 var(--p,0%),var(--reed) var(--p,0%) 100%)}
#seek::-webkit-slider-thumb{-webkit-appearance:none;appearance:none;width:18px;height:18px;border:3px solid var(--jade);border-radius:50%;background:white;margin-top:-5.5px}
#seek:disabled{opacity:.55;cursor:default}
#count{font-variant-numeric:tabular-nums;color:var(--muted);white-space:nowrap;text-align:center;font-size:14px;min-width:5.5em}
.actions{border-left:1px solid #cddcd2;padding-left:13px}
#speed{background:var(--paper);border:1px solid var(--reed)}
#face[aria-pressed=true]{background:var(--reed)}
.book-head{justify-content:space-between;margin:20px 0 13px}
.book-head h2{font-size:19px;gap:8px}
.book-head h2:before{content:"";width:15px;height:9px;border-radius:100% 0 90% 0;transform:rotate(-12deg);background:var(--orange)}
small{font-weight:500;font-size:13px;color:var(--muted);margin-left:4px;white-space:nowrap}
.palette{gap:5px;color:var(--muted);font-size:14px}
.palette span{margin-right:6px}
.palette button{width:34px;height:34px}
.palette button:before{content:"";width:22px;height:22px;background:var(--swatch);border-radius:50%;border:2px solid var(--cream);box-shadow:0 0 0 1px #9cb4b0}
.palette button[aria-pressed=true]:before{box-shadow:0 0 0 2px var(--jade)}
#book{display:grid;gap:9px;grid-template-columns:repeat(9,1fr);padding-bottom:max(25px,env(safe-area-inset-bottom))}
#book button{flex-direction:column;gap:1px;min-width:0;border-radius:22px;padding:1px 3px 10px;font-size:14px}
#book img{display:block;width:100%;aspect-ratio:1;max-width:82px;object-fit:contain}
#book button[aria-pressed=true]{background:#d8ede3;box-shadow:inset 0 0 0 1.5px var(--jade);color:var(--moss);font-weight:700}
@media(hover:hover){
 #book button:not([aria-pressed=true]):hover,#face:hover,#again:hover{background:#e3eee4}
 #toggle:hover,#sound:hover{background:var(--ink);color:white}
}
@media(max-width:930px){
 #book{grid-template-columns:repeat(7,1fr)}
 #perform{left:59%}
 #stage:before{background:linear-gradient(90deg,rgba(255,249,237,.97),rgba(255,249,237,.72) 29%,transparent 56%)}
 #tools{gap:10px}
 #toggle,.actions button,.actions select,#again{padding-inline:10px}
}
@media(max-width:730px){
 .player{position:sticky;top:0;z-index:2}
 .wrap{width:92%}
 #stage{--height:clamp(265px,min(91vw,42svh),360px)}
 #scene{object-position:80% 60%}
 #stage:before{background:linear-gradient(160deg,rgba(255,249,237,.98),rgba(255,249,237,.65) 24%,transparent 57%)}
 header{padding-top:12px}
 h1{gap:7px;font-size:14px}
 h1 span+span{padding-left:9px;letter-spacing:0}
 .brand{gap:4px;font-size:17px}
 .brand img{width:29px;height:27px}
 #sound{font-size:13px;gap:5px;padding-inline:12px;height:38px}
 #sound svg{width:17px}
 #perform{width:min(calc(var(--height) - 103px),72vw);height:auto;aspect-ratio:1;top:auto;bottom:-2%;left:53%}
 #bird{width:100%;bottom:0}
 #stage[data-fishing] #bird{width:105%}
 .caption{top:65px;transform:none}
 #title{font-size:clamp(24px,6.6vw,32px)}
 #line{font-size:13px;margin-top:4px}
 #tools{display:grid;grid-template-columns:1fr auto;gap:1px 4px;padding:0 0 8px}
 .rail{grid-column:1/-1;grid-row:1;gap:8px}
 #count{font-size:12px}
 #toggle,.actions button,.actions select,#again{padding-inline:9px;height:38px;font-size:14px;gap:5px}
 #toggle{min-width:76px}
 #tools svg{width:17px}
 .actions,.tools{gap:4px}
 .actions{border:none;padding-left:0}
 #book{grid-template-columns:repeat(5,1fr);gap:7px 4px}
 #book button{border-radius:14px;font-size:clamp(11px,3.15vw,14px);padding:0 0 8px}
 .book-head{margin:13px 0 7px}
 .book-head h2{font-size:16px;gap:6px}
 small{font-size:12px;margin-left:0}
 .palette{gap:1px}
 .palette span{display:none}
 .palette button{width:29px;height:32px}
 .palette button:before{width:18px;height:18px}
}
@media(max-width:360px){
 h1{font-size:12px}
 .brand img{display:none}
 #sound{font-size:12px}
 #toggle,.actions button,.actions select,#again{padding-inline:7px;font-size:13px}
 #toggle{min-width:63px}
 .book-head h2{font-size:15px}
 .book-head small{font-size:11px}
 .book-head h2:before{display:none}
}
@media(max-height:540px){.player{position:relative}}
</style>
</head>
<body>
<main>
<section class="player" aria-label="动作放映">
<div id="stage" data-bg="0">
<img id="scene" src="@@RIVER@@" alt="">
<div class="wrap">
<header>
<h1><span class="brand"><img src="@@TRAY@@" alt="">翡 2</span><span>小毛团的动作图鉴</span></h1>
<button id="sound" data-start aria-pressed="false">
<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 9h4l5-4v14l-5-4H3Z"/><path id="waves" d="M16 9a5 5 0 0 1 0 6m3-9a9 9 0 0 1 0 12"/><path id="mute-mark" d="m16 9 6 6m-6 0 6-6"/></svg>
<span>有声播放</span>
</button>
</header>
<div class="caption" aria-live="polite"><h2 id="title"></h2><p id="line"></p></div>
<button id="perform" aria-label="播放当前动作"><canvas id="bird" width="320" height="320"></canvas></button>
<p id="notice" role="status" hidden>音效没响，请点右上角再试一次。</p>
</div></div>
<div id="tools" class="wrap">
<div class="tools">
<button id="toggle" aria-pressed="false"><svg viewBox="0 0 20 20" aria-hidden="true"><path id="play" d="M5 3v14l12-7Z"/><path id="pause" d="M4 3h3v14H4zm9 0h3v14h-3z"/></svg><span>播放</span></button>
<button id="again"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 10a8 8 0 1 1 1 7M4 4v6h6"/></svg>重播</button>
</div>
<div class="rail"><input id="seek" type="range" min="0" value="0" aria-label="逐帧查看"><output id="count" for="seek" aria-live="off"></output></div>
<div class="actions">
<button id="face" aria-pressed="false"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m6 4-4 4 4 4M2 8h18m-2 4 4 4-4 4M4 16h18"/></svg>转身</button>
<select id="speed" aria-label="播放速度"><option value=".5">0.5×</option><option value=".75">0.75×</option><option value="1" selected>1×</option><option value="1.5">1.5×</option><option value="2">2×</option></select>
</div>
</div>
</section>
<section class="wrap" aria-labelledby="catalog">
<div class="book-head"><h2 id="catalog">挑个动作<small>25 段 · 448 帧</small></h2>
<div id="colors" class="palette" role="group" aria-label="背景"><span>背景</span></div></div>
<div id="book"></div>
</section>
</main>
<audio id="track" preload="auto"></audio>
<script id="images" type="application/json">@@IMAGES@@</script>
<script>
'use strict';
const meta=@@DATA@@, choices=@@NAMES@@, cues=@@CUES@@, sounds=@@SOUNDS@@;
const $=id=>document.getElementById(id), lib=JSON.parse($('images').textContent);
$('images').remove();
const ctx=$('bird').getContext('2d'), track=$('track'), seek=$('seek'), toggle=$('toggle'), sound=$('sound');
let key='', frames=[], fps=1, n=0, last=-1, rate=1, run=false, flip=false, poster=false;
let enabled=null, stamp=0, job=0, generation=0, following=false;
const cache=new Map();
function paint(image){
 ctx.clearRect(0,0,320,320);
 ctx.drawImage(image,0,0,320,320);
}
function show(i){
 const j=Math.min(frames.length-1,Math.floor(i));
 if(j===last)return;
 for(const t of cache.keys())if(t<j||t>j+4)cache.delete(t);
 last=j;
 for(let a=j;a<Math.min(j+5,frames.length);a++){
  if(cache.has(a))continue;
  const image=new Image();cache.set(a,image);
  image.onload=()=>{if(cache.get(last)===image)paint(image)};
  image.src=lib[frames[a]];
 }
 seek.value=j;
 seek.style.setProperty('--p',(frames.length>1?100*j/(frames.length-1):0)+'%');
 $('count').textContent=(j+1)+' / '+frames.length+' 帧';
 const image=cache.get(j);
 if(image.complete&&image.naturalWidth)paint(image);
}
function setSound(value){
 enabled=value;
 sound.removeAttribute('data-start');
 sound.setAttribute('aria-pressed',value);
 sound.querySelector('span').textContent=value?'声音已开':'已静音';
 sound.title=value?'静音':'开启声音并重播';
 $('notice').hidden=true;
}
function stopSound(){
 generation++;following=false;
 track.pause();
}
function startSound(){
 const t=n/fps;
 if(!enabled||t>=durations[cues[key]])return;
 const session=generation;
 track.playbackRate=rate;
 track.currentTime=t;
 track.play().then(()=>{
  if(generation===session)following=true;
 }).catch(error=>{
  if(generation!==session||error.name==='AbortError')return;
  setSound(false);
  $('notice').hidden=false;
 });
}
function controls(){
 toggle.setAttribute('aria-pressed',run);
 toggle.querySelector('span').textContent=run?'暂停':'播放';
 $('perform').setAttribute('aria-label',(run?'暂停':'播放')+$('title').textContent);
}
function sync(){
 cancelAnimationFrame(job);
 stopSound();
 controls();
 show(n);
 if(run){
  if(enabled===null)setSound(true);
  startSound();
  stamp=performance.now();job=requestAnimationFrame(tick);
 }
}
function tick(now){
 const elapsed=Math.max(0,now-stamp)*rate/1000;
 stamp=now;
 // Use the audio clock for the long fishing scene. A short chirp may
 // finish before its gesture, in which case the animation keeps going.
 if(following&&!track.paused&&!track.ended)n=track.currentTime*fps;
 else n+=elapsed*fps;
 if(n>=frames.length&&!(following&&!track.paused&&!track.ended)){
  n=frames.length;run=false;sync();return;
 }
 show(n);job=requestAnimationFrame(tick);
}
function replay(){run=true;poster=false;n=0;sync()}
function playPause(){
 if(poster||n>=frames.length)return replay();
 run=!run;sync();
}
function choose(row,initial=false){
 stopSound();
 key=row[0];frames=meta.sequences[key];fps=meta.fps[key];cache.clear();last=-1;
 $('stage').toggleAttribute('data-fishing',key==='miss');
 track.dataset.cue=cues[key];
 track.src=sounds[cues[key]];
 seek.max=frames.length-1;seek.disabled=frames.length===1;
 $('title').textContent=row[1];$('line').textContent=row[2];
 for(const b of $('book').children)b.setAttribute('aria-pressed',b.dataset.key===key);
 if(initial){
  poster=true;n=row[3];controls();show(n);
 }else replay();
}
for(const row of choices){
 const b=document.createElement('button'),im=new Image();im.alt='';
 im.src=lib[meta.sequences[row[0]][row[3]]];b.dataset.key=row[0];
 b.append(im,row[1]);b.onclick=()=>{
  // If a short window cannot pin the stage, bring it back into view.
  if($('stage').getBoundingClientRect().top < -4)window.scrollTo(0,0);
  choose(row);
 };
 $('book').append(b);
}
[['河畔','#91cdbb'],['米白','#f3e7d2'],['夜蓝','#143746'],['透明棋盘','repeating-conic-gradient(#cedad6 0 25%,white 0 50%) 0 0/10px 10px']].forEach(([label,bg],i)=>{
 const b=document.createElement('button');b.title=label;b.setAttribute('aria-label',label);b.style.setProperty('--swatch',bg);
 b.setAttribute('aria-pressed',i===0);
 b.onclick=()=>{$('stage').dataset.bg=i;for(const v of $('colors').children)if(v.matches('button'))v.setAttribute('aria-pressed',v===b)};
 $('colors').append(b);
});
$('again').onclick=replay;
toggle.onclick=$('perform').onclick=playPause;
$('face').onclick=()=>{
 flip=!flip;$('bird').style.transform=flip?'scaleX(-1)':'';
 $('face').setAttribute('aria-pressed',flip);
};
$('speed').onchange=e=>{
 rate=Number(e.target.value);
 track.playbackRate=rate;
};
seek.oninput=()=>{poster=false;run=false;n=Number(seek.value);sync()};
sound.onclick=()=>{
 if(enabled){setSound(false);stopSound()}
 else{setSound(true);replay()}
};
document.addEventListener('visibilitychange',()=>{if(document.hidden&&run){run=false;sync()}});
document.addEventListener('keydown',event=>{
 if(event.target!==document.body||event.altKey||event.ctrlKey||event.metaKey)return;
 if(event.code==='Space'){event.preventDefault();playPause()}
 if(event.key==='ArrowLeft'||event.key==='ArrowRight'){
  event.preventDefault();
  const i=choices.findIndex(x=>x[0]===key);
  $('book').children[(i+(event.key==='ArrowLeft'?-1:1)+choices.length)%choices.length].click();
 }
});
const durations=@@LENGTHS@@;
choose(choices[0],true);
</script>
</body>
</html>'''

def js(x):
    return json.dumps(x,ensure_ascii=False,separators=(',',':'))

import wave
lengths = {}
for key in sounds:
    with wave.open(str(base/(key+'.wav'))) as wav:
        lengths[key] = wav.getnframes()/wav.getframerate()
assert len(images)==448 and all(0<=r[3]<len(seq[r[0]]) for r in names)
for key, value in {
    "DATA":js(data), "NAMES":js(names), "CUES":js(cues),
    "TRAY":uri(art/'tray.png','image/png'), "RIVER":uri(art/'river.png','image/png'),
    "SOUNDS":js(sounds), "LENGTHS":js(lengths), "IMAGES":js(images)
}.items():
    page = page.replace("@@"+key+"@@",value)
out=Path('动作图鉴.html')
out.write_text(page,encoding='utf8')
print(out,out.stat().st_size,len(images),'frames',len(seq),'actions',len(sounds),'sounds')
