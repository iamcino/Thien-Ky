"""Compose only actual Chromium captures from material-browser-evidence."""
from pathlib import Path
from PIL import Image,ImageDraw,ImageFont
root=Path(__file__).parent/'evidence-v11'/'materials'
fontroot=Path('/usr/share/fonts/truetype/dejavu')
titlefont=ImageFont.truetype(str(fontroot/'DejaVuSans-Bold.ttf'),22)
labelfont=ImageFont.truetype(str(fontroot/'DejaVuSans.ttf'),17)
im=Image.new('RGB',(1320,1120),'#202020');d=ImageDraw.Draw(im)
d.text((20,10),'Thiên Kỳ / Celestial Chess — 12 material combinations · Actual Chromium capture',font=titlefont,fill='#efefef')
for ri,board in enumerate(('wood','marble','slate')):
 for ci,piece in enumerate(('boxwood','porcelain','metal','stone')):
  a=Image.open(root/f'{board}-{piece}.png').convert('RGB');a.thumbnail((310,325),Image.Resampling.LANCZOS)
  x=ci*330+10+(310-a.width)//2;y=45+ri*354
  im.paste(a,(x,y));d.text((ci*330+25,y+328),board.title()+' / '+piece.title(),font=labelfont,fill='#efefef')
im.save(root.parent/'material-browser-contact-v11.jpg',quality=92)
