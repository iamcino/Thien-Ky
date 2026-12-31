"""Verify substantial body alpha is one connected silhouette per sprite."""
from pathlib import Path
from PIL import Image
import numpy as np
root=Path(__file__).parent
checked=0
for p in sorted((root/'sprites').rglob('*.png')):
    a=np.asarray(Image.open(p))[:,:,3]>=128
    seen=np.zeros_like(a);sizes=[]
    h,w=a.shape
    for y,x in zip(*np.nonzero(a)):
        if seen[y,x]:continue
        stack=[(y,x)];seen[y,x]=True;n=0
        while stack:
            i,j=stack.pop();n+=1
            for u,v in ((i-1,j),(i+1,j),(i,j-1),(i,j+1)):
                if 0<=u<h and 0<=v<w and a[u,v] and not seen[u,v]:
                    seen[u,v]=True;stack.append((u,v))
        sizes.append(n)
    sizes.sort(reverse=True)
    assert sizes and sizes[0]>1000,p
    assert all(n<5 for n in sizes[1:]),(p,sizes[:10])
    checked+=1
assert checked==96
print('PASS 96 silhouettes contain no detached visible components >=5px (alpha>=128)')
