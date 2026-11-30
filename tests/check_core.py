"""Core check on a real take: analysis, then one note moved +100 c and one -50 c.
  - with no shifts the render is the take, sample for sample
  - the moved notes' measured pitch (RMVPE on the render) moved by the shift, within 10 c (median over the note's
    middle); the notes next to them within 5 c of where they were
  - outside the spliced stretches the render is the take, sample for sample
Usage: check_core.py TAKE.wav [OUT_DIR]"""
import sys, json, time
import numpy as np, soundfile
sys.path.insert(0, __file__.rsplit('/tests/', 1)[0])
from pe import analysis, render

path = sys.argv[1]; out = sys.argv[2] if len(sys.argv) > 2 else '.'
x, rate = soundfile.read(path, always_2d=True); A = x.mean(1)
t = time.time(); f0, notes = analysis.analyze(A, rate); ta = time.time() - t
print(f'{len(A) / rate:.1f} s at {rate} Hz: {len(notes)} notes, analysis {ta:.1f} s')
r = render.Renderer(A, rate)
assert r.render(notes) == [] and np.array_equal(r.B, A), 'no shift must leave the take as it is'
# two clear notes (long, steady) in the middle of the song
long = [n for n in notes if (n['b'] - n['a']) * .01 > .4 and 60 * 100 < n['a'] < 150 * 100]
up, down = long[3], long[10]
up['shift'], down['shift'] = 100.0, -50.0
t = time.time(); changed = r.render(notes); tr = time.time() - t
print(f'render {tr:.2f} s, ranges changed: {[(round(a / rate, 2), round(b / rate, 2)) for a, b in changed]}')
soundfile.write(f'{out}/check_render.wav', r.B, rate, subtype='PCM_24')
g = analysis.pitch_hz(r.B, rate)
m0, m1 = analysis.to_midi(f0), analysis.to_midi(g)
def mid(m, n):
    a, b = n['a'], n['b']; s = m[a + int(.3 * (b - a)):b - int(.1 * (b - a))]; return np.nanmedian(s)
ok = True
for n in notes:
    near = abs(n['id'] - up['id']) == 1 or abs(n['id'] - down['id']) == 1
    if n is up or n is down or (near and (n['b'] - n['a']) * .01 >= .15):   # shorter notes: too few frames to measure
        d = 100 * (mid(m1, n) - mid(m0, n))
        want = n['shift']; tol = 10 if want else 5
        good = abs(d - want) <= tol
        ok &= good
        print(f"note {n['id']:4d} {n['a'] / 100:7.2f}-{n['b'] / 100:7.2f} s shift {want:+6.1f} c: measured {d:+6.1f} c {'ok' if good else 'FAIL'}")
diff = np.abs(r.B - A) > 0
idx = np.nonzero(diff)[0]
spans = []
for i in idx:
    if spans and i - spans[-1][1] < rate * .05:
        spans[-1][1] = i
    else:
        spans.append([i, i])
print('PSOLA period coverage of the moved notes:', {k: v for k, v in r.coverage.items()})
print('changed samples only in', [(round(a / rate, 2), round(b / rate, 2)) for a, b in spans])
for a, b in spans:
    inside = any(n['shift'] and n['a'] * .01 - .25 <= a / rate and b / rate <= n['b'] * .01 + .25 for n in notes)
    ok &= inside
json.dump({'notes': len(notes), 'analysis_s': round(ta, 1), 'render_s': round(tr, 2)}, open(f'{out}/check_core.json', 'w'))
up['shift'] = down['shift'] = 0.0
back = r.render(notes)
exact = np.array_equal(r.B, A)
print('back to no shift: take restored exactly' if exact else 'back to no shift: NOT the take', '| ranges reported', [(round(a / rate, 2), round(b / rate, 2)) for a, b in back])
ok &= exact and all(b - a < rate * 1.5 for a, b in back)
print('PASS' if ok else 'FAIL'); sys.exit(0 if ok else 1)
