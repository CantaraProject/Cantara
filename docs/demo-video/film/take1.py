"""First take: choose the songs and the sermon, share, pick a design, start.

The coordinates are those of the 1440x860 window. If the interface moves, they
have to move with it. Keep the pauses: the timeline in film.html counts on them.
"""
from driver import *
d=Drv(760,560); d.focus(d.windows()[-1][0]); wait(.3)
r=Rec('main1',':77','2880x1720'); q=Rec('proj1',':77','3840x2160','2880,0'); wait(1.6)
mark=lambda n:d.ev('mark',name=n)
mark('songs'); d.click(180,191,.9,.7); d.click(170,491,.7,.65); d.click(170,141,.7,.9)
mark('notes'); d.click(610,93,.7,1.0); d.click(1200,645,.8,.7); d.move(1030,704,.3); d.click(1030,729,.2,.25); d.move(1180,690,.3); wait(.65)
mark('pdf'); d.click(25,241,1.1,.8); d.click(160,91,.5,.8); d.click(600,255,.7,6)
mark('share'); d.click(1088,86,.8,.6); d.click(1100,558,.7,.6); d.move(1200,440,.3); d.wheel(8); wait(.4)
d.click(1000,394,.5,1.5); mark('team'); d.click(1000,738,.6,1.3); d.click(1000,556,.5,1.1); mark('server'); d.click(1243,406,.7,2.6)
mark('design'); d.move(1200,300,.4); d.wheel(-12,.03); wait(.3); d.click(1084,177,.6,.8); d.move(1030,216,.3); d.click(1030,241,.25,1.2)
mark('start'); d.move(1284,824,.9); wait(.25); d.click(after=.01); mark('started'); P=project(d); mark('projected'); wait(3.2)
d.focus(d.windows()[0][0]); mark('next'); d.click(540,830,.6,3)
if P is None: r.stop(); q.stop(); sys.exit('No projection window opened: look at cap/main1.mkv, a click missed its target.')
s={'main1':r.stop(),'proj1':q.stop()}; json.dump({'start':s,'log':d.log},open('cap/take1.json','w')); print(s,[ (e['name'],round(e['t']-s['main1'],2)) for e in d.log if e['k']=='mark'])
