#!/usr/bin/env python3
"""Exercise the signed Mac app using ephemeral defaults. Never touch the user's save."""
from pathlib import Path
import os, subprocess, sys, tempfile
from PIL import Image
import numpy as np

def verify_snapshot(png):
    log = png.with_name(png.stem + '_debug.log').read_text()
    fields = dict(l.split(' = ',1) for l in log.splitlines() if ' = ' in l)
    name = fields['当前帧']
    theme = 'fluff' if name.startswith('miss_') else fields['主题']
    src = ROOT / 'Resources' / 'Sprites' / theme / (name + '.png')
    with Image.open(png) as shot, Image.open(src) as ref:
        actual = np.asarray(shot.convert('RGBA'))[:,:,3] > 32
        target = np.asarray(ref.convert('RGBA').resize(shot.size))[:,:,3] > 32
        def overlap(a):
            return np.logical_and(actual,a).sum() / max(1,np.logical_or(actual,a).sum())
        upright = max(overlap(target),overlap(target[:,::-1]))
        inverted = max(overlap(target[::-1]),overlap(target[::-1,::-1]))
        print(png.name,name,'mask overlap %.4f, inverted %.4f' % (upright,inverted))
        assert upright > .94 and upright > inverted, png

ROOT=Path(__file__).resolve().parents[1]
binary=ROOT/'build/KingfisherPet.app/Contents/MacOS/KingfisherPet'
root=Path(tempfile.mkdtemp(prefix='kf-v2-',dir=os.environ.get('KF_CHECK_ROOT')))
print(root, flush=True)
tests=sys.argv[1:] or ['scene_weather','scene_fish','scene_guests','menubar','more','more-en','miss','assets','ui','ui-en','audio','smoke','sleepwake','vis_toggle','weather_acts','growth_acts','growth_hatch']
errors=[]
for label in tests:
    kind=label.split('-')[0]
    out=root/label
    out.mkdir()
    env=dict(os.environ,KF_ISOLATED='1',KF_TRACE='1',KF_TEST=kind,KF_SNAPSHOT_DIR=str(out),KF_LANG='en' if label.endswith('-en') else 'zh',KF_AUDIO='1' if kind=='audio' else '0')
    log=out/'kf_debug.log'
    try:
        result=subprocess.run([binary],env=env,timeout=40,stdout=subprocess.DEVNULL,stderr=(out/'stderr.log').open('wb'))
        data=log.read_text() if log.exists() else ''
        checks=[line for line in data.splitlines() if f'TEST {kind} ' in line]
        print(label,checks, flush=True)
        assert result.returncode==0 and checks and f'TEST {kind} PASS' in checks[-1]
        if kind=='miss':
            assert len(list(out.glob('kf_miss_*.png')))==6
            for png in sorted(out.glob('*.png')): verify_snapshot(png)
        if kind=='growth_acts':
            after=data
            for state in ['eat','happy','shiver','puff','idle']:
                mark='cmd anim '+state
                assert mark in after, state
                after=after.split(mark,1)[-1]
            print('growth animation sequence verified',flush=True)
        if kind=='sleepwake':
            assert 'PetView suspend' in data and 'didWake effects=' in data
            assert 'POOP refall' not in data.split('didWake effects=')[-1]
        if kind=='assets': assert 'TEST theme=fluff frames=448 total=448' in data
        if kind=='menubar':
            # Verify the live mounted views, including two switches while open.
            # AppKit may change a view's appearance without repainting its children.
            for page in ['menu','more']:
                for index,night in enumerate([True,False,True]):
                    with Image.open(out/f'{page}-{index}.png') as shot:
                        buf=np.asarray(shot.convert('RGB'))
                    body=buf[buf.shape[0]//3:,:,:]
                    surface=np.median(body,axis=(0,1))
                    assert (surface.max()<135 if night else surface.min()>165), (page,index,surface)
                    print(page,index,'night' if night else 'day','median RGB',surface,flush=True)
            assert 'nativeTracking=true' in checks[-1]
        if kind=='ui':
            for page in ['settings','weather','neighbors','menu','progress','about','access','pair','update']:
                assert (out/f'ui-{page}.png').stat().st_size>5000
        if kind=='audio':
            assert 'failures=[]' in data and 'playing=miss' in data and 'playing=peep_' in data
        subprocess.run([sys.executable,ROOT/'tools/check_trace.py',log,'0','all'],check=True)
    except (AssertionError,subprocess.SubprocessError) as e:
        print(label,'failed',repr(e),flush=True)
        errors.append(label)
print('failed:',errors)
sys.exit(bool(errors))
