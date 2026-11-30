"""Modulation and drift on a real take: two notes with clear vibrato, one flattened (mod 0), one doubled (mod 2),
and one note's drift taken out (drift 0). Measured with RMVPE on the render: the fast movement's size (std of the
pitch round its 350 ms moving average, over the note's middle) and the drift's (std of that average).
  mod 0: under 40 % of the take's        mod 2: 160-240 %         drift 0: under 50 %
Usage: check_mod.py TAKE.wav"""
import sys
import numpy as np, soundfile
sys.path.insert(0, __file__.rsplit('/tests/', 1)[0])
from pe import analysis, render

x, rate = soundfile.read(sys.argv[1], always_2d=True); A = x.mean(1)
f0, notes = analysis.analyze(A, rate); midi = analysis.to_midi(f0)
def parts(m, n):
    a, b = n['a'] + int(.2 * (n['b'] - n['a'])), n['b'] - int(.1 * (n['b'] - n['a']))
    d, mo = render.split(m, dict(n, a=a, b=b))
    return float(np.std(mo[mo != 0])) * 100, float(np.std(d[d != 0])) * 100
# typical vibrato (20-80 c of fast movement); the biggest ones are glides and scoops, not vibrato
cands = sorted([n for n in notes if (n['b'] - n['a']) * .01 > .6 and 20 < parts(midi, n)[0] < 80], key=lambda n: -parts(midi, n)[0])
flat, more = cands[0], cands[1]
steady = sorted([n for n in notes if (n['b'] - n['a']) * .01 > .6 and n not in (flat, more)], key=lambda n: -parts(midi, n)[1])[0]
flat['mod'], more['mod'], steady['drift'] = 0.0, 2.0, 0.0
r = render.Renderer(A, rate, midi); r.render(notes)
m2 = analysis.to_midi(analysis.pitch_hz(r.B, rate))
ok = True
for n, what, idx, lo, hi in ((flat, 'mod 0', 0, 0, .4), (more, 'mod 2', 0, 1.6, 2.4), (steady, 'drift 0', 1, 0, .5)):
    before, after = parts(midi, n)[idx], parts(m2, n)[idx]
    ratio = after / max(before, 1e-9); good = lo <= ratio <= hi; ok &= good
    print(f"note {n['id']} {n['a'] / 100:.2f}-{n['b'] / 100:.2f} s {what}: {before:.1f} c -> {after:.1f} c ({ratio * 100:.0f} %) {'ok' if good else 'FAIL'}")
print('PASS' if ok else 'FAIL'); sys.exit(0 if ok else 1)
