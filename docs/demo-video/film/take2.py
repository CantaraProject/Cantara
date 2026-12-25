"""Second take: the running presentation on every device, controlled from a phone."""
from driver import *
d=Drv(700,600); p=Drv(1850,600,b':78')
# once through the sermon, so that every device has the document, and back to the first verse
d.click(48,190,.2,5); d.click(540,830,.2,1.5); d.click(540,830,.2,1.5); d.click(48,102,.2,1.5); d.click(540,830,.2,.3); d.move(700,600,.2); wait(3)
a=Rec('main2',':77','2880x1720',half=True); b=Rec('proj2',':77','3840x2160','2880,0',half=True); c=Rec('dev2',':78','5600x1720',half=True); wait(5.5)
tap=lambda after:(p.ev('mark',name='tap'),p.click(1935,759,.25,after))
p.move(1935,759,.5); tap(2.6); tap(1.9); tap(2.6)
d.ev('mark',name='sermon'); d.click(48,190,.9,3.4)
tap(3.0); tap(4.5)
s={'main2':a.stop(),'proj2':b.stop(),'dev2':c.stop()}; json.dump({'start':s,'log':d.log,'dev':p.log},open('cap/take2.json','w'))
print(s,[(e['name'],round(e['t']-s['main2'],2)) for e in d.log+p.log if e['k']=='mark'])
