# A dawn landscape, drawn from scratch: sky gradient, sun glow, layered ridges, mist.
import sys
import numpy as np
from PIL import Image, ImageFilter
W,H=2560,1440
rng=np.random.default_rng(7)
y=np.linspace(0,1,H)[:,None]; x=np.linspace(0,1,W)[None,:]
stops=[(0,(14,22,48)),(.28,(38,44,86)),(.48,(108,74,112)),(.62,(206,122,96)),(.72,(240,168,116)),(1,(244,190,150))]
sky=np.zeros((H,W,3))
for c in range(3):
    sky[...,c]=np.interp(y[:,0],[s[0] for s in stops],[s[1][c] for s in stops])[:,None]
sx,sy=.70,.66
d=np.sqrt(((x-sx)*W/H)**2+(y-sy)**2)
glow=np.exp(-(d/.30)**2)[...,None]*np.array([58,30,14])+np.exp(-(d/.07)**2)[...,None]*np.array([50,48,62])
img=sky+glow
# stars
st=np.zeros((H,W)); n=260
yy=(rng.random(n)**1.8*H*.38).astype(int); xx=rng.integers(0,W,n); st[yy,xx]=rng.random(n)*255
st=np.array(Image.fromarray(st.astype('uint8')).filter(ImageFilter.GaussianBlur(1.1)),float)*5
img+=np.clip(st,0,150)[...,None]*(1-y[...,None]*2.2).clip(0,1)
def ridge(base,amp,seed,rough):
    r=np.random.default_rng(seed); h=np.zeros(W); t=np.arange(W)/W
    for k in range(1,9):
        f=1.3*2**(k*.85); h+=np.sin(2*np.pi*(f*t+r.random()))*amp*(rough**k)
    return (base+h)*H
layers=[(.70,.05,1,.62,(150,96,112)),(.76,.05,5,.62,(104,70,98)),(.83,.05,9,.6,(62,50,82)),(.91,.05,13,.58,(28,28,54))]
Y=np.arange(H)[:,None]
for b,a,s,ro,col in layers:
    r=ridge(b,a,s,ro)[None,:]
    m=np.clip(Y-r+.5,0,1)[...,None]
    depth=np.clip((Y-r)/(H*.13),0,1)[...,None]
    c=np.array(col)*(1-depth)+(np.array(col)*.55+np.array([225,160,130])*.30)*depth if b<.9 else np.array(col)*np.ones((1,1,1))*(1-.45*depth)
    img=img*(1-m)+c*m
img+=rng.normal(0,1.3,img.shape)   # dither against banding
Image.fromarray(np.clip(img,0,255).astype('uint8')).save(sys.argv[1],quality=93)
