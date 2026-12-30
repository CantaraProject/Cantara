"""The music of the film: python3 music.py <sound font> <out.wav> <beats per minute>

The tune is "New Britain" (1829), known as "Amazing Grace", and in the public
domain. The arrangement was written for this film. The sounds come from the
sound font TimGM6mb by Tim Brechbill (GPL-2, Debian package timgm6mb-soundfont).
"""
import ctypes as C, numpy as np, wave, random, sys
random.seed(4); L=C.CDLL('libfluidsynth.so.3'); SR=48000
for f in ('new_fluid_settings','new_fluid_synth'): getattr(L,f).restype=C.c_void_p
L.new_fluid_synth.argtypes=[C.c_void_p]; L.fluid_settings_setnum.argtypes=[C.c_void_p,C.c_char_p,C.c_double]; L.fluid_settings_setint.argtypes=[C.c_void_p,C.c_char_p,C.c_int]
s=L.new_fluid_settings()
for k,v in {'synth.sample-rate':SR,'synth.gain':.55,'synth.reverb.room-size':.82,'synth.reverb.level':.75,'synth.reverb.damp':.35,'synth.reverb.width':1.0}.items(): L.fluid_settings_setnum(s,k.encode(),float(v))
y=L.new_fluid_synth(s); v=C.c_void_p
L.fluid_synth_sfload.argtypes=[v,C.c_char_p,C.c_int]; sf=L.fluid_synth_sfload(y,sys.argv[1].encode(),1); assert sf>=0
L.fluid_synth_noteon.argtypes=[v,C.c_int,C.c_int,C.c_int]; L.fluid_synth_noteoff.argtypes=[v,C.c_int,C.c_int]; L.fluid_synth_cc.argtypes=[v,C.c_int,C.c_int,C.c_int]; L.fluid_synth_program_change.argtypes=[v,C.c_int,C.c_int]
L.fluid_synth_write_float.argtypes=[v,C.c_int,v,C.c_int,C.c_int,v,C.c_int,C.c_int]
P,ST,HP,CE=0,1,2,3
for ch,pr,vol,pan,rev in ((P,0,104,60,70),(ST,48,62,64,100),(HP,46,70,84,95),(CE,42,74,48,90)):
    L.fluid_synth_program_change(y,ch,pr); L.fluid_synth_cc(y,ch,7,vol); L.fluid_synth_cc(y,ch,10,pan); L.fluid_synth_cc(y,ch,91,rev)
BPM=float(sys.argv[3]) if len(sys.argv)>3 else 84; B=60/BPM; ev=[]
def n(ch,p,t,d,vel): t=t*B+random.uniform(-.008,.012); ev.append((max(0,t),1,ch,p,int(vel+random.uniform(-4,4)))); ev.append((t+d*B,0,ch,p,0))
F,Bb,Dm,Cc,C7,Fc,F7,Gm=[41,60,65,69],[46,58,62,65],[38,57,62,65],[36,55,60,64],[36,58,60,64],[36,57,60,65],[45,60,63,65],[43,58,62,67]
H=[F,F,Bb,F,F,Dm,Cc,C7,F,F7,Bb,F,Dm,C7,F,F]
f,a,g,d,c,cc=65,69,67,62,60,72
M=[(-1,c,1)]
bars=[[(0,f,2),(2,a,.5),(2.5,f,.5)],[(0,a,2),(2,g,1)],[(0,f,2),(2,d,1)],[(0,c,2),(2,c,1)],[(0,f,2),(2,a,.5),(2.5,f,.5)],[(0,a,2),(2,g,1)],[(0,cc,5)],[(2,a,1)],
      [(0,cc,2),(2,a,.5),(2.5,f,.5)],[(0,a,2),(2,g,1)],[(0,f,2),(2,d,1)],[(0,c,2),(2,c,1)],[(0,f,2),(2,a,.5),(2.5,f,.5)],[(0,a,2),(2,g,1)],[(0,f,5)],[]]
for i,b in enumerate(bars): M+=[(i*3+o,p,l) for o,p,l in b]
def arp(t,h,vel,ch=P):
    n(ch,h[0],t,2.9,vel+4)
    for k,p in enumerate((h[1],h[2],h[3],h[2],h[1])): n(ch,p,t+.5+k*.5,1.4,vel-6+(k==2)*4)
t=0
for h in (F,Bb,F,C7): arp(t,h,50); [n(ST,p,t,3.05,44) for p in h[1:]]; t+=3
for o,p in ((0,77),(1,81),(2,84)): n(HP,p,o,2,46)
v1=t
for i,h in enumerate(H): arp(v1+3*i,h,48); [n(ST,p,v1+3*i,3.1,40+i) for p in h[1:]]
for o,p,l in M: n(P,p+12,v1+o,l*.98,78)
# four bars of harp and strings between the verses
for i,h in enumerate((F,Bb,F,C7)):
    b=v1+48+3*i; arp(b,h,50); [n(ST,p,b,3.05,46) for p in h[1:]]
    for k,p in enumerate((h[1]+12,h[2]+12,h[3]+12)): n(HP,p,b+k,2,46)
v2=v1+60
for i,h in enumerate(H):
    arp(v2+3*i,h,56); [n(ST,p,v2+3*i,3.1,62) for p in h[1:]]; n(CE,h[0]+(12 if h[0]<41 else 0),v2+3*i,3.0,66)
    for k,p in enumerate((h[1]+12,h[2]+12,h[3]+12)): n(HP,p,v2+3*i+k,1.6,44)
for o,p,l in M: n(P,p+12,v2+o,l*.98,88); n(P,p,v2+o,l*.98,62); n(ST,p+12,v2+o,l,66)
e=v2+48
for i,h in enumerate((Bb,F)): arp(e+3*i,h,48-i*6); [n(ST,p,e+3*i,3.1+3*i,46) for p in h[1:]]
for k,p in enumerate((65,69,72,77,81,84)): n(HP,p,e+3+k*.33,6,52)
n(P,29+12,e+6,6,48); n(P,77,e+6,6,50); n(P,72,e+6,6,44)
end=(e+6)*B+5.5; ev.sort(key=lambda x:(x[0],x[1])); out=[];pos=0
def render(k):
    if k<=0: return
    a_=np.zeros(k,np.float32);b_=np.zeros(k,np.float32); L.fluid_synth_write_float(y,k,a_.ctypes.data,0,1,b_.ctypes.data,0,1); out.append(np.stack([a_,b_],1))
for T,on,ch,p,ve in ev:
    k=int(T*SR)-pos; render(k); pos+=max(0,k)
    (L.fluid_synth_noteon(y,ch,p,ve) if on else L.fluid_synth_noteoff(y,ch,p))
render(int(end*SR)-pos); x=np.concatenate(out); x/=np.abs(x).max()/.8
fd=int(3.5*SR); x[-fd:]*=np.cos(np.linspace(0,np.pi/2,fd))[:,None]**1.5
w=wave.open(sys.argv[2],'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(SR); w.writeframes((x*32767).astype('<i2').tobytes()); print('length',len(x)/SR,'verse1',v1*B,'verse2',v2*B,'end',e*B)
