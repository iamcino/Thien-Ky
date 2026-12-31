"""Lossless offline WebP delivery, preserving PNG master and all visible pixels."""
from pathlib import Path
from PIL import Image
import numpy as np,json,hashlib
root=Path(__file__).parent
manifest=[]
for tilt in (30,40):
    directory=root/'sprites'/f'tilt{tilt}'
    master=sorted(directory.glob('*.png'))
    assert len(master)==48
    for p in master:
        a=Image.open(p).convert('RGBA')
        q=p.with_suffix('.webp')
        a.save(q,format='WEBP',lossless=True,method=6,exact=True)
        b=Image.open(q).convert('RGBA')
        a=np.asarray(a);b=np.asarray(b)
        assert a.shape==b.shape==(406,280,4)
        assert np.array_equal(a[:,:,3],b[:,:,3]),p
        assert np.array_equal(a[a[:,:,3]>0],b[b[:,:,3]>0]),p
        manifest.append({'path':str(q.relative_to(root)),'png_bytes':p.stat().st_size,'webp_bytes':q.stat().st_size,
                         'sha256':hashlib.sha256(q.read_bytes()).hexdigest()})
assert len(manifest)==96
png=sum(row['png_bytes'] for row in manifest);webp=sum(row['webp_bytes'] for row in manifest)
(root/'sprites-webp-manifest.json').write_text(json.dumps({'count':96,'png_bytes':png,'webp_bytes':webp,'reduction_percent':round(100*(1-webp/png),2),'assets':manifest},indent=2)+'\n')
print('PASS 96 lossless WebP; visible RGBA+alpha exact',png,webp,round(100*(1-webp/png),2),'% smaller')
