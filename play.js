// All frames and sound cues come from the desktop release. No network requests.
const bird = document.querySelector('#bird'), ctx = bird.querySelector('canvas').getContext('2d');
const reply = document.querySelector('#response'), crack = document.querySelector('#crack img');
const repair = document.querySelector('[data-action=repair]');
const still = matchMedia('(prefers-reduced-motion: reduce)');
const images = {}, sounds = {};
for (const name of Object.keys(clips)) {
  const img = images[name] = new Image();
  img.src = 'media/' + name + '.webp';
}
for (const key of ['sing','peep_0','peck','happy','eat']) sounds[key] = new Audio('media/' + key + '.wav');
let state='idle', start=0, last='', hits=0, timers=[], current=null, lastHop=0, raf;
function draw(now) {
  const [count, fps] = clips[state];
  const img=images[state], frame = still.matches && state==='idle' ? 0 : Math.floor(Math.max(0,now-start)*fps/1000);
  const idx=state==='idle' || state==='fly' ? frame%count : Math.min(count-1,frame);
  if (img.naturalWidth && last!==state+idx) {
    ctx.clearRect(0,0,320,320);
    ctx.drawImage(img,idx%4*320,Math.floor(idx/4)*320,320,320,0,0,320,320);
    bird.classList.add('loaded'); last=state+idx;
  }
  if (!still.matches || state!=='idle' || !img.naturalWidth) raf=requestAnimationFrame(draw);
}
function set(name) {
  state=name; start=performance.now();
  cancelAnimationFrame(raf);
  raf=requestAnimationFrame(draw);
}
function say(text) {reply.textContent=text}
function play(name) {
  if(current) current.pause();
  current=sounds[name]; current.currentTime=0; current.volume=.72;
  current.play().catch(()=>{});
}
function later(ms, fn){timers.push(setTimeout(fn,ms))}
function stop() {
  timers.forEach(clearTimeout); timers=[];
  if(current) current.pause();
  bird.classList.remove('right'); bird.style.translate='';
}
function idle(){set('idle');say('点我打个招呼');bird.classList.remove('right');bird.style.translate=''}
function doAction(name) {
  stop();
  if(name==='repair'){
    hits=0;crack.style.clipPath='circle(0%)';repair.hidden=true;
    set('idle');say('完好如初！');
    document.querySelector('[data-action=peck]').focus({preventScroll:true});
    later(1100,idle);return;
  }
  if(name==='peck'){
    set('peck'); play('peck'); say('咚！');
    later(130,()=>{
      hits=Math.min(6,hits+1);repair.hidden=false;
      crack.style.clipPath='circle('+[0,12,18,25,32,39,49][hits]+'%)';
    });
    later(300,()=>{set('puff');say('我可没使劲。')});
    later(1500,idle);
    return;
  }
  set(name);play(name==='happy'?'peep_0':name);
  say({eat:'再来一条？',sing:'啾——',happy:'你好呀！'}[name]);
  later(1000*clips[name][0]/clips[name][1],()=>set('idle'));
  later(1900,idle);
}
bird.onclick=()=>doAction('happy');
for(const btn of document.querySelectorAll('[data-action]'))btn.onclick=()=>doAction(btn.dataset.action);
still.addEventListener('change',()=>set(state));
set('idle');
let edge,dir=0,turns=0,since=0,prevTime=0;
const shore=document.querySelector('.shore');
function reset(){edge=undefined;dir=0;turns=0}
shore.addEventListener('pointerleave',reset);
shore.addEventListener('pointermove',e=>{
  const now=performance.now();
  if(still.matches||e.pointerType!=='mouse'||e.buttons||!['idle','watch'].includes(state)||now<lastHop){reset();return}
  const box=bird.getBoundingClientRect(),dx=e.clientX-box.left-box.width/2,dy=e.clientY-box.top-box.height/2;
  if(Math.hypot(dx,dy)>box.width*.98){reset();return}
  if(now-prevTime>450||now-since>1200||edge===undefined) {reset();since=now;edge=e.clientX}
  prevTime=now;
  const delta=e.clientX-edge;
  if(delta*dir>0) edge=e.clientX;
  else if(Math.abs(delta)>=36){
    if(dir!==0) turns++;
    dir=Math.sign(delta);edge=e.clientX;
    if(!turns){
      stop();bird.classList.toggle('right',dx>0);set('watch');later(1000,idle)
    }
  }
  if(turns>=2&&now-since>=100){
    reset();stop();lastHop=now+4500;
    bird.classList.toggle('right',dx>0);set('fly');say('抓到你了！');
    const x=Math.max(-50,Math.min(50,dx*.25));
    bird.style.translate=x/2+'px -32px';
    later(205,()=>{bird.style.translate=x+'px 0px'});
    later(470,()=>set('happy'));later(1400,idle);
  }
});
document.querySelector('.play').addEventListener('click',()=>document.querySelector('video').play().catch(()=>{}));
document.querySelector('video').addEventListener('play',()=>{if(current)current.pause()});
