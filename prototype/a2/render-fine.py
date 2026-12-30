"""Original procedural Staunton geometry and supersampled z-buffer render.
No external meshes, image assets, or external renderer. NumPy + Pillow.
"""
import numpy as np, math, sys, json, time
from pathlib import Path
from PIL import Image, ImageFilter
from concurrent.futures import ThreadPoolExecutor
N=48
TAU=2*math.pi
CAM=np.array([.23,-.75,.62]);CAM/=np.linalg.norm(CAM)
RIGHT=np.array([-CAM[1],CAM[0],0]);RIGHT/=np.linalg.norm(RIGHT)
UP=np.cross(CAM,RIGHT);UP/=np.linalg.norm(UP)
LIGHT=np.array([-.55,-.52,.72]);LIGHT/=np.linalg.norm(LIGHT)
FILL=np.array([.9,-.4,.28]);FILL/=np.linalg.norm(FILL)
HALF=(LIGHT+CAM);HALF/=np.linalg.norm(HALF)
W,H=100,145; OUT=280; SS=1.4
SCALE=OUT*SS/100; RW=int(W*SCALE);RH=int(H*SCALE)
DEST=Path(__file__).parent/"sprites"
DEST.mkdir(exist_ok=True)
MATS={
 "boxwood": {"white":([205,162,103],.30,36,.42), "black":([99,68,44],.33,36,.43)},
 "porcelain":{"white":([230,233,220],.46,65,.43), "black":([38,49,49],.57,65,.43)},
 "metal":{"white":([160,174,184],.72,43,.33),"black":([151,86,36],.75,43,.34)},
 "stone":{"white":([185,184,164],.12,14,.50),"black":([68,85,75],.14,14,.54)},
}
# Common turned base: felt seam, domed outer bevel, two rings, narrow incised groove.
BASE=[(0,0),(.785,0),(.945,.018),(1,.034),(1,.059),(.986,.071),(.956,.086),
      (.90,.102),(.86,.115),(.86,.126),(.91,.139),(.92,.154),(.87,.171),
      (.82,.18),(.82,.193),(.84,.203),(.83,.219),(.73,.248),(.62,.27)]
SPECS={
 "P":dict(radius=.255,height=1.03,body=[(.15,.31),(.125,.40),(.112,.48),(.135,.58),(.163,.615),(.169,.64),(.137,.659),(.125,.675),(.15,.70),(.189,.74),(.209,.81),(.203,.885),(.172,.95),(.105,1.012),(.03,1.033),(0,1.035)]),
 "R":dict(radius=.318,height=1.23,body=[(.194,.31),(.182,.43),(.177,.64),(.19,.79),(.23,.86),(.275,.885),(.292,.915),(.294,.947),(.266,.962),(.282,.979),(.305,1.002),(.31,1.035),(.30,1.065),(.248,1.067),(.237,1.045),(.237,.987),(0,.987)]),
 "N":dict(radius=.345,height=1.37,body=[(.22,.315),(.205,.37),(.22,.405),(.25,.425),(.255,.459),(.23,.477),(.20,.489),(0,.489)]),
 "B":dict(radius=.35,height=1.46,body=[(.225,.31),(.172,.39),(.125,.57),(.12,.68),(.148,.76),(.195,.795),(.218,.824),(.205,.848),(.158,.863),(.145,.885),(.194,.925),(.235,1.00),(.224,1.09),(.172,1.20),(.105,1.29),(.052,1.35),(.045,1.381),(.073,1.40),(.074,1.425),(.04,1.455),(0,1.46)]),
 "Q":dict(radius=.39,height=1.62,body=[(.245,.31),(.184,.43),(.139,.65),(.16,.86),(.21,.965),(.257,1.005),(.274,1.032),(.26,1.060),(.217,1.075),(.24,1.107),(.287,1.145),(.306,1.18),(.29,1.208),(.245,1.22),(.199,1.155),(0,1.155)]),
 "K":dict(radius=.43,height=1.8,body=[(.268,.31),(.21,.42),(.163,.65),(.178,.88),(.237,.986),(.29,1.022),(.303,1.05),(.275,1.078),(.236,1.095),(.24,1.13),(.295,1.185),(.317,1.237),(.307,1.275),(.267,1.30),(.19,1.312),(.147,1.339),(.127,1.37),(.135,1.39),(.12,1.42),(0,1.42)])
}
def unit(x):
 x=np.asarray(x,float);den=np.linalg.norm(x,axis=-1,keepdims=True);return x/np.maximum(den,1e-9)
