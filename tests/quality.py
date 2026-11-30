"""Two objective looks at the edited notes, Rust PSOLA next to the prototype (Praat) and the take:
  HNR (Praat's harmonicity, dB): how clean the voice is (roughness and noise lower it)
  envelope: the difference (dB, RMS over 200 Hz-8 kHz) between the note's spectral envelope (cepstrally smoothed)
            and the take's: the formants kept
Usage: quality.py TAKE.wav OUTDIR  (after check_rust_render.py: OUTDIR has rust_edit.wav, praat_edit.wav, rust_edit.json)"""
import sys, json
import numpy as np, soundfile, parselmouth
take, out = sys.argv[1:3]
A, rate = soundfile.read(take, always_2d=True); A = A.mean(1)
R, _ = soundfile.read(f'{out}/rust_edit.wav'); P, _ = soundfile.read(f'{out}/praat_edit.wav')
edits = json.load(open(f'{out}/rust_edit.json'))
def hnr(x):
    h = parselmouth.Sound(x, rate).to_harmonicity_cc(0.01, 75, 0.1, 4.5).values[0]; h = h[h > -100]; return float(np.median(h))
def env(x):
    n = 4096; fr = [x[i:i + n] * np.hanning(n) for i in range(0, len(x) - n, n // 4)]
    S = np.log(np.mean([np.abs(np.fft.rfft(f)) ** 2 for f in fr], 0) + 1e-12)
    c = np.fft.irfft(S); c[60:-60] = 0                       # keep the slow part of the log spectrum (the envelope)
    return np.fft.rfft(c).real * 10 / np.log(10)
f = np.fft.rfftfreq(4096, 1 / rate); band = (f > 200) & (f < 8000)
for e in edits:
    # the note round t: half a second centred there, inside the note for these edits
    a, b = int((e['t'] - .2) * rate), int((e['t'] + .2) * rate)
    ea = env(A[a:b]); row = []
    for name, y in (('take', A), ('rust', R), ('praat', P)):
        d = env(y[a:b]) - ea
        row.append(f"{name} HNR {hnr(y[a:b]):5.1f} dB" + ('' if name == 'take' else f", envelope {np.sqrt(np.mean(d[band] ** 2)):.2f} dB"))
    print(f"t {e['t']:6.1f} s shift {e['shift']:+5.0f} c | " + ' | '.join(row))
