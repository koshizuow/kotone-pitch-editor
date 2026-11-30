"""The Rust renderer (pe-render) on a real take, measured with RMVPE, next to the prototype (Praat PSOLA):
  moved notes moved by their shift within 10 c (median over the note's middle), a neighbour within 5 c,
  outside the reported ranges the render is the take sample for sample, with no edits it is the take.
Usage: check_rust_render.py TAKE.wav F0.f64 OUTDIR"""
import sys, json, subprocess, os
import numpy as np, soundfile
sys.path.insert(0, __file__.rsplit('/tests/', 1)[0])
from pe import analysis, render
take, f0p, out = sys.argv[1:4]
BIN = __file__.rsplit('/tests/', 1)[0] + '/target/release/pe-render'
x, rate = soundfile.read(take, always_2d=True); A = x.mean(1)
def run(edits, name):
    json.dump(edits, open(f'{out}/{name}.json', 'w'))
    r = json.loads(subprocess.run([BIN, take, f0p, f'{out}/{name}.json', f'{out}/{name}.wav'], capture_output=True, text=True, check=True).stdout)
    y, _ = soundfile.read(f'{out}/{name}.wav'); return r, y
r0, y0 = run([], 'rust_none')
ok = bool(np.array_equal(y0, A.astype(np.float32))); print('no edits: the take' if ok else 'no edits: NOT the take')
edits = [{'t': 63.2, 'shift': 100.0}, {'t': 112.0, 'shift': -50.0}, {'t': 163.7, 'shift': 200.0}, {'t': 25.6, 'shift': -100.0}]
r, y = run(edits, 'rust_edit')
print(f"rust render {r['render_s']:.2f} s; changed", [(round(a / rate, 2), round(b / rate, 2)) for a, b in r['changed']])
f0 = np.fromfile(f0p, '<f8'); m0 = analysis.to_midi(f0)
m1 = analysis.to_midi(analysis.pitch_hz(y.astype(np.float64), rate))
# the prototype with the same notes
notes = [{'id': i, 'a': a, 'b': b, 'pitch': analysis.note_pitch(m0, a, b), 'shift': 0.0, 'mod': 1.0, 'drift': 1.0, 'gain': 0.0} for i, (a, b) in enumerate(analysis.segment(m0))]
for e in r['edited']:
    next(n for n in notes if n['a'] == e['a'])['shift'] = e['shift']
P = render.Renderer(A, rate, m0); P.render(notes)
soundfile.write(f'{out}/praat_edit.wav', P.B, rate, subtype='FLOAT')
m2 = analysis.to_midi(analysis.pitch_hz(P.B, rate))
def mid(m, a, b):
    return np.nanmedian(m[a + int(.3 * (b - a)):b - int(.1 * (b - a))])
for e in r['edited']:
    a, b = e['a'], e['b']
    dr, dp = 100 * (mid(m1, a, b) - mid(m0, a, b)), 100 * (mid(m2, a, b) - mid(m0, a, b))
    good = abs(dr - e['shift']) <= 10; ok &= good
    print(f"note {a / 100:.2f}-{b / 100:.2f} s shift {e['shift']:+.0f} c: rust {dr:+.1f} c, praat {dp:+.1f} c {'ok' if good else 'FAIL'}")
    i = next(k for k, n in enumerate(notes) if n['a'] == a)
    for nb in (notes[i - 1], notes[i + 1]):
        if (nb['b'] - nb['a']) >= 15 and not nb['shift']:
            d = 100 * (mid(m1, nb['a'], nb['b']) - mid(m0, nb['a'], nb['b'])); good = abs(d) <= 5; ok &= good
            print(f"   neighbour {nb['a'] / 100:.2f}-{nb['b'] / 100:.2f} s: rust {d:+.1f} c {'ok' if good else 'FAIL'}")
mask = np.ones(len(A), bool)
for a, b in r['changed']: mask[a:b] = False
same = bool(np.array_equal(y[mask], A.astype(np.float32)[mask])); ok &= same
print('outside the changed ranges: the take sample for sample' if same else 'outside the changed ranges: CHANGED')
print('PASS' if ok else 'FAIL'); sys.exit(0 if ok else 1)