def rounded(seq,amount=.20,n=3):
 """Rounded profile corners with quadratic blend; fine narrow ring grooves remain."""
 seq=[np.array(p,float) for p in seq];out=[seq[0]]
 for i in range(1,len(seq)-1):
  a,b,c=seq[i-1:i+2];s=b+(a-b)*amount;e=b+(c-b)*amount
  for t in np.linspace(0,1,n,endpoint=True):out.append((1-t)**2*s+2*(1-t)*t*b+t*t*e)
 out.append(seq[-1]);return np.array(out)
class Mesh:
 def __init__(self):self.tris=[]
 def tri(self,v,n,zone=0):
  v=np.asarray(v);n=np.asarray(n);face=np.cross(v[1]-v[0],v[2]-v[0])
  if np.linalg.norm(face)<1e-9:return
  if np.dot(face,n.mean(axis=0))<0:v=v[[0,2,1]];n=n[[0,2,1]]
  self.tris.append((v,n,zone))
 def quad(self,v,n,zone=0):
  self.tri(np.asarray(v)[[0,1,2]],np.asarray(n)[[0,1,2]],zone);self.tri(np.asarray(v)[[0,2,3]],np.asarray(n)[[0,2,3]],zone)
def lathe(mesh,profile,center=(0,0,0),count=N,zone=0,cut=False,rounding=True):
 p=rounded(profile,.19,3) if rounding else np.array(profile,float)
 if cut:count=76
 angles=np.arange(count)*TAU/count;cos=np.cos(angles);sin=np.sin(angles)
 pos=np.zeros((len(p),count,3));normal=np.zeros_like(pos)
 for i,(r,z) in enumerate(p):
  dr,dz=p[min(i+1,len(p)-1)]-p[max(i-1,0)];norm=unit(np.stack([cos*dz,sin*dz,np.full(count,-dr)],1))
  rr=np.full(count,max(0,r))
  if cut and 1.01<z<1.34:
   # Narrow recessed diagonal groove into the mitre cap face; no pasted texture line.
   d=rr*cos-(z-1.19)*.70
   w=np.exp(-((d-.01)/.030)**2)*(sin<-.2)*min(1,(z-1.01)*22,(1.34-z)*22)
   rr-=np.minimum(.030*w,rr*.20)
  pos[i]=np.stack([rr*cos,rr*sin,np.full(count,z)],1)+np.asarray(center)
  normal[i]=norm
 for i in range(len(p)-1):
  for j in range(count):
   k=(j+1)%count
   q=[pos[i,j],pos[i,k],pos[i+1,k],pos[i+1,j]]
   ns=[normal[i,j],normal[i,k],normal[i+1,k],normal[i+1,j]]
   z=p[i:i+2,1].mean()
   zz=zone
   if zone==0 and z<.025 and center==(0,0,0):zz=1 # dark felt seam; narrow physical layer under base
   if cut and 1.01<z<1.34:
    c=np.mean(q,axis=0)
    if c[1]<-.09 and abs(c[0]-(c[2]-1.19)*.7-.01)<.033:zz=0
   mesh.quad(q,ns,zz)
