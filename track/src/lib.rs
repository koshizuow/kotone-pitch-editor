//! Audio to f0 with RMVPE: the front end (resampling to 16 kHz, the log mel spectrogram) and the decoding in Rust,
//! the network through ncnn. Follows RVC's rmvpe.py (MIT), whose weights it uses: 128 mel bands (HTK scale, Slaney
//! normalised) from 30 Hz to 8 kHz of a 1024-point Hann STFT with a 160-sample hop (10 ms), centred with reflected
//! edges; the frames padded with zeros to a multiple of 32; salience over 360 bins of 20 cents decoded as the
//! weighted mean of the 9 bins round the peak, unvoiced where the peak is at or under the threshold.
use rustfft::{num_complex::Complex, FftPlanner};
use std::ffi::{c_char, c_int, c_void, CString};

pub const RATE: u32 = 16000;
pub const HOP: usize = 160;
const N_FFT: usize = 1024;
const N_MELS: usize = 128;
const BINS: usize = 360;
/// the peak salience at or under which a frame is unvoiced (the prototype's value)
pub const THRESHOLD: f32 = 0.03;

extern "C" {
    fn pe_net_load(param: *const c_char, bin: *const c_char, threads: c_int) -> *mut c_void;
    fn pe_net_run(handle: *mut c_void, mel: *const f32, frames: c_int, out: *mut f32) -> c_int;
    fn pe_net_free(handle: *mut c_void);
}

/// `x` at `from` Hz resampled to `to` Hz: a Kaiser-windowed sinc (32 zero crossings each side, beta 12), the cutoff
/// at 0.47 of the lower rate
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return x.to_vec();
    }
    let ratio = from as f64 / to as f64; // input samples per output sample
    let cutoff = 0.94 * (1.0f64).min(1.0 / ratio); // of the input's Nyquist, as a share of the input rate / 2
    let zeros = 32.0;
    let half = zeros / cutoff; // the kernel's half width in input samples
    let beta = 12.0;
    let i0 = |v: f64| -> f64 {
        let (mut s, mut t, mut k) = (1.0, 1.0, 1.0);
        while t > 1e-12 * s {
            t *= (v / 2.0 / k) * (v / 2.0 / k);
            s += t;
            k += 1.0;
        }
        s
    };
    let i0b = i0(beta);
    // the kernel (window times sinc) tabulated at 256 points per input sample, read with linear interpolation (the
    // window's Bessel function per tap took 33 s for a 3.5 minute take)
    const PER: f64 = 256.0;
    let table: Vec<f32> = (0..=(half * PER).ceil() as usize + 1)
        .map(|k| {
            let d = k as f64 / PER;
            let u = d / half;
            if u >= 1.0 {
                return 0.0;
            }
            let w = i0(beta * (1.0 - u * u).sqrt()) / i0b;
            let a = std::f64::consts::PI * d * cutoff;
            ((if a.abs() < 1e-9 { 1.0 } else { a.sin() / a }) * w * cutoff) as f32
        })
        .collect();
    let n = ((x.len() as f64) / ratio).ceil() as usize;
    let mut out = vec![0f32; n];
    // the output shared out over the processor's threads
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get()).clamp(1, 16);
    let per = n.div_ceil(threads).max(1);
    let table = &table;
    std::thread::scope(|sc| {
        for (ci, chunk) in out.chunks_mut(per).enumerate() {
            sc.spawn(move || {
                for (jj, o) in chunk.iter_mut().enumerate() {
                    let c = (ci * per + jj) as f64 * ratio;
                    let (lo, hi) = ((c - half).ceil().max(0.0) as usize, ((c + half).floor() as usize).min(x.len().saturating_sub(1)));
                    let mut acc = 0f32;
                    for i in lo..=hi {
                        let p = (i as f64 - c).abs() * PER;
                        let k = p as usize;
                        let f = (p - k as f64) as f32;
                        acc += x[i] * (table[k] + (table[k + 1] - table[k]) * f);
                    }
                    *o = acc;
                }
            });
        }
    });
    out
}

fn hz_to_mel(f: f64) -> f64 {
    2595.0 * (1.0 + f / 700.0).log10()
}

fn mel_to_hz(m: f64) -> f64 {
    700.0 * (10f64.powf(m / 2595.0) - 1.0)
}

/// the mel filters (N_MELS rows of N_FFT / 2 + 1): triangles on the HTK mel scale, each scaled by 2 / its width in Hz
fn mel_basis() -> Vec<Vec<f32>> {
    let (fmin, fmax) = (30.0, 8000.0);
    let pts: Vec<f64> = (0..N_MELS + 2).map(|i| mel_to_hz(hz_to_mel(fmin) + (hz_to_mel(fmax) - hz_to_mel(fmin)) * i as f64 / (N_MELS + 1) as f64)).collect();
    let freqs: Vec<f64> = (0..=N_FFT / 2).map(|k| k as f64 * RATE as f64 / N_FFT as f64).collect();
    (0..N_MELS)
        .map(|m| {
            let (lo, mid, hi) = (pts[m], pts[m + 1], pts[m + 2]);
            let norm = 2.0 / (hi - lo);
            freqs.iter().map(|&f| (((f - lo) / (mid - lo)).min((hi - f) / (hi - mid)).max(0.0) * norm) as f32).collect()
        })
        .collect()
}

