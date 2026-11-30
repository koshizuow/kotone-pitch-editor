"""compare_f0.py RUST.f64 PYTHON_f0.npy: the Rust tracker's f0 against the prototype's (RMVPE in PyTorch after
librosa's resampler). Pass: voicing agrees on 99.5 % of the frames, and where both are voiced the difference is
under 1 cent at the median and under 10 cents at the 99th percentile."""
import sys, numpy as np
a = np.fromfile(sys.argv[1], '<f8'); b = np.load(sys.argv[2])
n = min(len(a), len(b)); print('frames', len(a), len(b))
a, b = a[:n], b[:n]; va, vb = a > 0, b > 0; both = va & vb
c = np.abs(1200 * np.log2(a[both] / b[both]))
agree = (va == vb).mean()
print(f'voicing agree {agree:.4f} (rust only {int((va & ~vb).sum())}, python only {int((~va & vb).sum())}); cents: median {np.median(c):.3f}, p99 {np.percentile(c, 99):.2f}, max {c.max():.1f}, over 10 c: {int((c > 10).sum())} frames')
ok = abs(len(np.fromfile(sys.argv[1], "<f8")) - len(np.load(sys.argv[2]))) <= 1 and agree >= .995 and np.median(c) < 1 and np.percentile(c, 99) < 10
print('PASS' if ok else 'FAIL'); sys.exit(0 if ok else 1)