def sphere(mesh,c,r,scale=(1,1,1),zone=0,seg=22,steps=15):
 c=np.asarray(c);scale=np.asarray(scale);ps=[];ns=[]
 for a in np.linspace(-math.pi/2,math.pi/2,steps+1):
  lat=np.array([[math.cos(a)*math.cos(t),math.cos(a)*math.sin(t),math.sin(a)] for t in np.arange(seg)*TAU/seg])
  ps.append(c+lat*r*scale);ns.append(unit(lat/scale))
 for i in range(steps):
  for j in range(seg):
   k=(j+1)%seg
   mesh.quad([ps[i][j],ps[i][k],ps[i+1][k],ps[i+1][j]],[ns[i][j],ns[i][k],ns[i+1][k],ns[i+1][j]],zone)
def tube(mesh,points,radii,zone=0,seg=10):
 """Rounded raised or incised hair/eyelid details, swept along an independent 3D curve."""
 pts=np.asarray(points,float);rings=[];norms=[]
 for i,p in enumerate(pts):
  tang=unit(pts[min(i+1,len(pts)-1)]-pts[max(i-1,0)])
  ref=np.array([0,0,1]) if abs(tang[2])<.85 else np.array([1,0,0])
  u=unit(np.cross(tang,ref));v=unit(np.cross(tang,u));nn=np.array([u*math.cos(t)+v*math.sin(t) for t in np.arange(seg)*TAU/seg])
  rings.append(p+nn*radii[i]);norms.append(nn)
 for i in range(len(pts)-1):
  for j in range(seg):
   k=(j+1)%seg;mesh.quad([rings[i][j],rings[i][k],rings[i+1][k],rings[i+1][j]],[norms[i][j],norms[i][k],norms[i+1][k],norms[i+1][j]],zone)
def bezier(points,n=18):
 p=np.asarray(points,float);t=np.linspace(0,1,n)[:,None]
 return (1-t)**3*p[0]+3*(1-t)**2*t*p[1]+3*(1-t)*t*t*p[2]+t**3*p[3]
def earclip(poly):
 """Triangulate simple concave polygon (x,z)."""
 poly=np.asarray(poly);idx=list(range(len(poly)));area=np.sum(poly[:,0]*np.roll(poly[:,1],-1)-np.roll(poly[:,0],-1)*poly[:,1]);sign=1 if area>0 else -1
 def orient(a,b,c):return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])
 def inside(p,a,b,c):return all(sign*orient(x,y,p)>=-1e-10 for x,y in [(a,b),(b,c),(c,a)])
 result=[];guard=0
 while len(idx)>3 and guard<5000:
  guard+=1;found=False
  for j in range(len(idx)):
   a,b,c=idx[j-1],idx[j],idx[(j+1)%len(idx)]
   if sign*orient(poly[a],poly[b],poly[c])<=1e-9:continue
   if any(inside(poly[q],poly[a],poly[b],poly[c]) for q in idx if q not in (a,b,c)):continue
   result.append((a,b,c));idx.pop(j);found=True;break
  if not found:break
 if len(idx)==3:result.append(tuple(idx))
 return result
def loft(mesh,outline,depth=.34,rounding=.18,zone=0):
 """Carve a curved three-dimensional silhouette, front/back caps and rounded shoulder."""
 p=rounded(outline+[outline[0]],rounding,3)[:-1];center=p.mean(axis=0);n=len(p)
 levels=[(-depth/2,.72),(-depth*.445,.88),(-depth*.30,.97),(0,1),(depth*.30,.97),(depth*.445,.88),(depth/2,.72)]
 rings=[]
 for y,scale in levels:
  q=center+(p-center)*scale;rings.append(np.stack([q[:,0],np.full(n,y),q[:,1]],1))
 rings=np.array(rings);norm=np.zeros_like(rings)
 # Surface normals from two-dimensional outline tangent and across loft thickness.
 for i in range(len(levels)):
  for j in range(n):
   tangent=rings[i,(j+1)%n]-rings[i,(j-1)%n]
   thick=rings[min(i+1,len(levels)-1),j]-rings[max(i-1,0),j]
   nn=unit(np.cross(tangent,thick))
   out=rings[i,j]-[center[0],0,center[1]]
   if np.dot(nn,out)<0:nn=-nn
   if i==0:nn=unit(nn+np.array([0,-1,0])*.85)
   if i==len(levels)-1:nn=unit(nn+np.array([0,1,0])*.85)
   norm[i,j]=nn
 for i in range(len(levels)-1):
  for j in range(n):
   k=(j+1)%n;mesh.quad([rings[i,j],rings[i,k],rings[i+1,k],rings[i+1,j]],[norm[i,j],norm[i,k],norm[i+1,k],norm[i+1,j]],zone)
 tris=earclip(p)
 for i,sgn in [(0,-1),(-1,1)]:
  for ids in tris:mesh.tri(rings[i,list(ids)],np.repeat([[0,sgn,0]],3,axis=0),zone)
