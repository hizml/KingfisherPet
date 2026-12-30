// Windows installer illustrations use the same authored scene and model.
const fs=require('node:fs'),sharp=require('sharp'),path=require('node:path');
process.chdir(path.resolve(__dirname,'../..'));
async function compose(file,w,h,pose,birdSize,x,y){
 const water=await sharp("Resources/Sprites/fluff/river.png").resize(w,h,{fit:'cover',position:'right'}).png().toBuffer();
 const bird=await sharp('Resources/Sprites/fluff/'+pose+'.png').resize(birdSize,birdSize).png().toBuffer();
 const rgb=await sharp(water).composite([{input:bird,top:y,left:x}]).removeAlpha().raw().toBuffer({resolveWithObject:true});
 const pitch=Math.ceil(w*3/4)*4;
 const dst=Buffer.alloc(54+pitch*h);dst.write('BM');dst.writeUInt32LE(dst.length,2);dst.writeUInt32LE(54,10);dst.writeUInt32LE(40,14);dst.writeInt32LE(w,18);dst.writeInt32LE(h,22);dst.writeUInt16LE(1,26);dst.writeUInt16LE(24,28);dst.writeUInt32LE(pitch*h,34);
 for(let j=0;j<h;j++)for(let i=0;i<w;i++)for(let k=0;k<3;k++)dst[54+pitch*(h-1-j)+3*i+k]=rgb.data[((j*w+i)*rgb.info.channels)+2-k];
 fs.writeFileSync('windows/src-tauri/icons/nsis-'+file+'.bmp',dst);
}
(async()=>{await compose('header',150,57,'idle_12',57,74,0);await compose('sidebar',164,314,'happy_5',160,2,78)})().catch(e=>{console.error(e);process.exitCode=1});
