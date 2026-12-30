// Short review reel. Timings in seconds follow brain/act.rs and the runtime manifest.
const sharp=require('sharp'),path=require('node:path'),fs=require('node:fs'),{spawn}=require('node:child_process'), {once}=require('node:events');
const res=path.resolve(__dirname,'../../Resources'), dir=path.join(res,'Sprites/fluff'),read=file=>path.join(dir,file+'.png');
const {sequences,fps}=require(path.join(dir,'sprites.json'));
const W=1152,H=648,F=60,scale=442,pivot=791,top=104,ground=top+Math.round(.835*scale);
const smooth=t=>Math.max(0,Math.min(1,t))**2*(3-2*Math.max(0,Math.min(1,t)));
const cuts=[0,3,6.5,9,11.5];
const titles=[['叼鱼归来','稳稳落地，一口吞下。'],['捉小虫','等一下……就是现在！'],['雨停了','抖掉水珠，又是蓬松的一团。'],['炸毛','谁、谁说我吓到了？']];
const svg=t=>Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="1152" height="648">'+t+'</svg>');
const cue=[['splash',0],['eat',.95],['forage',3+4/3],['shake',6.5],['happy',7.9],['peep_3',9.54],['peep_1',10.86]];
const args=cue.flatMap(([name])=>['-i',path.join(res,name+'.wav')]);
const audio=cue.map(([k,t],i)=>'['+(i+1)+':a]adelay='+Math.round(t*1000)+':all=1[c'+i+']').join(';')+';'+cue.map((v,i)=>'[c'+i+']').join('')+'amix=inputs='+cue.length+':normalize=0,apad=whole_dur=11.5[s]';
const cache=new Map();
async function frame(name,seconds){
 const arr=sequences[name], index=Math.min(arr.length-1,Math.floor(seconds*fps[name]+.00001)),key=arr[index];
 if(!cache.has(key)) cache.set(key,await sharp(read(key)).resize(scale,scale).png().toBuffer());
 return cache.get(key);
}
async function run(){
 const river=await sharp(read('river')).resize(W,H,{fit:'cover',position:'center'}).png().toBuffer();
 const tree=await sharp(read('branch')).resize(718).png().toBuffer(),tray=await sharp(read('tray')).resize(52).png().toBuffer();
 const backgrounds=[];
 for(const [i,[title,desc]] of titles.entries()){
 const layer=svg(`<defs><linearGradient id="g"><stop stop-color="#fffaf0"/><stop offset=".25" stop-color="#fffaf0" stop-opacity=".88"/><stop offset=".61" stop-color="#fffaf0" stop-opacity=".02"/></linearGradient></defs><rect width="1152" height="648" fill="url(#g)"/>
 <g font-family="PingFang SC,Heiti SC,sans-serif" fill="#123e43"><text x="119" y="78" font-size="23" font-weight="650" letter-spacing="2">翡  2.1</text>
 <text x="68" y="246" font-family="Arial" fill="#007a70" font-size="21" letter-spacing="3" font-weight="bold">0${i+1}  /  04</text>
 <text x="63" y="333" font-size="68" font-weight="bold">${title}</text>
 <text x="68" y="392" font-size="26">${desc}</text>
 ${titles.map((v,n)=>`<rect x="${70+n*69}" y="551" rx="4" width="56" height="8" fill="${i===n?'#e8803e':'#317a77'}" opacity="${i===n?1:.32}"/>`).join('')}</g>`);
 backgrounds.push(await sharp(river).composite([{input:layer},{input:tree,top:ground-127,left:pivot-359},{input:tray,top:43,left:58}]).removeAlpha().raw().toBuffer());
 }
 const render=spawn('ffmpeg',['-v','error','-y','-f','rawvideo','-pixel_format','rgb24','-video_size',W+'x'+H,'-framerate','60','-i','-',...args,'-filter_complex',audio,'-map','0:v','-map','[s]','-pix_fmt','yuv420p','-c:v','libx264','-crf','16','-preset','fast','-c:a','aac','-b:a','128k','-ar','48000','-movflags','+faststart',process.argv[2]],{stdio:['pipe','inherit','inherit']});
 for(let k=0;k<11.5*F;k++){
  const t=k/F,i=cuts.findLastIndex(c=>c<=t),u=t-cuts[i];
  let x=pivot,y=top,name='idle',a=0;
  if(i===0){
    if(u<.95){name='fly_fish';a=u;x+=138*(1-smooth(u/.95));y-=98*(1-smooth(u/.89));}
    else if(u<2.35){name='eat';a=u-.95;}else a=u-2.35;
  }else if(i===1){
    const walk=4/3,d=walk*70*scale/160;
    x+=d/2-Math.min(walk,u)*70*scale/160;
    if(u<walk){name='walk';a=u%(2/3);}else if(u<walk+1.8){name='forage';a=u-walk;}else a=u-walk-1.8;
  }else if(i===2){
    if(u<1.4){name='shake';a=u;}else if(u<2.05){name='happy';a=u-1.4;}else a=u-2.05;
  }else if(u<.48){a=u+.5;}else if(u<1.38){name='puff';a=u-.48;}else a=u-1.38+1;
  const bird=await frame(name,a);
  const img=await sharp(backgrounds[i],{raw:{width:W,height:H,channels:3}}).composite([{input:bird,left:Math.round(x-scale/2),top:Math.round(y)}]).removeAlpha().raw().toBuffer();
  if(!render.stdin.write(img))await once(render.stdin,'drain');
 }
 render.stdin.end();const [rc]=await once(render,'exit');if(rc)throw Error('encode failed: '+rc);
}
run().catch(err=>{console.error(err);process.exitCode=1});
