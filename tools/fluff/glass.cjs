// Fixed-size crack artwork shared by both desktop compositors.
// Plate units are logical points. The origin is the first contact of the beak.
// Each child path starts on a parent vertex and grows away from the origin.
const fs = require("node:fs"), path = require("node:path"), sharp = require("sharp");
const root = path.resolve(__dirname, "../..");
function plate() {
  let seed = 0x173fa;
  const rand = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296;
  const r = (a,b) => a + rand()*(b-a), rad = d => d*Math.PI/180;
  const xy = ([x,y],a,len) => [x+len*Math.cos(a),y+len*Math.sin(a)];
  const radius = p => Math.hypot(...p);
  const verts = ps => ps.map(p => p.map(v => v.toFixed(3)).join(",")).join(" ");
  const shadows = [],edges = [],glints = [],facets = [];
  const interpolate = (a,b,f) => [a[0]*(1-f)+b[0]*f,a[1]*(1-f)+b[1]*f];
  // Sparkles and micro-chips use a separate stream so tuning the glass never
  // changes the outline of a major fracture.
  let fleckSeed=193;
  const uniform=()=> (fleckSeed=(Math.imul(fleckSeed,1664525)+1013904223)>>>0)/4294967296;
  const between=(a,b)=>a+uniform()*(b-a);
  const shard = (ps,fill,alpha) => facets.push('<polygon points="'+verts(ps)+'" fill="'+fill+'" fill-opacity="'+alpha.toFixed(3)+'"/>');
  function line(arr,ps,width,color,opacity) {
    arr.push('<polyline points="'+verts(ps)+'" stroke="'+color+'" stroke-opacity="'+opacity.toFixed(3)+'" stroke-width="'+width.toFixed(3)+'"/>');
  }
  // One dark fracture floor, one displaced glint. Individual faces point toward
  // the light at different angles, so the highlights break up along the path.
  function fracture(points, thickness, strength) {
    for(let j=1;j<points.length;j++){
      const a=points[j-1],b=points[j];
      const mid=(radius(a)+radius(b))/2;
      const taper = (1-.34*mid/180)*(j===points.length-1 && points.length>3 ? .62 : 1);
      const k = thickness*r(.88,1.06)*taper;
      const dir = Math.atan2(b[1]-a[1],b[0]-a[0]);
      const normal = dir+(Math.sin(dir)-Math.cos(dir)>0 ? 1:-1)*Math.PI/2;
      const offset=xy([0,0],normal,.65*k);
      const bright = [a,b].map(([x,y]) => [x+offset[0],y+offset[1]]);
      const dark = [a,b].map(([x,y]) => [x-offset[0]*.28,y-offset[1]*.28]);
      line(shadows,dark,2.23*k,"#0d2434",.14*strength);
      line(edges,dark,1.05*k,"#092230",r(.58,.78)*strength);
      line(glints,bright,.76*k,"#ffffff",r(.74,.97)*strength);
      if (k>.58 && uniform()<.44 && mid<125) {
        const high=xy(interpolate(a,b,between(.12,.76)),normal,between(.55,2.8)*k);
        shard([bright[0],high,bright[1]],uniform()>.24?"#f5fffe":"#213549",between(.07,.31));
        line(glints,[bright[0],high],k*.48,"#ffffff",between(.16,.54));
      }
      if (mid<99 && k>.58 && uniform()<.31){
        const gap=between(.75,2.2);
        const h1=xy(interpolate(a,b,.42),normal,-gap);
        const h2=xy(interpolate(a,b,.66),normal,-gap*1.25);
        line(edges,[a,h1,h2,b],.42*k,"#061e28",.40);
        line(glints,[xy(h1,normal,-.48),xy(h2,normal,-.38)],.56*k,"#fafdfd",.72);
        shard([a,h1,h2,b],uniform()>.44?"#16313f":"#c9e9f2",.113);
      }
      if(mid<75 && rand()<.21) {
        facets.push('<polygon fill="#dbf4ff" fill-opacity=".14" points="'+verts([a,b,xy(b,normal,r(1.2,2.9)*k)])+'"/>');
      }
    }
  }
  function fork(start,angle,len,weight,side){
    const pts=[start]; let pos=start, left=len;
    while(left>.2){
      const step=Math.min(left,r(3.1,10.7));
      const next=xy(pos,angle+rad(r(-17,17)),step);
      if(radius(next)>177 || radius(next)<radius(pos)) break;
      pts.push(next);pos=next;left-=step;
    }
    fracture(pts,weight,.88);
    if(pts.length>4 && weight>.65) fork(pts[2],angle+rad(side*r(21,39)),len*.31,.47,-side);
  }
  // Uneven spoke lengths prevent an expanding circular outline.
  const spokes=[];
  for(const [degrees,extent] of [[-162,152],[-116,173],[-83,57],[-57,122],[-24,88],[4,171],[48,126],[76,69],[109,155],[144,93],[178,45]]){
    const a=rad(degrees), points=[[0,0]];
    let az=a, pos=[0,0], d=0, idx=0;
    while(d<extent-.05 && idx<38){
      const step=Math.min(extent-d,idx<3?r(2.9,5.6):r(7,19));
      az=a*.42+az*.58+rad(r(-19,19));
      pos=xy(pos,az,step);points.push(pos);d=radius(pos);idx++;
    }
    spokes.push(points);
    fracture(points,extent>130?1.12:extent>80?.96:.76,1);
    let side=rand()>.5?1:-1;
    for(let i=2;i<points.length-1;i++){
      const p=points[i],dist=radius(p);
      if(rand()>(dist>44?.39:.26))continue;
      const L=Math.min(r(10,30)+dist*.13,178-dist);
      fork(p,Math.atan2(p[1],p[0])+rad(side*r(24,58)),L,r(.58,.86),-side);
      side*=-1;
    }
  }
  // A few short bridges and translucent chipped faces close to the impact.
  for(let i=0;i<spokes.length;i++){
    const l=spokes[i],rgt=spokes[(i+1)%spokes.length];
    const a=l[1], b=rgt[1];
    const mid=[(a[0]+b[0])*.5,(a[1]+b[1])*.5];
    facets.push('<polygon fill="'+(i%3?"#ffffff":"#163746")+'" fill-opacity="'+r(.28,.65)+'" points="'+verts([[0,0],a,mid])+'"/>');
    if(i%4!==0)fracture([a,b],.67,.78);
    if([0,2,5,6,8].includes(i)){
      const p=l[3],q=rgt[i===5?4:3];
      const elbow=[.54*(p[0]+q[0])+r(-2,2),.54*(p[1]+q[1])+r(-2,2)];
      fracture([p,elbow,q],.69,.86);
    }
  }
  // Partial circumferential fissures. The break crosses the short path
  // between specific spoke vertices. Do not close them into circular rings.
  for (const [index,left,right,bow] of [[0,5,6,.13],[1,6,6,.12],[2,5,6,.08],[2,8,9,.08],
    [3,6,5,.08],[4,4,6,.17],[5,7,6,.10],[6,5,4,.03],[6,9,7,.03],[7,6,8,.21],[9,6,5,.05],[10,4,6,.05]]) {
    const a=spokes[index][left],b=spokes[(index+1)%spokes.length][right];
    if(!a||!b)continue;
    const crack=[a];
    const n=Math.min(9,Math.ceil(Math.hypot(a[0]-b[0],a[1]-b[1])/6));
    for(let k=1;k<n;k++){
      const t=k/n, q=interpolate(a,b,t),theta=Math.atan2(q[1],q[0]);
      crack.push(xy(q,theta,Math.sin(t*Math.PI)*bow*radius(q)+between(-1.3,1.3)));
    }
    crack.push(b);
    fracture(crack,between(.49,.85),.90);
    const ps=crack.slice(0,-1);
    if(uniform()<.53){
      const midpoint=interpolate(ps[0],b,.42);
      shard([...ps,b,xy(midpoint,Math.atan2(midpoint[1],midpoint[0]),-3.2)],uniform()<.66?"#ffffff":"#173147",.059);
    }
  }
  // The tiny impact pit has a ground-glass center with jagged, overlapping
  // specular facets and a hairline rim. Keep the desktop visible through it.
  const pit=[-169,-141,-111,-96,-72,-31,-14,18,37,73,99,117,140,166].map(a=>xy([0,0],rad(a),between(3.4,6.6)));
  for(let i=0;i<pit.length;i++){
    const a=pit[i],b=pit[(i+1)%pit.length], p=xy([0,0],rad(between(0,360)),between(.20,2));
    const h=xy(interpolate(a,b,.57),Math.atan2(a[1],a[0]),between(1,5));
    shard([p,a,b],uniform()<.58?"#f8ffff":"#14313e",between(.32,.76));
    shard([a,h,b],uniform()<.53?"#ddf7ff":"#172c36",between(.11,.28));
    fracture([a,b],.91,.84);
    line(glints,[a,h],between(.25,.71),"#ffffff",between(.4,.8));
  }
  for(let i=0;i<78;i++){
    const angle=rad(between(0,360)), d=between(1,5.2)**2;
    const a=xy([0,0],angle,d),b=xy(a,angle+between(-.64,.64),between(.42,3.6));
    const c=xy(a,angle+1.6,between(.18,1.21));
    shard([a,b,c],uniform()>.5?"#ffffff":"#122d3f",between(.19,.75));
    line(glints,[b,c],between(.25,.62),"#ffffff",.55);
  }
  const svg='<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="1440" viewBox="-180 -180 360 360">'+facets.join("")+
    '<g fill="none" stroke-linejoin="round" stroke-linecap="round">'+shadows.join("")+edges.join("")+glints.join("")+'</g></svg>';
  return sharp(Buffer.from(svg)).resize(720,720,{kernel:"lanczos3"}).png().toBuffer();
}
async function writeGlass() {
  const data=await plate();
  for(const base of ["Resources","windows/public"]) {
    const folder=path.join(root,base,"Sprites/fluff");
    fs.mkdirSync(folder,{recursive:true});
    fs.writeFileSync(path.join(folder,"crack.png"),data);
  }
}
module.exports=writeGlass;
if(require.main===module) writeGlass().catch(e=>{console.error(e);process.exitCode=1;});
