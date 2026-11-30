"""FCPE (torchfcpe's bundled model, MIT) against RMVPE on a take: voicing, cents, the notes pe.analysis cuts from each,
and the time on the CPU.   compare_fcpe.py TAKE.wav RMVPE_f0.npy OUT_f0.npy"""
import sys, time
import numpy as np, torch, soundfile, librosa
sys.path.insert(0, __file__.rsplit('/tools/', 1)[0])
from pe import analysis
from torchfcpe import spawn_bundled_infer_model

x, r = soundfile.read(sys.argv[1], always_2d=True); A = x.mean(1).astype(np.float32)
ref = np.load(sys.argv[2]); n = len(ref)
y = librosa.resample(A, orig_sr=r, target_sr=16000)
out = {}
for dev in ('cpu', 'cuda'):
    m = spawn_bundled_infer_model(device=dev)
    params = sum(p.numel() for p in m.parameters())
    torch.set_num_threads(4)
    for _ in range(2):
        t = time.time()
        f = m.infer(torch.from_numpy(y)[None, :, None].to(dev), sr=16000, decoder_mode='local_argmax', threshold=0.006,
                    f0_min=40, f0_max=1200, interp_uv=False, output_interp_target_length=n)
        dt = time.time() - t
    out[dev] = f.squeeze().cpu().numpy().astype(np.float64)
    print(f'{dev}: {dt:.2f} s for {len(A) / r:.1f} s of audio; parameters {params / 1e6:.1f} M')
f = out['cpu']; np.save(sys.argv[3], f)
va, vb = f > 0, ref > 0; both = va & vb
c = np.abs(1200 * np.log2(f[both] / ref[both]))
print(f'voicing agree {np.mean(va == vb):.4f} (fcpe only {int((va & ~vb).sum())} frames, rmvpe only {int((~va & vb).sum())})')
print(f'cents where both voiced: median {np.median(c):.2f}, p90 {np.percentile(c, 90):.1f}, p99 {np.percentile(c, 99):.1f}; over 50 c {np.mean(c > 50) * 100:.2f} %, octave slips {np.mean(np.abs(c - 1200) < 100) * 100:.3f} %')
ma, mb = analysis.to_midi(f), analysis.to_midi(ref)
na, nb = analysis.segment(ma), analysis.segment(mb)
# notes matched when they overlap by more than half of the longer one
def match(p, qs):
    for q in qs:
        ov = min(p[1], q[1]) - max(p[0], q[0])
        if ov > .5 * max(p[1] - p[0], q[1] - q[0]): return q
both_n = [(p, match(p, na)) for p in nb]; hit = [(p, q) for p, q in both_n if q]
dp = np.array([100 * (analysis.note_pitch(ma, *q) - analysis.note_pitch(mb, *p)) for p, q in hit])
print(f'notes: rmvpe {len(nb)}, fcpe {len(na)}; rmvpe notes with a matching fcpe note {len(hit)} ({len(hit) / len(nb) * 100:.1f} %); their pitch differs: median {np.median(np.abs(dp)):.1f} c, p95 {np.percentile(np.abs(dp), 95):.1f} c, over 10 c: {int((np.abs(dp) > 10).sum())}')
edges = np.array([abs(p[0] - q[0]) + abs(p[1] - q[1]) for p, q in hit]) * 10
print(f'matched notes: start+end differ by median {np.median(edges):.0f} ms, p95 {np.percentile(edges, 95):.0f} ms')