def battlement(mesh,a,b):
 # Annular crenellation with beveled vertical corners / sloped lid.
 def ring(z,inner,outer,trim):
  ts=np.linspace(a+trim,b-trim,5)
  return np.array([[r*math.cos(t),r*math.sin(t),z] for r,t in [(inner,ts[0])]+[(outer,t) for t in ts]+[(inner,t) for t in ts[::-1]]])
 rings=[ring(1.045,.238,.310,0),ring(1.075,.238,.315,0),ring(1.191,.238,.315,0),ring(1.224,.252,.298,.035)]
 for A,B in zip(rings,rings[1:]):
  for j in range(len(A)):
   k=(j+1)%len(A);q=np.array([A[j],A[k],B[k],B[j]]);n=unit(np.cross(q[1]-q[0],q[2]-q[0]));mesh.quad(q,np.repeat([n],4,axis=0))
 last=rings[-1]
 for j in range(1,len(last)-1):mesh.tri([last[0],last[j],last[j+1]],[[0,0,1]]*3)
def coronet(mesh):
 """One continuous hollow scalloped coronet; rounded crest tips are part of the wall."""
 angles=np.arange(96)*TAU/96;crest=(.5+.5*np.cos(8*angles))**2
 top=1.25+.145*crest;cos=np.cos(angles);sin=np.sin(angles)
 rings=[]
 for rad,z in [(.243,1.16),(.277,1.178),(.303,1.205),(.311+.008*crest,top-.030),(.300+.006*crest,top),(.279+.004*crest,top-.008),(.256,1.195),(.228,1.166)]:
  rings.append(np.stack([cos*rad,sin*rad,np.broadcast_to(z,cos.shape)],1))
 rings=np.array(rings);norm=np.empty_like(rings)
 for i in range(len(rings)):
  for j in range(len(angles)):
   da=rings[i,(j+1)%len(angles)]-rings[i,(j-1)%len(angles)];dv=rings[min(i+1,len(rings)-1),j]-rings[max(i-1,0),j];norm[i,j]=unit(np.cross(da,dv))
 for i in range(len(rings)-1):
  for j in range(len(angles)):
   k=(j+1)%len(angles);mesh.quad([rings[i,j],rings[i,k],rings[i+1,k],rings[i+1,j]],[norm[i,j],norm[i,k],norm[i+1,k],norm[i+1,j]])
