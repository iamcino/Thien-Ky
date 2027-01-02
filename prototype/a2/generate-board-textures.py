"""Original deterministic board material maps. No downloaded photos/assets.
Board-wide coordinates keep grain/veins continuous across the 64 cells.
"""
from pathlib import Path
import numpy as np
from PIL import Image
from hashlib import sha256
import json
N=768
out=Path(__file__).parent/'assets'/'materials';out.mkdir(parents=True,exist_ok=True)
y,x=np.mgrid[0:N,0:N].astype(np.float32)/(N-1)

def field(rng,nx,ny):
    src=rng.normal(0,1,(ny,nx)).astype(np.float32)
    img=Image.fromarray(src,mode='F').resize((N,N),Image.Resampling.BICUBIC)
    return np.array(img,dtype=np.float32)
def rgb(hexcolor):
    return np.array([int(hexcolor[i:i+2],16) for i in (1,3,5)],dtype=np.float32)
def paint(name,base,variation,tint=(1,1,1)):
    v=np.asarray(variation,dtype=np.float32)
    c=rgb(base)[None,None,:]+v[:,:,None]*np.asarray(tint,dtype=np.float32)
    img=Image.fromarray(np.clip(c,0,255).astype(np.uint8),'RGB')
    p=out/(name+'.jpg');img.save(p,quality=88,optimize=True,subsampling=0)
    return p

paths=[]
# Wood: maple/walnut longgrain, fibers and growth bands with knot deflection.
rng=np.random.default_rng(6615)
warp=0.024*field(rng,6,9)+0.007*field(rng,18,28)
fiber=field(rng,12,230);grain_fine=field(rng,25,400)
ring_y=y+warp
for cx,cy,strength in [(0.22,.77,.018),(.82,.21,.011)]:
    dx=(x-cx)*.32;dy=y-cy
    ring_y+=strength*np.exp(-(dx*dx+dy*dy)/.006)*np.sin(dy*43)/(1+(dx*dx+dy*dy)*100)
phase=ring_y*2*np.pi*37+.45*field(rng,5,22)
latewood=-(np.clip(np.sin(phase),0,1)**7)
coarse=field(rng,4,16)*2.8
pores=np.maximum(0,field(rng,150,350)-1.1)
wood=4.5*latewood+2.8*fiber+1.4*grain_fine+coarse-2.1*pores
paths += [paint("wood-light","#d9b785",wood*.82,(1,.86,.68)),paint("wood-dark","#8c684d",wood*1.2,(1,.78,.62)),paint("wood-frame","#4e3122",wood*.95,(1,.85,.72))]
# Marble: large cloudy calcite mottling, disordered angular veins + branchlets.
rng=np.random.default_rng(903)
cloud=5*field(rng,5,5)+2.3*field(rng,14,18)+.9*field(rng,76,74)
turb=.11*field(rng,5,6)+.045*field(rng,13,15)+.014*field(rng,38,45)+.004*field(rng,128,121)
# only a few main seams, irregular thickness and secondary vein branching.
t=.73*x+y+turb
phase=t*2*np.pi*1.7+.8*field(rng,6,6)
vein=np.exp(-np.abs(np.sin(phase))*18)
halo=np.exp(-np.abs(np.sin(phase))*4)
branch=np.exp(-np.abs(np.sin((t+.085*field(rng,8,8))*2*np.pi*3.4+1.4))*23)
detail=field(rng,190,180)
light_map=cloud-18*vein-6*halo-6*branch+detail*.6
dark_map=cloud*.8+24*vein+8*halo+7*branch+detail*.7
paths += [paint("marble-light","#dfddd1",light_map,(.9,1,1.12)),paint("marble-dark","#647e72",dark_map,(1.04,1,.84)),paint("marble-frame","#949e92",dark_map*.7,(.88,1,1.03))]
# Slate: subtle micaceous mineral facets, diagonal cleavage strata, matte pores.
rng=np.random.default_rng(442)
cloud=4*field(rng,6,5)+2*field(rng,27,33)+1.4*field(rng,96,80)
layers=field(rng,8,90)+.65*field(rng,15,220)
crumb=field(rng,260,290)
# Directional clefts wander and fade instead of crossing each cell uniformly.
cleavage=(.60*x+y+.035*field(rng,7,8)+.008*field(rng,35,40))*2*np.pi*13
seams=np.exp(-np.abs(np.sin(cleavage))*19)*np.maximum(0,field(rng,8,8))
mineral=(np.maximum(crumb-1.25,0)*4 -np.maximum(-crumb-1.15,0)*3)
slate=cloud+2*layers+mineral-5*seams
paths += [paint("slate-light","#bdc0b6",slate*.8,(.87,1,.91)),paint("slate-dark","#48534f",slate,(.78,1,.89)),paint("slate-frame","#4d5753",slate*.88,(.83,1,.94))]
# Artisan: understated mineral-coloured microfiber and walnut frame.
# Original procedural maps; tile noise is deliberately low-contrast.
rng=np.random.default_rng(721)
leather=1.5*field(rng,180,180)+.6*field(rng,350,350)+.4*field(rng,28,28)
paths += [paint("artisan-light","#c9c0ae",leather,(1,.98,.92)),paint("artisan-dark","#494746",leather*.8,(1,.98,.95)),paint("artisan-frame","#6c4830",wood*1.1,(1,.84,.65))]
manifest={p.name:{"bytes":p.stat().st_size,"sha256":sha256(p.read_bytes()).hexdigest(),"size":[N,N]} for p in paths}
(out/"manifest.json").write_text(json.dumps(manifest,indent=2)+"\n")
print("Rendered",len(paths),"original maps,",sum(p.stat().st_size for p in paths),"bytes")
