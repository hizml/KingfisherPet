"""Build the single-edition hit tables. Artwork itself is rendered by tools/fluff/."""
from pathlib import Path
import json,struct
from PIL import Image
import numpy as np

DIR=Path(__file__).resolve().parent.parent / 'Resources/Sprites/fluff'
STATES='idle walk fly hover dive fly_fish eat sing watch sun sleep happy egg dead poop peck hide shake puff shiver forage miss'.split()
def write_hit_masks(theme='fluff',sequences=None):
    if theme!='fluff':
        raise ValueError(theme)
    data=json.loads((DIR/'sprites.json').read_text())
    sequences=sequences or data['sequences']
    masks=bytearray(b'KFHIT1'+bytes([80,len(STATES)]))
    exact=bytearray(b'KFF2')
    for state in STATES:
        exact+=struct.pack('<HH',len(sequences[state]),int(data['fps'][state]))
    for state in STATES:
        rows=[]
        for name in sequences[state]:
            with Image.open(DIR/(name+'.png')) as im:
                assert im.size==(320,320) and im.mode=='RGBA'
                alpha=np.asarray(im.getchannel('A'))
                mask=(alpha>16).reshape(80,4,80,4).any(axis=(1,3))
                rows.append(np.packbits(mask))
        masks+=np.bitwise_or.reduce(rows,axis=0).tobytes()
        raw=np.stack(rows).tobytes()
        if state=='miss':(DIR/'miss-hit.bin').write_bytes(raw)
        exact+=raw
    (DIR/'hit.bin').write_bytes(masks)
    (DIR/'frames-hit.bin').write_bytes(exact)
    print(f'KFF2: {len(STATES)} actions, {(len(exact)-4-len(STATES)*4)//800} poses')
if __name__=='__main__': write_hit_masks()