def geometry(symbol):
 k=symbol.upper();spec=SPECS[k];m=Mesh()
 body=[(r*spec["radius"],z) for r,z in BASE]+spec["body"]
 lathe(m,body,cut=k=="B")
 if k=="R":
  for j in range(6):battlement(m,j*TAU/6-.21,j*TAU/6+.21)
 if k=="Q":
  coronet(m)
  lathe(m,[(.11,0),(.10,.055),(.075,.10),(.075,.16),(.065,.20),(.052,.255),(.055,.29),(0,.31)],(0,0,1.18),count=24)
  sphere(m,(0,0,1.54),.08,seg=24)
 if k=="K":
  loft(m,[(-.058,1.375),(.058,1.375),(.058,1.535),(.202,1.535),(.202,1.636),(.058,1.636),(.058,1.8),(-.058,1.8),(-.058,1.636),(-.202,1.636),(-.202,1.535),(-.058,1.535)],.165,.11)
 if k=="N":
  # A sculpted head and curved shoulder, thick mane, tapered muzzle and ear.
  direction=1 if symbol==k else -1
  p=[(-.25,.47),(.22,.47),(.28,.55),(.315,.69),(.31,.83),(.27,.98),(.18,1.13),(.07,1.24),(.025,1.37),(-.064,1.295),(-.12,1.34),(-.16,1.22),(-.23,1.17),(-.29,1.095),(-.32,1.04),(-.39,.975),(-.38,.915),(-.32,.89),(-.27,.912),(-.16,.98),(-.08,.99),(-.10,.88),(-.17,.76),(-.25,.61)]
  loft(m,[(x*direction,z) for x,z in p],.36,.22)
  for sy in (-1,1):
   # carved ridge flowing from poll down the mane; three fine relief strands.
   for j in range(3):
    q=bezier([(.075+j*.034,sy*.095,1.23),(.21+j*.012,sy*.159,1.05),(.28+j*.008,sy*.16,.80),(.17+j*.029,sy*.105,.55)],20)
    q[:,0]*=direction;tube(m,q,np.linspace(.026,.013,len(q)),zone=3,seg=9)
    g=bezier([(.055+j*.039,sy*.157,1.235),(.16+j*.04,sy*.191,1.065),(.27+j*.008,sy*.191,.82),(.185+j*.024,sy*.14,.57)],25);g[:,0]*=direction;tube(m,g,np.linspace(.008,.005,len(g)),zone=4,seg=8)
   # almond eye ring, restrained dark eye and nostril (local geometry details).
   eye=np.array([-.165*direction,sy*.190,1.147])
   sphere(m,eye,.038,(1.15,.42,.72),zone=3,seg=14,steps=9)
   sphere(m,eye+np.array([-.004*direction,sy*.014,.001]),.025,(1.12,.54,.78),zone=2,seg=12,steps=8)
   sphere(m,(-.315*direction,sy*.135,.97),.019,(1.2,.45,.75),zone=2,seg=12,steps=8)

   # relief curve along cheek separating head and neck

 return m
def project(v):
 return np.stack([(v@RIGHT*62+50)*SCALE, (97-v@UP*62+20)*SCALE,v@CAM],axis=-1)
def raster(m):
 dep=np.full((RH,RW),-1e9,np.float32);normals=np.zeros((RH,RW,3),np.float32);world=np.zeros_like(normals);zones=np.zeros((RH,RW),np.uint8)
 for v,n,z in m.tris:
  face=np.cross(v[1]-v[0],v[2]-v[0])
  if np.dot(face,CAM)<1e-10:continue
  p=project(v);x0=max(0,int(np.floor(p[:,0].min())));x1=min(RW,int(np.ceil(p[:,0].max()))+1);y0=max(0,int(np.floor(p[:,1].min())));y1=min(RH,int(np.ceil(p[:,1].max()))+1)
  if x1<=x0 or y1<=y0:continue
  xs=np.arange(x0,x1,dtype=np.float32)[None,:]+.5;ys=np.arange(y0,y1,dtype=np.float32)[:,None]+.5
  a,b,c=p;den=(b[1]-c[1])*(a[0]-c[0])+(c[0]-b[0])*(a[1]-c[1])
  if abs(den)<1e-10:continue
  A=((b[1]-c[1])*(xs-c[0])+(c[0]-b[0])*(ys-c[1]))/den;B=((c[1]-a[1])*(xs-c[0])+(a[0]-c[0])*(ys-c[1]))/den;C=1-A-B
  dd=A*a[2]+B*b[2]+C*c[2];d=dep[y0:y1,x0:x1];mask=(A>=-1e-5)&(B>=-1e-5)&(C>=-1e-5)&(dd>d)
  if not mask.any():continue
  d[mask]=dd[mask];w=np.stack([A[mask],B[mask],C[mask]],1)
  normals[y0:y1,x0:x1][mask]=w@n;world[y0:y1,x0:x1][mask]=w@v;zones[y0:y1,x0:x1][mask]=z
 mask=dep>-1e8;normals[mask]=unit(normals[mask]);return mask,normals,world,zones
