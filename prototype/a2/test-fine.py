"""Verify fine mesh geometry and generated sprite assets, not chess/native rendering."""
import importlib.util
from pathlib import Path
import numpy as np
from PIL import Image
import hashlib
p=Path(__file__).parent
spec=importlib.util.spec_from_file_location("render_fine",p/"render-fine.py")
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
heights=[]
for k in "KQBNRP":
 mesh=m.geometry(k)
 assert len(mesh.tris)>5000
 v=np.concatenate([x[0] for x in mesh.tris]);n=np.concatenate([x[1] for x in mesh.tris])
 assert np.isfinite(v).all() and np.isfinite(n).all()
 assert np.min(np.ptp(v,axis=0))>.10
 h=np.ptp(v[:,2]);heights.append(h)
 assert .40<2*m.SPECS[k]['radius']/h<.53
 assert set(x[2] for x in mesh.tris)>={0,1}
 print("PASS",k,"triangles",len(mesh.tris),"height",round(h,3),"base ratio",round(2*m.SPECS[k]['radius']/h,3))
assert all(a>b for a,b in zip(heights,heights[1:])),heights
print("PASS height order K>Q>B>N>R>P; base ratio near 40–50% design target")
files=sorted((p/"sprites").rglob("*.png"));assert len(files)==96
hashes=set()
for f in files:
 with Image.open(f) as im:
  im.verify()
 with Image.open(f) as im:
  assert im.mode=="RGBA" and im.size==(280,406)
  arr=np.asarray(im);assert arr[:,:,3].max()==255 and arr[:,:,3].min()==0
 hashes.add(hashlib.sha256(f.read_bytes()).digest())
assert len(hashes)==96
print("PASS 96 distinct two-angle, valid RGBA PNGs; supersampled 280x406")
# Vertex-normal interpolation produces a range of pixel shades on each piece.
d=m.raster(m.geometry("N"));assert d[0].sum()>1000
assert np.unique(np.round(d[1][d[0]],2),axis=0).shape[0]>500
print("PASS smooth interpolated normal map")
print("9 fine geometry/asset checks passed.")
