"""Note gain on a real take: one note +3 dB, another -6 dB (a third note moved +100 c as well, so gain and pitch
meet). Over each gained note's middle the level changed by its gain within 0.1 dB; outside the gained notes (and
their 10 ms ramps) and the pitch-edited stretch the render is the take, sample for sample; back to 0 dB restores it.
Usage: check_gain.py TAKE.wav"""
import sys
import numpy as np, soundfile
sys.path.insert(0, __file__.rsplit('/tests/', 1)[0])
from pe import analysis, render

x, rate = soundfile.read(sys.argv[1], always_2d=True); A = x.mean(1)
f0, notes = analysis.analyze(A, rate)
long = [n for n in notes if (n['b'] - n['a']) * .01 > .4 and 60 * 100 < n['a'] < 150 * 100]
up, down, moved = long[5], long[12], long[6]
up['gain'], down['gain'], moved['shift'] = 3.0, -6.0, 100.0
r = render.Renderer(A, rate, analysis.to_midi(f0)); changed = r.render(notes)
ok = True
for n in (up, down):
    a, b = int((n['a'] + .2 * (n['b'] - n['a'])) * .01 * rate), int((n['b'] - .2 * (n['b'] - n['a'])) * .01 * rate)
    d = 20 * np.log10(np.sqrt(np.mean(r.B[a:b] ** 2) / np.mean(r.P[a:b] ** 2)))
    good = abs(d - n['gain']) <= .1; ok &= good
    print(f"note {n['id']} gain {n['gain']:+.1f} dB: measured {d:+.2f} dB {'ok' if good else 'FAIL'}")
mask = np.zeros(len(A), bool)
for n in (up, down):
    mask[int(n['a'] * .01 * rate):int(n['b'] * .01 * rate)] = True
for a, b in [sp for v in r.spliced.values() for sp in v]:
    mask[a:b] = True
same = np.array_equal(r.B[~mask], A[~mask]); ok &= same
print('outside the edits: the take sample for sample' if same else 'outside the edits: CHANGED')
print('ranges reported', [(round(a / rate, 2), round(b / rate, 2)) for a, b in changed])
up['gain'] = down['gain'] = 0.0; moved['shift'] = 0.0
r.render(notes); back = np.array_equal(r.B, A); ok &= back
print('back to 0: take restored exactly' if back else 'back to 0: NOT restored')
print('PASS' if ok else 'FAIL'); sys.exit(0 if ok else 1)