def shadow():
 # Cast shadow softens away from contact. Fixed light direction and screen-plane coordinates.
 yy,xx=np.mgrid[:RH,:RW]/SCALE
 dx=xx-63;dy=yy-124;th=.17
 a=(dx*math.cos(th)+dy*math.sin(th))/26;b=(-dx*math.sin(th)+dy*math.cos(th))/9
 cast=.23*np.exp(-2*(a*a+b*b));c=.48*np.exp(-2*((xx-50)/23)**2-2*((yy-118)/10)**2)
 rgba=np.zeros((RH,RW,4),np.uint8);rgba[:,:,:3]=[19,15,12];rgba[:,:,3]=np.uint8((1-(1-cast)*(1-c))*255);return Image.fromarray(rgba,"RGBA")
def shade(data,mat,side,symbol):
 mask,n,p,zone=data;base,spec,shin,amb=MATS[mat][side];base=np.array(base,dtype=float)/255
 n=n[mask];p=p[mask];z=zone[mask]
 nl=np.maximum(0,n@LIGHT);nv=np.maximum(0,n@CAM);nf=np.maximum(0,n@FILL);nh=np.maximum(0,n@HALF)
 diffuse=amb+(1-amb)*nl+.13*nf
 # Smooth illumination, secondary key fill, material lobe; material-adaptive edge is restrained.
 rim=(1-nv)**2.6;rimStrength=.13 if side=="black" else -.025
 sp=spec*nh**shin
 texture=np.zeros(len(p))
 if mat=="boxwood":texture=.037*np.sin(37*p[:,0]+5*p[:,2]+1.2*np.sin(19*p[:,1]))+.013*np.sin(93*p[:,0]+12*p[:,2])
 if mat=="stone":texture=.025*np.sin(130*p[:,0]+57*p[:,2])*np.cos(119*p[:,1]+71*p[:,2])+.018*np.sin(62*p[:,0]+31*p[:,1]+81*p[:,2])
 if mat=="metal":diffuse+=.18*np.abs(n@np.array([.65,-.61,.44]))
 # Apply smooth alpha-ready lighting in display linear space; warm/cool material-specific spec.
 col=base[None,:]*(diffuse+texture)[:,None]+sp[:,None]*np.array([1,.96,.88])+rim[:,None]*rimStrength
 col[z==1]*=.40;col[z==2]*=.28;col[z==3]*=np.array([.98,.965,.94]);col[z==4]*=.64
 if symbol.upper()=="B":
  taper=np.clip(np.minimum((p[:,2]-1.01)*20,(1.34-p[:,2])*20),0,1)
  groove=np.exp(-((p[:,0]-(p[:,2]-1.19)*.70-.01)/.023)**2)*taper*(p[:,1]<-.07)
  col*=1-.64*groove[:,None]
 col=np.uint8(np.clip(col,0,1)*255)
 rgba=np.zeros((RH,RW,4),np.uint8);rgba[mask,:3]=col;rgba[mask,3]=255
 return Image.alpha_composite(shadow(),Image.fromarray(rgba,"RGBA"))
def render(symbol):
 m=geometry(symbol);data=raster(m);side="white" if symbol.isupper() else "black"
 for mat in MATS:
  im=shade(data,mat,side,symbol);im=im.resize((OUT,406),Image.Resampling.LANCZOS)
  im.save(DEST/f"{mat}-{side}-{symbol.upper()}.png",optimize=True)
 print(symbol,len(m.tris),int(data[0].sum()),flush=True)
 return m
if __name__=="__main__":
 start=time.time()
 symbols=sys.argv[1:] or list("KQRBNPkqrbnp")
 for s in symbols:render(s)
 print("Rendered",len(symbols)*4,"smooth-lit sprites in",round(time.time()-start,1),"s")
