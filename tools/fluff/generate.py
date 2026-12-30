"""Re-render the 3D puppet, encode hit masks and mirror production assets."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import json, os, shutil, subprocess, sys
from PIL import Image

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
import gen_sprites
os.chdir(HERE)
dst = ROOT / 'Resources/Sprites/fluff'
win = ROOT / 'windows/public/Sprites/fluff'
dst.mkdir(parents=True, exist_ok=True)
win.mkdir(parents=True, exist_ok=True)

# Frames, fps. One-shot durations correspond to action timing in kf-core.
clips = dict(idle=(28,8),walk=(12,18),fly=(10,22),hover=(10,22),dive=(9,20),
             fly_fish=(19,20),eat=(21,15),sing=(12,12),watch=(16,8),sun=(14,7),
             sleep=(10,4),happy=(10,15),egg=(14,10),dead=(1,1),poop=(8,12),
             peck=(6,20),hide=(12,8),shake=(28,20),puff=(18,20),shiver=(6,22),
             forage=(27,15),miss=(99,15),visitor_idle=(20,6),visitor_fly=(10,22),visitor_sing=(12,12))
def bases(s,n):
    return ['dead'] if s=='dead' else [s+'_'+str(i) for i in range(n)]

# A short lead-in plays exactly once before the original idle, sleep or
# flight loop. Keep the original poses and names available for menu art.
leads={'fly':('push',4),'idle':('settle',3),'sleep':('drowse',3)}
extra={**leads,'happy':('nuzzle',6)}
sequences={s:bases(s,n) for s,(n,_) in clips.items()}
for state,(label,n) in extra.items():
    if state in leads: sequences[state][:0]=bases(label,n)
    else: sequences[state].extend(bases(label,n))
manifest={'fps':{s:fps for s,(_,fps) in clips.items()},'sequences':sequences}

def frame(job):
    state, i, n, base = job
    subprocess.run(['./film','sprite',state,str(i),str(n),'320','4','0.82',str(dst/(base+'.png'))],check=True)

if '--pack' not in sys.argv:
    subprocess.run(['bash','build.sh'],check=True)
    parts={s:n for s,(n,_) in clips.items()}
    parts.update(extra.values())
    targets=set(sys.argv[1:])
    targets.update(label for s,(label,_) in extra.items() if s in sys.argv)
    tasks=[(s,i,n,base) for s,n in parts.items() for i,base in enumerate(bases(s,n))
           if not targets or s in targets]
    with ThreadPoolExecutor(max_workers=int(os.environ.get('KF_JOBS','8'))) as pool:
        list(pool.map(frame,tasks))
    if len(sys.argv)==1 or 'icon' in sys.argv:
        subprocess.run(['./film','sprite','icon','0','1','1024','3','1.0',str(ROOT/'Resources/FluffIcon.png')],check=True)

(dst/'sprites.json').write_text(json.dumps(manifest,indent=2)+'\n')
for names in sequences.values():
    for name in names:
        with Image.open(dst/(name+'.png')) as im:
            assert im.size==(320,320) and im.mode=='RGBA'
            box=im.getbbox()
            assert box
            if min(box[0],box[1],320-box[2],320-box[3])<2: print('margin',name,box)
gen_sprites.write_hit_masks('fluff',sequences)
for entry in dst.iterdir():
    if entry.suffix in ('.json','.png'):
        shutil.copyfile(entry,win/entry.name)
print(len(clips),'actions,',sum(len(seq) for seq in sequences.values()),'frames')
