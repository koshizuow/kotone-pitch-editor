"""Where RMVPE and FCPE disagree on a note's pitch by more than 10 cents, which is nearer Praat's autocorrelation
pitch (a third method, good on a clean solo voice)?   referee.py TAKE.wav RMVPE.npy FCPE.npy"""
import sys
import numpy as np, soundfile, parselmouth
sys.path.insert(0, __file__.rsplit('/tools/', 1)[0])
from pe import analysis
x, r = soundfile.read(sys.argv[1], always_2d=True); A = x.mean(1)
R, F = np.load(sys.argv[2]), np.load(sys.argv[3]); n = len(R)
p = parselmouth.Sound(A, r).to_pitch_ac(time_step=0.01, pitch_floor=75, pitch_ceiling=1200)
P = np.array([p.get_value_at_time(i * .01) or 0 for i in range(n)]); P = np.nan_to_num(P)
mr, mf, mp = (analysis.to_midi(v) for v in (R, F, P))
def med(m, a, b):
    s = m[a + int(.3 * (b - a)):b]; s = s[np.isfinite(s)]
    return np.median(s) if len(s) >= 3 else np.nan
rows = []
for a, b in analysis.segment(mr):
    pr, pf, pp = med(mr, a, b), med(mf, a, b), med(mp, a, b)
    if np.isfinite(pr + pf + pp):
        rows.append((a, b, 100 * (pr - pp), 100 * (pf - pp)))
rows = np.array(rows)
er, ef = np.abs(rows[:, 2]), np.abs(rows[:, 3])
ok = (er < 100) | (ef < 100)                    # Praat itself not an octave off
print(f'{len(rows)} notes with all three; against Praat: RMVPE median {np.median(er[ok]):.1f} c, p95 {np.percentile(er[ok], 95):.1f}; FCPE median {np.median(ef[ok]):.1f} c, p95 {np.percentile(ef[ok], 95):.1f}')
dis = ok & (np.abs(rows[:, 2] - rows[:, 3]) > 10)
print(f'notes where the two differ by over 10 c: {int(dis.sum())}; RMVPE nearer Praat in {int((er[dis] < ef[dis]).sum())}, FCPE nearer in {int((ef[dis] < er[dis]).sum())}')
print(f'  in those: RMVPE off Praat by median {np.median(er[dis]):.1f} c, FCPE by {np.median(ef[dis]):.1f} c')
short = (rows[:, 1] - rows[:, 0]) < 15
print(f'  of those, notes under 150 ms: {int((dis & short).sum())}')
