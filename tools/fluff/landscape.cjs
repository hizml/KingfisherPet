// River and prop artwork, rasterized directly from original paths. Run with Node + sharp.
const fs = require("node:fs"), path=require("node:path"), sharp=require('sharp');
const root=path.resolve(__dirname,'../..'), output=path.join(root,'Resources/Sprites/fluff');
let seed=470328;
const rand=()=>((seed=Math.imul(1664525,seed)+1013904223>>>0)/4294967296);
const range=(a,b)=>a+(b-a)*rand();
const repeat=(n,f)=>Array.from({length:n},(_,i)=>f(i)).join("");
const g=(transform,content)=>'<g transform="'+transform+'">'+content+'</g>';
const P=(d,fill,stroke='none',w=1,opacity=1)=>'<path d="'+d+'" fill="'+fill+'" stroke="'+stroke+'" stroke-width="'+w+'" opacity="'+opacity+'" stroke-linejoin="round" stroke-linecap="round"/>';
const L=(d,s,w=2,o=1)=>P(d,"none",s,w,o);
const E=(x,y,r,h,color,o=1)=>'<ellipse cx="'+x+'" cy="'+y+'" rx="'+r+'" ry="'+h+'" fill="'+color+'" opacity="'+o+'"/>';
const C=(x,y,r,c,o)=>E(x,y,r,r,c,o);
const lin=(id,a,b,c)=>'<linearGradient id="'+id+'" x2="0" y2="1"><stop stop-color="'+a+'"/><stop offset=".55" stop-color="'+b+'"/><stop offset="1" stop-color="'+c+'"/></linearGradient>';
const defs=lin("sky","#b1e0df","#f9f5d9","#fff4d5")+lin("water","#b8ded2","#85c8bf","#479e9f")+lin("leaf","#84b275","#468c68","#1b574c")+lin("dark","#3d9395","#186b78","#114456")+lin("bark","#d08e53","#965132","#4c2b2c")+lin("peach","#fff8e5","#ffda80","#ed9140")+lin("drop","#cff6ed","#6dcbdc","#1e779d")+lin("ruby","#ffb066","#ed693d","#ba3f27")+
'<radialGradient id="blur"><stop stop-color="#213a3c" stop-opacity=".39"/><stop offset=".6" stop-color="#082631" stop-opacity=".17"/><stop offset="1" stop-color="#193437" stop-opacity="0"/></radialGradient>';
const D='url(#dark)',G='url(#leaf)',cream='#fff9ed',W='#fffdf0',sepia='#643832',blue='#15465a',T='#087f79';
const leaf=(x,y,deg,z,col=G)=>g('translate('+x+' '+y+') rotate('+deg+') scale('+z+')',P('M0 0Q-6 -29 51 -46 Q38 -5 0 0',col)+L('M0 0Q15 -19 39 -37','#afca86',1.6,.7));
const sparkle=(x,y,r,col=W)=>g('translate('+x+' '+y+') scale('+r+')',P('M0 -1 Q.12 -.09 .78 0 Q.11 .1 0 1 Q-.1 .1 -.78 0 Q-.1 -.1 0 -1',col));
function river(){
 let a=P('M0 0H1200V360H0Z','url(#sky)')+C(836,121,88,'#fff4bb',.32)+C(836,121,66,'#ffde88')+C(836,121,61,'#ffeaae');
 a+=repeat(19,i=>{let x=range(0,1200),y=range(20,161);return E(x,y,range(32,137),range(1,4),W,range(.12,.6))});
 for(let [row,fill] of ['#d1dfbf','#a7cdb7','#86baad','#559c95'].entries()){
  let d='M-4 260';for(let x=-4;x<1208;x+=3){
   let y=108+row*30+26*Math.sin(x/130+row*1.2)+8*Math.sin(x/53+.7*row)+1.3*Math.sin(x/10)+range(-1.4,1.4);
   d+=' L'+x+' '+y;
   if(row>1&&rand()<.64&&y<225){a+=E(x,y-3,range(1,6),range(4,11),fill,.8);}
  }
  a+=P(d+'V260Z',fill);
 }
 a+=P("M0 137 Q111 129 178 180 T354 234 H0 Z","#377f7b")+P("M1200 120 Q1143 147 1101 182 T941 234 H1200 Z","#397e76");
 a+=P('M0 221 H1200 V360 H0Z','url(#water)');
 for(let i=0;i<320;i++){
  let y=range(222,360),x=range(0,1200),v=range(1,52);
  a+=E(x,y,v,range(.4,1.75),rand()>.57?'#33898d':W,range(.04,.41));
 }
 a+=repeat(40,i=>E(840+range(-19,19),224+i*2.8,range(5,74)*(1-i*.019),range(.5,2.4),'#fff1b0',range(.42,.89)));
 a+=repeat(9,i=>sparkle(range(500,997),range(233,351),range(2.3,7)));
 for(let i=0;i<4;i++)a+=g('translate('+(610+i*33)+' '+(68+12*Math.sin(i*2))+') scale('+(1-i*.12)+')',L('M-11 -3Q-6 -4 0 2Q4 -6 11 -7','#2f7473',2.2));
 function bank(){
  let t='';
  for(let i=0;i<68;i++){
   let x=range(-42,250),y=range(313,394)+x*.12,h=range(52,236)*(1-x*.0026),dx=range(-88,92);
   let tip=(x+dx)+' '+(y-h);
   t+=P('M'+x+' '+y+' q'+dx*.27+' '+(-h*.72)+' '+dx+' '+(-h)+' Q'+(x+dx*.40)+' '+(y-h*.64)+' '+(x+range(4,12))+' '+y+'Z',['#15575c','#307671','#438d78','#80a46c'][i%4]);
   if(i%9==0)t+=g('translate('+tip+') rotate('+(Math.atan2(dx,h)*60)+')',L('M0 4V-40','#935531',9)+L('M-2 0V-39','#df9950',3)+L('M0 -44V-55','#925431'));
  }
  return t;
 }
 a+=bank()+g('translate(1200 26) scale(-.86 .93)',bank());
 for(let i=0;i<23;i++){
  let x=range(100,385),y=range(306,370);
  a+=E(x,y,range(9,35),range(2,6),i%2?'#2e897d':'#579965')+E(x-3,y-2,9,1,'#aec875');
 }
 return a;
}
function twig(){
 let a=L("M28 123Q84 117 110 74L120 35 M405 101Q479 71 478 38 M418 100L520 110","#683c29",7)
 +L('M108 81L64 59M80 100L45 85M487 108L501 79M391 107L396 164M397 147L428 162',sepia,4);
 a+=P('M15 119 Q63 113 112 99 Q147 90 186 93 Q309 98 361 93 Q455 81 524 44 L543 46 Q502 81 426 102 L400 113 Q301 126 205 116 Q146 111 104 125 Q57 134 15 138 Z','url(#bark)','#5f342b',2.6);
 a+=L('M25 121 Q110 112 151 100 Q257 98 351 99 T515 60','#f7bb7d',3.4,.84);
 a+=L('M73 124 Q113 111 182 108 M225 106Q262 116 320 109 M357 110L389 102M441 91L490 70','#5e3022',2.8,.72);
 a+=E(153,105,11,5,'#653829')+E(152,104,6,2.6,'#ba7946');
 for(let i=0;i<164;i++){let x=range(104,397);a+=E(x,103+range(-6,6),range(.6,4),range(.45,1.3),i%2?'#452626':'#ffdb99',range(.18,.53));}
 for(const item of [[113,65,-58,.78],[120,39,18,.7],[107,78,-104,.88],[64,59,-102,.87],[47,83,-45,.83],[480,40,-35,.69],[474,65,15,1.03],[514,107,32,.88],[426,162,80,.8],[396,153,138,.71],[496,94,-19,.64],[81,122,183,.96]])a+=leaf(...item);
 for(const [x,y] of [[462,55],[449,65],[467,72],[77,83],[92,78]])a+=C(x,y,8,'url(#ruby)')+C(x-2,y-3,2,'#ffe39c');
 return a;
}
function seal(){
 return P('M24 8Q12 9 11 24L3 27 12 32Q14 53 28 55L30 61 35 57Q54 56 56 41L62 42 56 33Q53 14 39 9Q30 4 24 8',W,W,3)
 +P('M13 29C10 11 23 4 39 8Q55 12 55 34L62 43 48 40 Q36 55 16 42Z',D)
 +P('M13 25Q11 56 34 55Q50 55 50 35L31 26Z','#f58937')
 +P('M17 23Q36 18 42 26Q33 36 18 33Z',W)
 +P('M35 29Q56 21 56 43Q53 56 39 47Q26 41 35 29',blue)
 +C(23,21,4.6,'#102730')+C(22,19.8,1.3,W)+P('M18 24L1 28 18 30Z','#142c38')+L('M39 33L49 37M38 38L47 42','#79d4d7',2.3);
}
const colors={poop_white:[252,244,214,255],poop_off:[222,181,134,255],poop_dark:[139,76,52,255],zzz_fill:[144,213,218,255],zzz_stroke:[22,66,91,255],note:[16,112,112,255],sun_ray:[247,173,59,255],sun_disk:[249,130,51,255],splash:[145,222,232,255],crack_dark:[19,63,73,201],crack_light:[246,253,240,241]};
const assets={river:[river(),1200,360],tray:[seal(),64,64],branch:[g('translate(12 8) scale(.95 .92)',twig()),560,210],
shadow:[E(128,48,125,45,'url(#blur)')+E(128,47,73,34,'url(#blur)',.57),256,96],
sun_rays:[repeat(16,i=>g('translate(128 128) rotate('+(360*i/16)+')',L('M0 -70V-'+(i%2?93:111),W,15)+L('M0 -70V-'+(i%2?93:111),'#ffad3e',10)))],
sun_disk:[C(128,128,116,'url(#peach)',1)+L('M40 112Q56 48 118 43',W,11)+P('M91 114Q105 95 117 114M149 114Q160 96 173 114M112 148Q130 168 149 148','none','#8e4826',9)+E(83,143,18,9,'#ee763a',.7)+E(180,143,18,9,'#ee763a',.7)],
splash_ring:[repeat(3,i=>L('M'+(8+24*i)+' 128a'+(120-24*i)+' '+(40-9*i)+' 0 1 0 '+(240-48*i)+' 0a'+(120-24*i)+' '+(40-9*i)+' 0 1 0 '+(-240+48*i)+' 0',i==1?'#3195b9':W,i==0?7:5,.89))+sparkle(183,96,17)],
splash_drop:[P('M128 9C123 48 37 117 37 163A91 84 0 1 0 219 163C217 116 149 71 128 9','url(#drop)','#36899e',6)+L('M71 169Q66 144 110 94',W,17)+E(170,215,18,7,'#b4fbfb')],
rain:[P('M146 5C145 56 69 167 69 196 Q69 247 129 247 Q182 245 181 191 Z','url(#drop)')+L('M98 184L127 112',W,14)],
zzz:[g('rotate(-11 128 128)',L('M66 67Q117 47 184 58L69 195Q148 179 201 197',W,47)+L('M66 67Q117 47 184 58L69 195Q148 179 201 197',blue,33)+L('M67 59Q116 40 181 51','#7dd3d3',9))+sparkle(215,136,27,'#ed9b42')],
note:[P('M102 44 Q169 47 191 95 Q203 126 184 140 Q162 96 131 100 L131 174 C134 227 43 251 35 202 C30 169 71 150 106 159Z',D,cream,11)+E(69,183,12,6,'#89dcda')+sparkle(200,50,31,'#ea8842')],
snowflake:[repeat(6,i=>g('translate(128 128) rotate('+(60*i)+')',L('M0 0V-104M-26 -90L0 -65L26 -90M-32 -53L0 -38L32 -53','#13627d',21)+L('M0 0V-104M-26 -90L0 -65L26 -90M-32 -53L0 -38L32 -53','#d5fcff',11)))+C(128,128,18,W)],
anger:[repeat(4,i=>g('translate(128 128) rotate('+(i*90+12)+')',L('M-92 -18Q-12 -8 -18 -92',W,38)+L('M-92 -18Q-12 -8 -18 -92','#ee5a31',24)))],
};
(async()=>{
 for(const [name,[svg,w=256,h=256]] of Object.entries(assets)){
  const doc='<svg xmlns="http://www.w3.org/2000/svg" width="'+w+'" height="'+h+'" viewBox="0 0 '+w+' '+h+'"><defs>'+defs+'</defs>'+svg+'</svg>';
  const data=await sharp(Buffer.from(doc),{density:216}).resize(w,h).ensureAlpha().raw().toBuffer();
  if(!['tray','shadow'].includes(name))for(let j=0;j<data.length;j+=4){
    if(!data[j+3])continue;
    const k=(rand()+rand()-1)*(name==='river'?11:17);
    for(let a=0;a<3;a++)data[j+a]=Math.max(0,Math.min(255,data[j+a]+k));
  }
  await sharp(data,{raw:{width:w,height:h,channels:4}}).png().toFile(path.join(output,name+'.png'));
 }
 fs.writeFileSync(path.join(output,'colors.json'),JSON.stringify(colors,null,2)+'\n');
 for(const file of [...Object.keys(assets).map(a=>a+'.png'),'colors.json'])fs.copyFileSync(path.join(output,file),path.join(root,'windows/public/Sprites/fluff',file));
 await require('./glass.cjs')();
 await require('./dropping.cjs')();
})().catch(err=>{console.error(err);process.exitCode=1});
