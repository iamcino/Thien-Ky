"""Build the original Artisan Web sprites offline with Bob v2.0 (MIT).
The invisible calibration box fixes framing for every mesh. A separate pair of
ground markers measures world-space scale and origin at both camera angles.
No Bob binary, procedural renderer or network dependency is shipped to Web.
"""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from tempfile import TemporaryDirectory
import argparse, hashlib, json, math, subprocess
import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent
MODELS = (ROOT / "models.pipe").read_text()
KINDS = dict(P="pawn", R="rook", N="knight", B="bishop", Q="queen", K="king")
W, H, OX, OY, CELL = 280, 406, 140, 328, 190
BODY = (640, 928)
ANGLES = (30, 40, "mobile40")
MOBILE_SCALE = (1.02,1.02,.62)
MOBILE_VIEW_SCALE = .98
# Wider feet and lower center of gravity at deeper tilt on narrow touch screens.
# The deeper tilt uniformly reduces the set rather than distorting individual
# pieces. Every physically centered square remains selectable even behind a king.
VIEW_SCALE = {30: 1, 40: .73}
SIDES = ("white", "black")

def scene(tilt, what, spp):
    a = math.radians(40 if tilt=="mobile40" else tilt)
    return MODELS + """
bounds = box(2,2,2.6,z0=-.45) | mat("calibration",alpha=0)
""" + what + f'''
light("area",at=(-4,-5,9),look=(0,0,.5),power=1100,size=3.8,color="#fff1dd")
light("area",at=(5,-2,7),look=(0,0,.5),power=495,size=3.8,color="#e5edff")
light("area",at=(0,5,7),look=(0,0,.5),power=820,size=2.8,color="#fff3db")
world(color="#333234")
camera((0,{-10*math.sin(a):.9f},{10*math.cos(a):.9f}),(0,0,0),ortho=true,fov=26)
render(size={BODY},spp={spp},bounces=5,ground=false,transparent=true,tonemap="agx",exposure=-.25,threads=4,denoise=false,seed=721)
'''

def render(bob, temp, name, script):
    src = temp / (name + ".pipe")
    out = temp / (name + ".png")
    src.write_text(script)
    run = subprocess.run([str(bob), "eval", "--scene", "--render", str(out), str(src)], capture_output=True, text=True, check=True)
    if "WT=ok" not in run.stdout:
        raise ValueError(run.stdout + run.stderr)
    return Image.open(out).convert("RGBA")

def marker_calibration(bob, temp, tilt):
    im = render(bob, temp, f"cal-{tilt}", scene(tilt,
        'markers = cyl(.018,.001,z0=0,at=[(-.5,0,0),(.5,0,0)],segs=64) | mat("red",color="#ff0000",emissive="#ff0000",emission=1)', 16))
    alpha = np.asarray(im)[:,:,3].astype(float)
    yy, xx = np.indices(alpha.shape)
    coords = []
    for mask in [xx < BODY[0]/2, xx >= BODY[0]/2]:
        a = alpha * mask
        assert 0 < a.sum() < 255*1000
        coords.append(((a*xx).sum()/a.sum()+.5, (a*yy).sum()/a.sum()+.5))
    (x1,y1),(x2,y2) = coords
    assert abs(y1-y2)<1 and x2-x1>=CELL
    return ((x1+x2)/2,(y1+y2)/2,x2-x1)

def mask_for(im):
    a = np.asarray(im)[:,:,3]
    ys,xs = np.where(a>=100)
    left,right = [],[]
    samples = sorted(set([int(ys.min()),int(ys.max())]+list(range(int(ys.min()),int(ys.max())+1,3))))
    for y in samples:
        row = np.where(a[y]>=100)[0]
        if len(row):
            left.append((max(0,row.min()-1),y))
            right.append((min(W,row.max()+2),y))
    return "polygon("+",".join(f"{x/W*100:.3f}% {y/H*100:.3f}%" for x,y in left+right[::-1])+")"

