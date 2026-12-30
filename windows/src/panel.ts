import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
interface Data {album?:Record<string,number>;ticket?:number;ready:boolean;dev:[string,string][];zh:boolean;visible:boolean;dnd:boolean;sound:boolean;login:boolean;bond:number;stage:number;hatches:number;daily:number;weather?:string;lanTitle?:string;neighbors:boolean;peers:{name:string;cooldown:number}[];update:boolean}
const q=(id:string)=>document.querySelector<HTMLElement>(id)!;
const btn=(id:string)=>q(id) as HTMLButtonElement;
const icons:Record<string,string>={
  settings:"M4 7h7m4 0h5M4 17h3m4 0h9 M11 4h4v6h-4zM7 14h4v6H7z",
  show:"M2 12q10-16 20 0-10 16-20 0M9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0",
  quit:"M12 2v9m-5-6a9 9 0 1 0 10 0",more:"M4 12h.4m7.4 0h.4m7.4 0h.4",
  sound:"M3 9h4l5-5v16l-5-5H3ZM16 8q4 4 0 8m3-11q6 7 0 14",
  audition:"M3 10v4m4-8v12m5-16v20m5-16v12m4-8v4",back:"m15 5-7 7 7 7",
  peck:"m3 18 11-11q4-4 7-3-2 7-8 9L3 18ZM5 8 4 5m5 1 1-3m3 14 3 2",
  repair:"M5 8a8 8 0 1 1-.5 7M4 3v6h6",growth:"M12 20C-7 8 6 0 12 7 18 0 31 8 12 20Z",
  autostart:"M3 4h18v13H3zM7 21h10m-5-4v4",checkupdate:"M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4",
  about:"M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M12 11v6m0-10v.4",
  visit:"M3 11 12 3l9 8m-16-1v10h14V10m-9 10v-6h4v6"
};
const icon=(key:string)=>'<svg aria-hidden="true" viewBox="0 0 24 24"'+(key==="more"?' style="stroke-width:4"':'')+'><path d="'+icons[key]+'"/></svg>';
let acknowledged=0, opening=0, sending=0;
let requestedAt=-Infinity, sentAt=-Infinity, wakeAt=-Infinity;
// Native resends start at 240 ms. Coalesce simultaneous DOM + IPC signals,
// but never let a suspended WebView's unresolved promise block a later try.
const fresh=(at:number)=>{const age=Date.now()-at;return age>=0&&age<185};
let model:Data, page='home',version=0, note=0, retry=0,openedAt=Date.now();
const t=(zh:string,en:string)=>model.zh?zh:en;
const stages=()=>model.zh?['陌生','相识','熟悉','亲近','亲密','缘定']:['New','Met','Familiar','Close','Dear','Bonded'];
function problem(){q('#error').hidden=false;q('#error').textContent='操作未完成，请重试 · Please try again';}
function photo(name:string){const i=new Image();i.alt='';i.src='Sprites/fluff/'+name+'.png';return i;}
function line(id:string,label:string,key=id,suffix=''){
 const b=document.createElement('button'); b.className='row';b.dataset.action=id;b.innerHTML=icon(key);
 const s=document.createElement('span');s.textContent=label;b.append(s);
 const extra=document.createElement('span');extra.className='aside';extra.textContent=suffix;b.append(extra);q('#rows').append(b);return b;
}
function view(next:string){
 page=next;q('#home').hidden=page!=='home';q('#sub').hidden=page==='home';
 q('#back').innerHTML=icon('back')+t('返回','Back');
 const rows=q('#rows');rows.replaceChildren();window.scrollTo(0,0);
 if(page==='home')return;
 if(page==='more'){
  q('#title').textContent=t('更多互动','More');
  line('scenes',t('场景','Scenes'),'visit','›');
  line('peck',t('啄一下','Peck')).disabled=!model.ready;
  line('repair',t('修复屏幕','Repair screen'));
  line('growth',t('成长记录','Growth'),'growth','›');
  if(model.neighbors)line('neighbors',t('邻居串门与送鱼','Visit or send fish'),'visit','›');
  const a=line('autostart',t('开机自启','Launch at login'));a.setAttribute('role','switch');a.setAttribute('aria-checked',String(model.login));a.querySelector('.aside')!.className='switch';
  line('checkupdate',t('检查更新','Check for updates'),'checkupdate',model.update?t('有新版','New'):'');
  line('about',t('关于翡','About Fei'));
  if(model.dev.length)line('developer',t('开发测试','Developer tools'),'settings','›');
 } else if(page==='developer'){
  q('#title').textContent=t('开发测试','Developer tools');
  for(const [id,label] of model.dev)line(id,label,'settings');
 } else if(page==='scenes'){
  q('#title').textContent=t('场景','Scenes');
  const gallery=document.createElement('div');gallery.id='gallery';
  for(const [id,pic,zh,en] of [
   ['scene:sun','sun_3','晒太阳','Sunbathe'],
   ['scene:rain','hide_3','躲雨','Shelter from rain'],
   ['scene:shake','shake_3','雨后抖水','Shake off water'],
   ['scene:snow','shiver_3','雪中打颤','Snow flurry'],
   ['scene:forage','forage_3','捉毛毛虫','Find a caterpillar'],
   ['scene:puff','puff_3','炸毛','Puff up'],
   ['scene:sleep','sleep_3','打个盹','Take a nap'],
   ['scene:visitor','visitor_fly_3','小鸟来访','A visitor flies by'],
   ['scene:poop','poop_3','便便','Droppings']
  ]){
   const b=document.createElement('button');b.dataset.action=id;b.disabled=!model.ready;
   b.append(photo(pic),t(zh,en));gallery.append(b);
  }
  const p=document.createElement('p');p.textContent=t('点播一次，不改变天气设置。','Plays once without changing your weather settings.');
  if(!model.ready)p.textContent=model.dnd?t('退出全屏勿扰后可以点播。','Leave focus mode to play a scene.'):
   !model.visible?t('先在主页点「显示」。','Show Fei on the home page first.'):t('等翡站稳就可以点播。','Wait until Fei is ready.');
  rows.append(gallery,p);
 } else if(page==='growth') {
  q('#title').textContent=t('成长记录','Growth');
  const container=document.createElement('div');container.id='stages';
  stages().forEach((label,n)=>{const e=document.createElement('div');if(n===model.stage)e.className='now';e.append(photo(['egg_3','watch_2','eat_4','sing_3','happy_2','visitor_idle_1'][n]),label);container.append(e)});
  rows.append(container);
  const title=document.createElement('h2');title.textContent=t('今天的亲密度 +','Today +')+model.daily+' / 30';rows.append(title);
  const book=document.createElement('section');book.id='album';
  const label=document.createElement('strong');label.textContent=t('成长相册','First moments');book.append(label);
  for(const [id,img,cn,en] of [
    ['fish','fly_fish_3','第一次捕鱼成功','First catch'],['sing','sing_3','第一次唱歌','First song'],
    ['forage','forage_3','第一次找虫','First bug hunt'],['visit','visitor_idle_1','邻居第一次来访','First visitor'],
    ['hatch','egg_3','第一只雏鸟','First chick']
  ]){
    const day=model.album?.[id];
    const cell=document.createElement('div'),date=document.createElement('span');
    if(day && Number.isInteger(day) && day>0 && day<=2932896){
      date.textContent=new Date(day*86400000).toISOString().slice(0,10);
    } else { cell.className='waiting';date.textContent=t('待收集','To discover'); }
    cell.append(photo(img),t(cn,en),date);book.append(cell);
  }
  rows.append(book);
  const detail=document.createElement('p');detail.textContent=t('轻点它，每分钟最多加 1 点。喂条鱼，每半小时最多加 5 点。亲密度满 100 后可以孵化。','Pet Fei for 1 point per minute or feed for 5 every 30 minutes. Reach 100 to hatch.');rows.append(detail);
  const total=document.createElement('p');total.textContent=t('已孵化 ','Hatched  ')+model.hatches+t(' 次','');rows.append(total);
 } else {
  q('#title').textContent=t('邻居','Neighbors');
  if(model.lanTitle){const p=document.createElement('p');p.textContent=model.lanTitle;rows.append(p)}
  if(!model.peers.length){const p=document.createElement('p');p.textContent=t('暂时没有互相允许的在线邻居。','No mutually paired birds online.');rows.append(p);line('settings',t('去设置','Settings'));}
  for(const peer of model.peers){
   line('lanvisit:'+peer.name,t('串门 · ','Visit · ')+peer.name,'visit',peer.cooldown?peer.cooldown+' min':'').disabled=!model.ready||peer.cooldown>0;
   line('lanfish:'+peer.name,t('送鱼 · ','Send fish · ')+peer.name,'growth').disabled=!model.ready;
  }
 }
}
function render(){
 document.documentElement.lang=t('zh','en');q('#head b').textContent=t('翡','Fei');
 q('#stage').textContent=stages()[model.stage]+'  ›';q('#bond').textContent=t('亲密度  ','Bond  ')+model.bond+' / 100';
 q('#head em').style.width=model.bond+'%';
 q('#top').textContent=model.weather||t('点这里看成长记录','View growth');
 const list=[['call','walk_4','过来','Come here'],['feed','eat_7','喂条鱼','Feed'],['sing','sing_3','唱一个','Sing'],['fish','fly_fish_3','去抓条鱼','Catch a fish'],['miss','miss_45','捕鱼翻车','Mishap'],['perch','watch_3','停在窗边','Perch']];
 const act=q('#actions');act.replaceChildren();
 for(const [id,pic,zh,en] of list){const b=document.createElement('button');b.dataset.action=id;b.disabled=!model.ready;b.append(photo(pic),t(zh,en));act.append(b)}
 btn('#sound').innerHTML=icon('sound')+t('鸟鸣与音效','Sound effects')+'<span class="switch"></span>';
 btn('#sound').setAttribute('aria-checked',String(model.sound));btn('#audition').innerHTML=icon('audition')+t('试听鸟鸣','Preview');
 const footer=q('footer');footer.replaceChildren();
 for(const [id,zh,en] of [['settings','设置','Settings'],['show',model.visible?'隐藏':'显示',model.visible?'Hide':'Show'],['more','更多','More'],['quit','退出','Quit']]){
  const b=document.createElement('button');b.innerHTML=icon(id)+t(zh,en);b.dataset.action=id;b.disabled=id==='show'&&model.dnd;footer.append(b)
 }
 q('#hint').textContent=model.dnd?t('全屏勿扰中','Focus mode'):t('等它站定，在身旁晃两下鼠标试试','Try wiggling the pointer near Fei');
 view(page);
}
// A visible topmost WebView2 sometimes reports hasFocus() == false, including
// right after resume. Bound retries on hidden pages and rearm on actual open.
const canRefresh=()=>document.hasFocus()||document.visibilityState==='visible'||(opening!==0&&Date.now()-openedAt<12000);
let reportedControls=false;
function acknowledge(ticket:number){
 if(!reportedControls && q('#actions').children.length===6 && q('footer').children.length===4){
  reportedControls=true;
  void invoke("panel_rendered",{ticket:0,probe:0}).catch(()=>{reportedControls=false});
 }
 if(!ticket||ticket<=acknowledged||(ticket===sending&&fresh(sentAt))||ticket<opening||
    q('#actions').children.length!==6||q('footer').children.length!==4)return;
 sending=ticket;const at=sentAt=Date.now();
 void invoke("panel_rendered",{ticket}).then(()=>{acknowledged=Math.max(ticket,acknowledged)})
  .catch(()=>{if(ticket===opening&&at===sentAt)problem()})
  .finally(()=>{if(sending===ticket&&at===sentAt)sending=0});
}
async function refresh(wake=false){
 window.clearTimeout(retry);
 const rev=++version;
 requestedAt=Date.now();
 try{const m=await invoke<Data>("panel_state");if(rev!==version)return;
 if((m.ticket??0)<opening)return;
 if(m.ticket && m.ticket>opening){opening=m.ticket;page='home';openedAt=Date.now()}
 // A late focus signal must not rebuild the active submenu or lose its focus.
 if(wake&&m.ready&&model?.ticket===m.ticket&&JSON.stringify(model)===JSON.stringify(m)){
  acknowledge(m.ticket??0);return;
 }
 const key=(document.activeElement as HTMLElement)?.dataset.action; model=m;q('#error').hidden=true;render();
 acknowledge(m.ticket??0);
 if(model.visible&&!model.ready&&!model.dnd&&canRefresh()){
  retry=window.setTimeout(()=>{if(canRefresh())void refresh()},800);
 }
 if(key)Array.from(document.querySelectorAll<HTMLButtonElement>('button[data-action]')).find(e=>e.dataset.action===key)?.focus({preventScroll:true});
 }catch{if(rev===version)problem()}finally{if(rev===version)requestedAt=-Infinity}
}
async function act(id:string){
 if(['growth','more','neighbors','scenes','developer'].includes(id)){view(id);return}
 try{await invoke("panel_action",{id});if(id==='autostart'||id==='sound')await refresh();
 if(id==='repair'||id==='audition'){const b=id==='repair'?q('[data-action="repair"] span'):q('#audition');const old=b.innerHTML;b.textContent=id==='repair'?t('已修复','Repaired'):t('啾！','Chirp!');note=window.setTimeout(()=>b.innerHTML=old,750)}}
 catch{problem()}
}
const back=()=>view(['neighbors','scenes','developer'].includes(page)?'more':'home');
q('#back').onclick=back;
q('#head').onclick=()=>{if(model)view(page==='growth'?'home':'growth')};
q('#sound').onclick=()=>act('sound');q('#audition').onclick=()=>act('audition');
// A WebView can resume with a ready but stale model and no Tauri event.
// Neither a previous ready flag nor a stalled background query is authoritative.
function wake(){
 if(fresh(wakeAt)||fresh(requestedAt)&&opening>0)return;
 wakeAt=Date.now();
 void refresh(true);
}
function asleep(){wakeAt=-Infinity;window.clearTimeout(retry)}
document.addEventListener('visibilitychange',()=>{if(document.hidden)asleep();else wake()});
window.addEventListener('blur',asleep);
window.addEventListener('focus',wake);
document.addEventListener('click',e=>{const b=(e.target as Element).closest<HTMLButtonElement>('button[data-action]');if(b?.dataset.action)void act(b.dataset.action)});
document.addEventListener('keydown',e=>{if(e.key==='Escape'){e.preventDefault();if(page==='home')void act('dismiss');else back()}});
// Register the direct DOM path synchronously. A stalled Tauri listener
// registration must not hold up the initial query or native show retries.
function show(ticket:number){
 if(!Number.isSafeInteger(ticket)||ticket<=0||ticket<opening)return;
 if(ticket===opening){
  if(model?.ticket===ticket)acknowledge(ticket);
  else if(!fresh(requestedAt))void refresh();
  return;
 }
 opening=ticket;openedAt=Date.now();page='home';void refresh();
}
window.addEventListener('kf-panel-show',e=>show((e as CustomEvent<number>).detail));
void listen<number>("panel-open",({payload})=>show(payload)).catch(problem);
void listen("panel-refresh",()=>{if(!document.hidden)void refresh()}).catch(problem);
void refresh();