/// The log mel spectrogram of 16 kHz audio: N_MELS rows of `frames` values (row after row), and the frame count
pub fn log_mel(y: &[f32]) -> (Vec<f32>, usize) {
    let frames = 1 + y.len() / HOP;
    let pad = N_FFT / 2;
    // reflected edges (without repeating the end sample), as torch.stft(center=True)
    let at = |i: isize| -> f32 {
        let n = y.len() as isize;
        let j = if i < 0 { -i } else if i >= n { 2 * (n - 1) - i } else { i };
        y[j.clamp(0, n - 1) as usize]
    };
    let window: Vec<f32> = (0..N_FFT).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / N_FFT as f64).cos()) as f32).collect();
    let fft = FftPlanner::<f32>::new().plan_fft_forward(N_FFT);
    let basis = mel_basis();
    let mut out = vec![0f32; N_MELS * frames];
    let mut buf = vec![Complex::new(0f32, 0f32); N_FFT];
    let mut mag = vec![0f32; N_FFT / 2 + 1];
    for t in 0..frames {
        let start = (t * HOP) as isize - pad as isize;
        for (i, b) in buf.iter_mut().enumerate() {
            *b = Complex::new(at(start + i as isize) * window[i], 0.0);
        }
        fft.process(&mut buf);
        for (k, m) in mag.iter_mut().enumerate() {
            *m = buf[k].norm();
        }
        for (m, row) in basis.iter().enumerate() {
            let e: f32 = row.iter().zip(&mag).map(|(a, b)| a * b).sum();
            out[m * frames + t] = e.max(1e-5).ln();
        }
    }
    (out, frames)
}

/// Salience (frames rows of 360) to f0 in Hz (0 unvoiced)
pub fn decode(salience: &[f32], frames: usize, threshold: f32) -> Vec<f64> {
    (0..frames)
        .map(|t| {
            let row = &salience[t * BINS..(t + 1) * BINS];
            let (mut c, mut peak) = (0usize, f32::MIN);
            for (i, &v) in row.iter().enumerate() {
                if v > peak {
                    peak = v;
                    c = i;
                }
            }
            if peak <= threshold {
                return 0.0;
            }
            let (mut num, mut den) = (0f64, 0f64);
            for i in c.saturating_sub(4)..(c + 5).min(BINS) {
                num += row[i] as f64 * (20.0 * i as f64 + 1997.3794084376191);
                den += row[i] as f64;
            }
            10.0 * 2f64.powf(num / den / 1200.0)
        })
        .collect()
}

/// The network, loaded once
pub struct Tracker {
    net: *mut c_void,
}

// the net is only read while running (ncnn extractors are per call)
unsafe impl Send for Tracker {}

impl Tracker {
    /// `dir` holds rmvpe.ncnn.param and rmvpe.ncnn.bin
    pub fn load(dir: &std::path::Path, threads: usize) -> Result<Tracker, String> {
        let c = |name: &str| CString::new(dir.join(name).to_string_lossy().as_bytes()).unwrap();
        let (p, b) = (c("rmvpe.ncnn.param"), c("rmvpe.ncnn.bin"));
        let net = unsafe { pe_net_load(p.as_ptr(), b.as_ptr(), threads as c_int) };
        if net.is_null() { Err(format!("{}: rmvpe.ncnn.param / .bin could not be loaded", dir.display())) } else { Ok(Tracker { net }) }
    }

    /// f0 (Hz, 0 unvoiced) per 10 ms of mono audio at `rate`
    pub fn f0(&self, x: &[f32], rate: u32) -> Result<Vec<f64>, String> {
        let t = std::time::Instant::now();
        let y = resample(x, rate, RATE);
        let t_res = t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        let (mel, frames) = log_mel(&y);
        if std::env::var_os("PE_TIMING").is_some() {
            eprintln!("resample {t_res:.2} s, mel {:.2} s", t.elapsed().as_secs_f64());
        }
        // the network halves the frames five times: padded with zeros (in the log mel, as the original) to a multiple of 32
        let padded = 32 * ((frames - 1) / 32 + 1);
        let mut m = vec![0f32; N_MELS * padded];
        for r in 0..N_MELS {
            m[r * padded..r * padded + frames].copy_from_slice(&mel[r * frames..(r + 1) * frames]);
        }
        let mut sal = vec![0f32; padded * BINS];
        let rc = unsafe { pe_net_run(self.net, m.as_ptr(), padded as c_int, sal.as_mut_ptr()) };
        if rc != 0 {
            return Err(format!("the network failed ({rc})"));
        }
        Ok(decode(&sal, frames, THRESHOLD))
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        unsafe { pe_net_free(self.net) }
    }
}