def main():
    p=argparse.ArgumentParser();p.add_argument("--bob",required=True,type=Path);p.add_argument("--spp",type=int,default=40);p.add_argument("--jobs",type=int,default=2);p.add_argument("--mobile-only",action="store_true");a=p.parse_args()
    bob=a.bob.resolve()
    # Versions other than v2.0 may change geometry and render framing.
    print(subprocess.check_output([str(bob),"version"],text=True).strip(),flush=True)
    with TemporaryDirectory() as tmp:
        temp=Path(tmp)
        angles=("mobile40",) if a.mobile_only else ANGLES
        cal={tilt:marker_calibration(bob,temp,tilt) for tilt in angles}
        print("Camera calibration",cal,flush=True)
        def one(task):
            tilt, side, kind = task
            fn = "pale" if side=="white" else "ink"
            yaw = 180 if side=="black" and kind=="N" else 0
            scale=MOBILE_SCALE if tilt=="mobile40" else (.94,.94,.88)
            rim=(scale[0],scale[1],.88)
            script = f"body = {fn}(_{KINDS[kind]}) | scale{scale} | rot(0,0,{yaw})\nband = brassy(_band) | scale{rim}\n"
            im=render(bob,temp,f"{tilt}-{side}-{kind}",scene(tilt,script,a.spp))
            cx,cy,scale=cal[tilt]; ratio=scale/CELL
            # Resample premultiplied color to avoid fringe contamination.
            im=im.convert("RGBa").transform((W,H),Image.Transform.AFFINE,(ratio,0,cx-OX*ratio,0,ratio,cy-OY*ratio),resample=Image.Resampling.BICUBIC).convert("RGBA")
            alpha=im.getchannel("A"); b=alpha.getbbox()
            assert b and b[0]>0 and b[1]>0 and b[2]<W and b[3]<H, (task,b)
            out=ROOT/"sprites"/("mobile40" if tilt=="mobile40" else f"tilt{tilt}")/f"artisan-{side}-{kind}.webp"
            out.parent.mkdir(parents=True,exist_ok=True)
            im.save(out,format="WEBP",lossless=True,method=6,exact=True)
            back=Image.open(out).convert("RGBA")
            aa,bb=np.asarray(im),np.asarray(back)
            assert np.array_equal(aa[:,:,3],bb[:,:,3]) and np.array_equal(aa[aa[:,:,3]>0],bb[bb[:,:,3]>0])
            row=dict(path=str(out.relative_to(ROOT.parent)), bytes=out.stat().st_size,sha256=hashlib.sha256(out.read_bytes()).hexdigest(),bbox=list(b))
            print("PASS",task,b,out.stat().st_size,flush=True)
            return f"{tilt}-{side}-{kind}",mask_for(im),row
        with ThreadPoolExecutor(max_workers=a.jobs) as pool:
            result=list(pool.map(one,[(t,s,k) for t in angles for s in SIDES for k in KINDS]))
    if a.mobile_only:
        previous=json.loads((ROOT/"manifest.json").read_text())
        masks_old=json.loads((ROOT.parent/"artisan-assets.js").read_text().split("Object.freeze(",1)[1].rsplit(");",1)[0])["masks"]
        prior=[r for r in previous["assets"] if "/mobile40/" not in r["path"]]
        result=[(k,v,r) for k,v,r in result if k.startswith("mobile40-")]
        masks={k:v for k,v in masks_old.items() if not k.startswith("mobile40-")}
        masks.update({k:m for k,m,_ in result})
        assets=prior+[r for _,_,r in result]
        cal={**previous["calibration"],**cal}
    else:
        masks={k:m for k,m,_ in result}
        assets=[r for _,_,r in result]
    meta={"cellPixels":CELL,"origin":[OX,OY],"widthPercent":W/CELL*100,"baseFraction":(.361*2*.94*CELL)/W,"viewScale":VIEW_SCALE,"mobileViewScale":MOBILE_VIEW_SCALE,"mobileBaseFraction":(.361*2*MOBILE_SCALE[0]*CELL)/W,"calibration":cal,"assets":assets}
    (ROOT/"manifest.json").write_text(json.dumps(meta,indent=2)+"\n")
    (ROOT.parent/"artisan-assets.js").write_text('"use strict";\n// Generated by artisan/generate.py; same ground-origin anchor as V16.\nconst TKArtisan=Object.freeze('+json.dumps({"width":meta["widthPercent"],"baseFraction":meta["baseFraction"],"viewScale":VIEW_SCALE,"mobileBaseFraction":meta["mobileBaseFraction"],"mobileViewScale":MOBILE_VIEW_SCALE,"masks":masks},separators=(",",":"))+');\n')

if __name__=="__main__":
    main()
