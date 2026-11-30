"""Golden data for the Rust core from the Python prototype: the take's pitch track, the notes found, and for a fixed
set of edits the offset curve (cents per frame) and the gain curve (linear, over a sample range).
Usage: export_golden.py PROJECT_DIR OUT.json   (PROJECT_DIR: a pe.server project with f0.npy)"""
import sys, json
import numpy as np
sys.path.insert(0, __file__.rsplit('/tests/', 1)[0])
from pe import analysis, render

f0 = np.load(sys.argv[1] + '/f0.npy'); midi = analysis.to_midi(f0)
notes = [{'id': i, 'a': a, 'b': b, 'pitch': analysis.note_pitch(midi, a, b), 'shift': 0.0, 'mod': 1.0, 'drift': 1.0, 'gain': 0.0}
         for i, (a, b) in enumerate(analysis.segment(midi))]
edits = {40: {'shift': 100.0}, 41: {'shift': -35.5, 'mod': 0.0}, 120: {'mod': 2.0, 'drift': 0.5}, 200: {'drift': 0.0, 'gain': -6.0},
         201: {'gain': 3.0}, 300: {'shift': 250.0, 'mod': 1.5, 'drift': 1.5, 'gain': 1.5}}
for i, e in edits.items():
    notes[i].update(e)
off = render.offsets(notes, len(f0), midi)
rate = 48000
r = render.Renderer(np.zeros(len(f0) * 480), rate, midi)
r.gains = {n['id']: (int(n['a'] * .01 * rate), int(n['b'] * .01 * rate), n['gain']) for n in notes if n['gain']}
g0 = int(notes[200]['a'] * .01 * rate) - 2000; g1 = int(notes[201]['b'] * .01 * rate) + 2000
gain = r._gain(g0, g1)
json.dump({'f0': [float(v) for v in f0], 'notes': [[n['a'], n['b'], n['pitch']] for n in notes],
           'edits': {str(k): v for k, v in edits.items()}, 'offsets': [float(v) for v in off],
           'rate': rate, 'gain_range': [g0, g1], 'gain': [float(v) for v in gain[::16]], 'gain_step': 16,
           'drift_win': render.DRIFT_WIN}, open(sys.argv[2], 'w'))
print(len(notes), 'notes', len(f0), 'frames', 'nonzero offsets', int(np.count_nonzero(off)))
