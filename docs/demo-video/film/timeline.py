"""Turns the logs of both takes into `timeline.json`: pointer, clicks, and what the cut depends on."""
import json, os
import numpy as np
from PIL import Image
a, b = json.load(open('cap/take1.json')), json.load(open('cap/take2.json'))
S1, S2, S3 = a['start']['main1'], b['start']['main2'], b['start']['dev2']

def track(log, s):
    m = [[round(e['t'] - s, 3), e['x'], e['y']] for e in log if e['k'] == 'm']
    return m[::2] + m[-1:]

def clicks(log, s):
    return [[round(e['t'] - s, 3), e['x'], e['y']] for e in log if e['k'] == 'click']

c1 = clicks(a['log'], S1)
mark = {e['name']: e['t'] for e in a['log'] if e['k'] == 'mark'}

# The first page of the PDF takes a moment to appear, and the preview is black
# until then. That moment is cut. What it is shorter or longer than last time is
# made up for in the still pause behind it, so the film always has the same length.
pdf = [c for c in c1 if c[0] < mark['share'] - S1][-1][0]
def preview(i):
    im = Image.open(f'frames/main1/{i:05d}.jpg').convert('L').crop((2000, 480, 2820, 920))
    return np.asarray(im.resize((8, 8)), float).mean()
first = round((pdf + .16) * 30)
settled = preview(round((pdf + 5) * 30))
ready = next(i for i in range(first, first + 150) if all(abs(preview(i + k) - settled) < 3 for k in range(4)))
cut1 = [round(pdf + .16, 3), round((ready + 1) / 30, 3)]
rest = 3.4 - (cut1[1] - cut1[0])
if rest < 0:
    raise SystemExit(f'The PDF preview took {cut1[1] - cut1[0]:.1f} s to appear. Record again on a calmer machine.')
cuts = [cut1, [round(cut1[1] + 2.4, 3), round(cut1[1] + 2.4 + rest, 3)]]

json.dump({
    'm1': track(a['log'], S1), 'c1': c1,
    'm2': track(b['log'], S2), 'c2': clicks(b['log'], S2),
    'm3': track(b['dev'], S3), 'c3': clicks(b['dev'], S3),
    'cuts': cuts,
    # the projection, from the moment the title slide has settled on the projector
    'proj': round(mark['started'] - a['start']['proj1'] + 1.45, 3),
    'frames': {d: len(os.listdir('frames/' + d)) for d in ('main1', 'proj1', 'main2', 'proj2', 'dev2', 'team2')},
}, open('timeline.json', 'w'))
print('cuts', cuts)
