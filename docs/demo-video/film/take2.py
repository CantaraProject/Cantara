"""Second take: the running presentation on every device, controlled from a phone."""
from driver import *
d=Drv(700,600); p=Drv(1850,600,b':78')
# once through the sermon, so that every device has the document, and back to the first verse
d.click(48,190,.2,5); d.click(540,830,.2,1.5); d.click(540,830,.2,1.5); d.click(48,102,.2,1.5); d.click(540,830,.2,.3); d.move(700,600,.2); wait(3)
a=Rec('main2',':77','2880x1720',half=True); b=Rec('proj2',':77','3840x2160','2880,0',half=True); c=Rec('dev2',':78','5600x1720',half=True); t=Rec('team2',':78','2480x1700','5600,0'); wait(5.5)
tap=lambda after:(p.ev('mark',name='tap'),p.click(1935,759,.25,after))
p.move(1935,759,.5); tap(2.6); tap(1.9); tap(2.6)
d.ev('mark',name='sermon'); d.click(48,190,.9,3.4)
tap(3.0); tap(2.6)
# The team view: back to the song with notes, verse by verse from the phone, then on alone.
d.ev('mark',name='back'); d.click(48,102,.6,.1); wait(1.6)
p.ev('mark',name='team'); tap(2.5); tap(2.6)
p.ev('mark',name='alone'); p.click(3672,27,1.2,2.6); p.click(2877,141,1.0,3.8)
s={'main2':a.stop(),'proj2':b.stop(),'dev2':c.stop(),'team2':t.stop()}; json.dump({'start':s,'log':d.log,'dev':p.log},open('cap/take2.json','w'))
print(s,[(e['name'],round(e['t']-s['main2'],2)) for e in d.log+p.log if e['k']=='mark'])
