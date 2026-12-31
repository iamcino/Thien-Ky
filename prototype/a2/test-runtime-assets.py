from pathlib import Path
import hashlib, json
import numpy as np
from PIL import Image
root=Path(__file__).parent
data=json.loads((root/'RUNTIME-SHA256.json').read_text())
assert len(data)==114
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
print('PASS 114 runtime hashes and 96 lossless WebP visible RGBA+alpha')
