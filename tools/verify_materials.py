"""Read-only check of the production art, hit tables and cues. Optional prior version."""
import json, os, sys, hashlib, struct, wave
from pathlib import Path
import numpy as np
from PIL import Image
from gen_sprites import STATES
root=Path(__file__).resolve().parents[1]
res=root/'Resources'
sprites=res/'Sprites/fluff'
web=root/'windows/public'
old=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else None
for parent in (res,web):
    assert {p.name for p in (parent/'Sprites').iterdir() if p.is_dir()}=={'fluff'}
def digest(p):
    return hashlib.sha256(p.read_bytes()).digest()
def assets(parent):
    return [p for r in ('Resources','windows/public','windows/src-tauri/icons') for p in (parent/r).rglob('*')
              if p.suffix.lower() in {'.png','.ico','.icns','.bmp','.wav','.jpeg','.svg','.mp3','.jpg','.webp'}]
if old:
    prior={digest(p) for p in assets(old)}
    reused=[p for p in assets(root) if digest(p) in prior]
    assert not reused, reused
    print('No identical image or audio payload from previous release.',len(assets(root)),'paths checked including platform copies.')
manifest=json.loads((sprites/'sprites.json').read_text())
seq=manifest['sequences']
assert list(seq)==STATES+['visitor_idle','visitor_fly','visitor_sing']
assert len(seq['miss'])==99 and manifest['fps']['miss']==15
poses=[name for names in seq.values() for name in names]
assert len(poses)==len(set(poses))==448
for f in [*sprites.glob('*.png'),*sprites.glob('*.json'),*res.glob('*.wav')]:
    assert digest(f)==digest(web/f.relative_to(res)), f
assert {p.relative_to(res) for p in sprites.glob('*.png')}=={p.relative_to(web) for p in (web/'Sprites/fluff').glob('*.png')}
extras={p.stem for p in sprites.glob('*.png')}-set(poses)
assert extras==set('anger branch crack note poop rain river shadow snowflake splash_drop splash_ring sun_disk sun_rays tray zzz'.split())
for n in extras:
    with Image.open(sprites/(n+'.png')) as im:
        im.load()
        assert im.getbbox()
masks=(sprites/'frames-hit.bin').read_bytes()
header=b'KFF2'+b''.join(struct.pack('<HH',len(seq[s]),manifest['fps'][s]) for s in STATES)
assert masks.startswith(header)
k=len(header)
min_margin=320
for state,names in seq.items():
    for name in names:
        with Image.open(sprites/(name+'.png')) as im:
            im.load()
            assert im.mode=='RGBA' and im.size==(320,320)
            a=np.asarray(im.getchannel('A'))
            y,x=np.where(a>16)
            margin=int(min(x.min(),y.min(),319-x.max(),319-y.max()))
            min_margin=min(margin,min_margin)
            assert margin>=1,(name,margin)
            if state in STATES:
                target=np.unpackbits(np.frombuffer(masks[k:k+800],dtype='uint8')).reshape(80,80)
                iy,ix=np.where(target)
                # Every visible pixel must be hittable, every target cell must contain visible pixels.
                assert set(zip(iy,ix))==set(zip(y//4,x//4)),name
                k+=800
assert k==len(masks) and (k-len(header))//800==406
print(len(poses),'RGBA frames,',len(extras),'props and effects.',len(STATES),'main states and 406 per-frame alpha masks OK. Minimum visible margin:',min_margin,'pixels.')
sounds=list(res.glob('*.wav'))
assert len(sounds)==14
for f in sorted(sounds):
    with wave.open(str(f),'rb') as wav:
        assert wav.getnchannels()==1 and wav.getsampwidth()==2 and wav.getframerate()==24000
        n=wav.getnframes()
        if f.name=='miss.wav':assert n==round(24000*6.6)
        x=np.frombuffer(wav.readframes(n),dtype='<i2').astype(float)/32768
        assert len(x)==n and .1<abs(x).max()<1 and np.mean(x*x)>1e-5
        print(f.name,round(n/24000,3),'s  peak',round(20*np.log10(abs(x).max()),2),'dBFS')
print('Verified all 14 non-silent PCM cues.')
