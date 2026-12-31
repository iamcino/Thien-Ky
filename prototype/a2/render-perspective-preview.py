"""Draw the exact CSS/JS projection for review; not a browser screenshot."""
from PIL import Image, ImageDraw, ImageFont
from pathlib import Path
import subprocess,json,math
root=Path(__file__).parent
raw=subprocess.check_output(["node","-e","const P=require('./projection.js');const vm=require('node:vm'),fs=require('node:fs');const S=vm.runInNewContext(fs.readFileSync('sprite-sizes.js','utf8')+';TKSpriteSizes');console.log(JSON.stringify({far:P.FAR,ratios:[P.RATIO(30),P.RATIO(40)],cells:Array.from({length:64},(_,i)=>{let c=i%8,r=i>>3;return {...P.cell(c,r),corners:[P.project(c,r),P.project(c+1,r),P.project(c+1,r+1),P.project(c,r+1)]}}),sizes:S}));"],cwd=root)
data=json.loads(raw)
font='/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf'
f=lambda n:ImageFont.truetype(font,n)
back='RNBQKBNR';rows=[back,'PPPPPPPP','','','','','PPPPPPPP',back]
def render(tilt,width=800):
 ratio=data['ratios'][0 if tilt==30 else 1];height=width*ratio
 x0=60;y0=105
 canvas=Image.new("RGBA",(width+120,round(height)+188),"#202020")
 d=ImageDraw.Draw(canvas);d.text((28,18),f"Thiên Kỳ • 2.5D {tilt}°",font=f(25),fill='#fafafa')
 d.text((28,53),"Cùng góc phép chiếu · tâm đế trùng tâm ô",font=f(15),fill='#ffae42')
 def xy(p):return (round(x0+p['x']*width),round(y0+p['y']*height))
 d.polygon([(x0+width*.035-19,y0-20),(x0+width*.965+19,y0-20),(x0+width+22,y0+height+22),(x0-22,y0+height+22)],fill='#5b3925',outline='#a87f51')
 d.polygon([(x0-22,y0+height+22),(x0+width+22,y0+height+22),(x0+width+22,y0+height+34),(x0-22,y0+height+34)],fill='#342116')
 for i,q in enumerate(data["cells"]):
  r,c=divmod(i,8);poly=[xy(p) for p in q["corners"]]
  base=(217,183,133) if (r+c)%2==0 else (140,104,77)
  xx=min(a[0] for a in poly);yy=min(a[1] for a in poly);ww=max(a[0] for a in poly)-xx+1;hh=max(a[1] for a in poly)-yy+1
  tile=Image.new('RGB',(ww,hh));pix=tile.load()
  for y in range(hh):
   for x in range(ww):
    v=2.7*math.sin(y*.39+1.2*math.sin(x*.075))+1.4*math.sin(y*.83+x*.1)
    pix[x,y]=tuple(max(0,min(255,round(z+v))) for z in base)
  mask=Image.new('L',(ww,hh));ImageDraw.Draw(mask).polygon([(a-xx,b-yy) for a,b in poly],fill=255)
  canvas.paste(tile,(xx,yy),mask)
 # Render the ground shade independently before every piece, using the actual
 # CSS dimensions. Approximate the CSS gradient rather than claim a screenshot.
 base_fraction=dict(K=.53,Q=.48,R=.39,B=.43,N=.45,P=.315)
 for i,q in enumerate(data["cells"]):
  r,c=divmod(i,8)
  if not rows[r]:continue
  k=rows[r][c];base=width*q['center']['scale']/8*data['sizes'][str(tilt)][k]/100*base_fraction[k]
  ww=max(1,round(base*1.72));hh=max(1,round(base*.88*math.cos(math.radians(tilt))));shadow=Image.new('RGBA',(ww,hh));px=shadow.load()
  for yy in range(hh):
   for xx in range(ww):
    radius=math.sqrt(((xx/ww-.39)/.5)**2+((yy/hh-.42)/.5)**2)
    a=int(175*max(0,1-radius/.8)**1.25);px[xx,yy]=(23,17,11,a)
  cx,cy=xy(q['center']);canvas.alpha_composite(shadow,(round(cx-ww*.35),round(cy-hh*.35)))
 # Render sprites separately, back-to-front. Origin is invariant across all meshes/angles.
 for i,q in enumerate(data["cells"]):
  r,c=divmod(i,8)
  if not rows[r]:continue
  k=rows[r][c];s=Image.open(root/'sprites'/f'tilt{tilt}'/f'boxwood-{"black" if r<2 else "white"}-{k}.png').convert("RGBA")
  sw=round(width*q['center']['scale']/8*data['sizes'][str(tilt)][k]/100);sh=round(s.height*sw/s.width);s=s.resize((sw,sh),Image.Resampling.LANCZOS)
  cx,cy=xy(q["center"]);canvas.alpha_composite(s,(round(cx-sw/2),round(cy-sh*.8074648)))
 d=ImageDraw.Draw(canvas)
 for r in range(8):
  q=data["cells"][r*8];x,cy=xy(q["center"]);left=x0+(q["center"]["x"]-q["center"]["scale"]/16)*width
  d.text((round(left-11),cy),str(8-r),font=f(14),fill='#f6e9d2',anchor='mm')
 for c in range(8):d.text((round(x0+(c+.5)/8*width),round(y0+height+11)),chr(97+c),font=f(14),fill='#f6e9d2',anchor='mm')
 d.text((28,round(y0+height+55)),"Dựng từ thông số và sprite thật · không phải screenshot runtime",font=f(13),fill='#aaa')
 canvas.convert("RGB").save(root/f'preview-{tilt}.png')
 return canvas
a=render(30);b=render(40)
