"""Drives the app under the private X server with a smooth pointer, and logs it."""
import ctypes as C, time, json, math, os, sys
X=C.CDLL('libX11.so.6'); T=C.CDLL('libXtst.so.6')
X.XOpenDisplay.restype=C.c_void_p; X.XOpenDisplay.argtypes=[C.c_char_p]
for f in ('XFlush','XSync','XDefaultRootWindow','XStringToKeysym','XKeysymToKeycode','XSetInputFocus'): pass
X.XDefaultRootWindow.argtypes=[C.c_void_p]; X.XDefaultRootWindow.restype=C.c_ulong
X.XFlush.argtypes=[C.c_void_p]; X.XStringToKeysym.argtypes=[C.c_char_p]; X.XStringToKeysym.restype=C.c_ulong
X.XKeysymToKeycode.argtypes=[C.c_void_p,C.c_ulong]; X.XKeysymToKeycode.restype=C.c_ubyte
X.XSetInputFocus.argtypes=[C.c_void_p,C.c_ulong,C.c_int,C.c_ulong]
X.XQueryTree.argtypes=[C.c_void_p,C.c_ulong,C.POINTER(C.c_ulong),C.POINTER(C.c_ulong),C.POINTER(C.POINTER(C.c_ulong)),C.POINTER(C.c_uint)]
class WA(C.Structure): _fields_=[('x',C.c_int),('y',C.c_int),('w',C.c_int),('h',C.c_int),('rest',C.c_byte*200)]
X.XGetWindowAttributes.argtypes=[C.c_void_p,C.c_ulong,C.POINTER(WA)]
T.XTestFakeMotionEvent.argtypes=[C.c_void_p,C.c_int,C.c_int,C.c_int,C.c_ulong]
T.XTestFakeButtonEvent.argtypes=[C.c_void_p,C.c_uint,C.c_int,C.c_ulong]
T.XTestFakeKeyEvent.argtypes=[C.c_void_p,C.c_uint,C.c_int,C.c_ulong]
class Drv:
    S=2  # logical -> physical
    def __init__(s,x=720,y=430,disp=None):
        s.d=X.XOpenDisplay(disp); s.root=X.XDefaultRootWindow(s.d); s.x,s.y=x,y; s.log=[]; s._mv(x,y)
    def ev(s,k,**a): s.log.append(dict(t=time.time(),k=k,x=round(s.x,2),y=round(s.y,2),**a))
    def _mv(s,x,y): s.x,s.y=x,y; T.XTestFakeMotionEvent(s.d,-1,round(x*s.S),round(y*s.S),0); X.XFlush(s.d); s.ev('m')
    def move(s,x,y,dur=None):
        x0,y0=s.x,s.y; dist=math.hypot(x-x0,y-y0); dur=dur or min(1.1,.35+dist/1300); t0=time.time()
        while True:
            u=min(1,(time.time()-t0)/dur); e=u*u*u*(u*(6*u-15)+10); b=math.sin(math.pi*e)*min(26,dist*.05)
            nx,ny=(-(y-y0)/dist,(x-x0)/dist) if dist>1 else (0,0)
            s._mv(x0+(x-x0)*e+nx*b,y0+(y-y0)*e+ny*b)
            if u>=1: break
            time.sleep(1/120)
    def click(s,x=None,y=None,dur=None,after=.5):
        if x is not None: s.move(x,y,dur); time.sleep(.12)
        s.ev('click'); T.XTestFakeButtonEvent(s.d,1,1,0); X.XFlush(s.d); time.sleep(.07); T.XTestFakeButtonEvent(s.d,1,0,0); X.XFlush(s.d); time.sleep(after)
    def wheel(s,n,gap=.05):
        b=5 if n>0 else 4
        for _ in range(abs(n)): T.XTestFakeButtonEvent(s.d,b,1,0); T.XTestFakeButtonEvent(s.d,b,0,0); X.XFlush(s.d); time.sleep(gap)
    def key(s,name):
        k=X.XKeysymToKeycode(s.d,X.XStringToKeysym(name.encode())); T.XTestFakeKeyEvent(s.d,k,1,0); T.XTestFakeKeyEvent(s.d,k,0,0); X.XFlush(s.d); s.ev('key',key=name)
    def type(s,text,gap=.09):
        for c in text: s.key({' ':'space'}.get(c,c)); time.sleep(gap)
    def windows(s):
        r=C.c_ulong();p=C.c_ulong();ch=C.POINTER(C.c_ulong)();n=C.c_uint(); X.XQueryTree(s.d,s.root,C.byref(r),C.byref(p),C.byref(ch),C.byref(n)); o=[]
        for i in range(n.value):
            a=WA(); X.XGetWindowAttributes(s.d,ch[i],C.byref(a))
            if a.w>50: o.append((ch[i],a.x,a.y,a.w,a.h))
        return o
    def focus(s,w): X.XSetInputFocus(s.d,w,1,0); X.XFlush(s.d)
    def save(s,f): json.dump(s.log,open(f,'w'))
def wait(t): time.sleep(t)
X.XMoveResizeWindow.argtypes=[C.c_void_p,C.c_ulong,C.c_int,C.c_int,C.c_uint,C.c_uint]
def project(d,timeout=6):
    """Puts the projection window on the second screen, as a window manager would."""
    t=time.time()
    while time.time()-t<timeout:
        w=d.windows()
        if len(w)>1 and w[-1][1]==0:
            X.XMoveResizeWindow(d.d,w[-1][0],2880,0,3840,2160); X.XFlush(d.d); return w[-1][0]
        time.sleep(.01)

import subprocess,re
class Rec:
    """One screen region, recorded; .start is the wall clock of the first frame."""
    def __init__(s,name,disp,size,off='0,0',fps=30,half=False):
        s.name=name; s.log=open(f'cap/{name}.log','w')
        s.p=subprocess.Popen(['ffmpeg','-hide_banner','-y','-thread_queue_size','64','-f','x11grab','-draw_mouse','0','-framerate',str(fps),'-video_size',size,'-i',f'{disp}+{off}',*(['-vf','scale=iw/2:ih/2:flags=area'] if half else []),'-c:v','libx264','-preset','ultrafast','-crf','8','-pix_fmt','yuv444p','-threads','4',f'cap/{name}.mkv'],stdin=subprocess.PIPE,stderr=s.log)
    def stop(s): s.p.stdin.write(b'q'); s.p.stdin.flush(); s.p.wait(); m=re.search(r'start: ([0-9.]+)',open(f'cap/{s.name}.log').read()); s.start=float(m.group(1)); return s.start
