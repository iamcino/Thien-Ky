"""Conservative piece silhouette hit targets, excluding transparent padding."""
from pathlib import Path
from PIL import Image
import numpy as np,json
root=Path(__file__).parent
data={}
for tilt in [30,40]:
 for side in ["white","black"]:
  for k in "KQRBNP":
   p=root/"sprites"/f"tilt{tilt}"/f"boxwood-{side}-{k}.png"
   a=np.asarray(Image.open(p))[:,:,3]
   h,w=a.shape;ys,xs=np.where(a>=100)
   y0,y1=int(ys.min()),int(ys.max())
   samples=sorted(set([y0,y1]+list(range(y0,y1+1,3))))
   left=[];right=[]
   for y in samples:
    row=np.where(a[y]>=100)[0]
    if len(row)==0:continue
    left.append((max(0,row.min()-1),y));right.append((min(w,row.max()+2),y))
   points=left+list(reversed(right))
   poly="polygon("+",".join(f"{x/w*100:.3f}% {y/h*100:.3f}%" for x,y in points)+")"
   data[f"{tilt}-{side}-{k}"]=poly
assert len(data)==24
(root/"hitmasks.js").write_text('"use strict";\nconst TKHitMasks=Object.freeze('+json.dumps(data,separators=(",",":"))+');\n')
print("PASS",len(data),"geometry-specific hit masks")
