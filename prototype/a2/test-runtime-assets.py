from pathlib import Path
import hashlib, json
import numpy as np
from PIL import Image
root=Path(__file__).parent
data=json.loads((root/'RUNTIME-SHA256.json').read_text())
assert len(data)==154
for name,digest in data.items():
    raw=(root/name).read_bytes()
    assert len(raw)==digest["bytes"] and hashlib.sha256(raw).hexdigest()==digest["sha256"], name
assets=json.loads((root/'sprites-webp-manifest.json').read_text())
assert assets['count']==len(assets['assets'])==96
for row in assets['assets']:
    p=root/row['path']; q=p.with_suffix('.png')
    a=np.asarray(Image.open(q).convert('RGBA')); b=np.asarray(Image.open(p).convert('RGBA'))
    assert a.shape==b.shape==(406,280,4), p
    assert np.array_equal(a[:,:,3],b[:,:,3]) and np.array_equal(a[a[:,:,3]>0],b[b[:,:,3]>0]), p
    assert hashlib.sha256(p.read_bytes()).hexdigest()==row['sha256'], p
print('PASS 154 runtime hashes and 96 lossless WebP visible RGBA+alpha')

# Artisan assets are lossless WebP runtime-only masters, from an original
# Bob mesh scene with independent material and orientation calibrations.
from collections import deque
from math import cos, radians
m=json.loads((root/'artisan/manifest.json').read_text())
assert m['cellPixels']==190 and m['origin']==[140,328]
assert m['viewScale']=={'30':1,'40':.73}
assert len(m['assets'])==36
expected={f'artisan/sprites/tilt{t}/artisan-{s}-{k}.webp' for t in (30,40) for s in ('white','black') for k in 'KQRBNP'}
expected|={f"artisan/sprites/mobile40/artisan-{s}-{k}.webp" for s in ("white","black") for k in "KQRBNP"}
assert {a['path'] for a in m['assets']}==expected
assert expected<=set(data)
for row in m['assets']:
    p=root/row['path']
    raw=p.read_bytes()
    assert len(raw)==row['bytes'] and hashlib.sha256(raw).hexdigest()==row['sha256']
    im=Image.open(p).convert("RGBA")
    assert im.size==(280,406)
    a=np.asarray(im)[:,:,3]
    assert [int(x) for x in im.getchannel('A').getbbox()]==row['bbox']
    assert a.min()==0 and a.max()==255
    # opaque body is one connected sculpture; no stray wood/facets outside it
    bitmap=a>=128
    seen=np.zeros_like(bitmap)
    sizes=[]
    for y,x in zip(*np.nonzero(bitmap)):
        if seen[y,x]:continue
        seen[y,x]=1;q=deque([(y,x)]);n=0
        while q:
            i,j=q.pop();n+=1
            for u,v in ((i-1,j),(i+1,j),(i,j-1),(i,j+1)):
                if 0<=u<406 and 0<=v<280 and bitmap[u,v] and not seen[u,v]:
                    seen[u,v]=1;q.append((u,v))
        sizes.append(n)
    sizes.sort(reverse=True)
    assert sizes[0]>1000 and all(n<5 for n in sizes[1:]),(p,sizes[:10])
    # Worst-case separation of neighboring projected cell centers from V16.
    # The 40-degree set scales uniformly, never changing relative body sizes.
    tilt=30 if 'tilt30' in row['path'] else 40
    distance=190*cos(radians(tilt))*.969
    view_scale=m["mobileViewScale"] if "/mobile40/" in row["path"] else m["viewScale"][str(tilt)]
    assert (328-row['bbox'][1])*view_scale<distance,(p,distance)
    assert a[328,140]>=128
assert all(abs(c[0]-320)<1 and abs(c[1]-464)<1 and 219<c[2]<221 for c in m['calibration'].values())
print('PASS 36 Artisan WebP hashes, connected opaque silhouettes, calibrated ground pivot, 30/40 head clearance')
