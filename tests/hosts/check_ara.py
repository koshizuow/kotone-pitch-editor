#!/usr/bin/env python3
"""check_ara.py TAKE.wav RENDER.wav [EXPECTED.f32]: the render of reaper_ara.lua (or reaper_ara_edited.lua) must be
the take (or EXPECTED, the edited take as make_state.rs renders it), sample for sample, where the two items play
(1.5-5.5 s from 0.7 s into the take; 6-8 s from its start) and silence elsewhere. Needs numpy."""
import sys
import wave

import numpy as np


def read(path):
    with wave.open(path) as w:
        n, ch, width, rate = w.getnframes(), w.getnchannels(), w.getsampwidth(), w.getframerate()
        raw = np.frombuffer(w.readframes(n), np.uint8)
    if width == 3:
        b = raw.reshape(-1, 3).astype(np.int32)
        x = (b[:, 0] | (b[:, 1] << 8) | (b[:, 2] << 16)) << 8 >> 8
        x = x / 8388608.0
    elif width == 2:
        x = raw.view("<i2") / 32768.0
    else:
        raise SystemExit(f"{path}: {width * 8}-bit not read here")
    return x.reshape(-1, ch), rate


take, rate = read(sys.argv[1])
out, rate2 = read(sys.argv[2])
assert rate == rate2, (rate, rate2)
take = take.mean(axis=1)
if len(sys.argv) > 3:
    take = np.fromfile(sys.argv[3], "<f4").astype(np.float64)
expected = np.zeros(len(out))
for at, offset, length in [(1.5, 0.7, 4.0), (6.0, 0.0, 2.0)]:
    a, o, n = round(at * rate), round(offset * rate), round(length * rate)
    expected[a:a + n] = take[o:o + n][: max(0, len(out) - a)]
worst = max(np.abs(out[:, c] - expected).max() for c in range(out.shape[1]))
print(f"{len(out)} samples x {out.shape[1]}, largest difference {worst:.3g}")
# (the WAV is 24-bit: half a step of it is 6e-8)
sys.exit(0 if worst < 1e-6 else 1)
