from pathlib import Path
from PIL import Image
import numpy as np, math,json
root=Path(__file__).parent
result={}
limit=dict(K=1.12,Q=1.10,B=1.06,N=1.04,R=1.02,P=.99)
approved=dict(K=119.83,Q=121.08,B=139.24,N=134.04,R=127.14,P=163.33)
for tilt in (30,40):
    sizes={}
    for k,w in approved.items():
        bounds=[]
        for p in (root/'sprites'/f'tilt{tilt}').glob(f'*-{k}.png'):
            a=np.asarray(Image.open(p))[:,:,3];y,x=np.where(a>=245)
            bounds.append((int(x.min()),int(y.min()),int(x.max()+1),int(y.max()+1)))
        assert len(bounds)==8
        h=max(b[3]-b[1] for b in bounds)
        # Deeper angle grows the silhouette vertically; limit occlusion.
        if tilt==40:w=min(w,280*limit[k]*math.cos(math.radians(tilt))/h*100)
        sizes[k]=round(w,2)
        print(tilt,k,sizes[k],round(h*sizes[k]/280/100/math.cos(math.radians(tilt)),2))
    result[tilt]=sizes
(root/'sprite-sizes.js').write_text('"use strict";\nconst TKSpriteSizes=Object.freeze('+json.dumps(result)+');\n')
