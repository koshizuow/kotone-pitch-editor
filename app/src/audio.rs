//! Playback through the system's default output (cpal). The stream runs all the time; the window hands it a buffer
//! (the take or the render, mono at the take's rate) and a start, and reads back where it is. The playhead comes from
//! the samples actually handed to the device, so it follows the sound. Swapping the buffer (a new render, or the
//! take for the render) keeps the place, so playback goes on without a jump.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::sync::{Arc, Mutex};

struct Shared {
    /// what plays, mono at `rate`
    buf: Arc<Vec<f32>>,
    rate: f64,
    /// the place in `buf` (samples, fractional: the device may run at another rate)
    pos: f64,
    playing: bool,
    /// a cue (auditioning a pitch) at the device's rate, mixed over whatever plays, and how far it has gone
    cue: Arc<Vec<f32>>,
    cue_at: usize,
}

pub struct Player {
    shared: Arc<Mutex<Shared>>,
    _stream: cpal::Stream,
    /// the device's own rate (the buffer is read at rate / device_rate samples per output frame)
    pub device_rate: u32,
    pub device_name: String,
}

impl Player {
    pub fn new() -> Result<Player, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("沒有音訊輸出裝置")?;
        let name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "default".into());
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let shared = Arc::new(Mutex::new(Shared { buf: Arc::new(Vec::new()), rate: 48000.0, pos: 0.0, playing: false, cue: Arc::new(Vec::new()), cue_at: 0 }));
        let device_rate = config.sample_rate();
        let stream = match config.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, config.into(), shared.clone()),
            SampleFormat::I16 => build::<i16>(&device, config.into(), shared.clone()),
            SampleFormat::I32 => build::<i32>(&device, config.into(), shared.clone()),
            SampleFormat::U16 => build::<u16>(&device, config.into(), shared.clone()),
            f => return Err(format!("不支援的輸出格式 {f:?}")),
        }?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Player { shared, _stream: stream, device_rate, device_name: name })
    }

    /// play `buf` (mono at `rate`) from `from` seconds
    pub fn play(&self, buf: Arc<Vec<f32>>, rate: u32, from: f64) {
        let mut s = self.shared.lock().unwrap();
        s.pos = (from * rate as f64).clamp(0.0, buf.len() as f64);
        (s.buf, s.rate, s.playing) = (buf, rate as f64, true);
    }

    /// another buffer at the same place (a new render, or the take for the render)
    pub fn swap(&self, buf: Arc<Vec<f32>>) {
        self.shared.lock().unwrap().buf = buf;
    }

    pub fn stop(&self) {
        self.shared.lock().unwrap().playing = false;
    }

    /// a short tone at this pitch (MIDI), over the playback if any; a new one cuts the last
    pub fn cue(&self, midi: f64) {
        let t = tone(midi, self.device_rate as f64);
        let mut s = self.shared.lock().unwrap();
        (s.cue, s.cue_at) = (Arc::new(t), 0);
    }

    /// (playing, seconds)
    pub fn state(&self) -> (bool, f64) {
        let s = self.shared.lock().unwrap();
        (s.playing, s.pos / s.rate)
    }
}

fn build<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: cpal::StreamConfig, shared: Arc<Mutex<Shared>>) -> Result<cpal::Stream, String> {
    let (channels, out_rate) = (config.channels as usize, config.sample_rate as f64);
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                // never wait for the window: if it holds the lock this moment, a block of silence
                let Ok(mut s) = shared.try_lock() else {
                    data.iter_mut().for_each(|v| *v = T::from_sample(0.0));
                    return;
                };
                let block = next_block(&mut s, out_rate, data.len() / channels);
                for (frame, v) in data.chunks_mut(channels).zip(block) {
                    let v = T::from_sample(v);
                    frame.iter_mut().for_each(|o| *o = v);
                }
            },
            |e| eprintln!("audio: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

/// the next `frames` output samples at `out_rate`, read from the buffer at its own rate (linear between samples),
/// with the cue over it
fn next_block(s: &mut Shared, out_rate: f64, frames: usize) -> Vec<f32> {
    let step = s.rate / out_rate;
    (0..frames)
        .map(|_| {
            let mut v = 0.0;
            if s.playing {
                let i = s.pos.floor() as usize;
                if i + 1 >= s.buf.len() {
                    s.playing = false;
                } else {
                    let f = (s.pos - i as f64) as f32;
                    s.pos += step;
                    v = s.buf[i] + (s.buf[i + 1] - s.buf[i]) * f;
                }
            }
            if let Some(c) = s.cue.get(s.cue_at) {
                v += c;
                s.cue_at += 1;
            }
            v
        })
        .collect()
}

/// the cue: 0.35 s of a soft tone (a few harmonics, falling off), a 5 ms rise, an exponential fall, the last 20 ms
/// faded to nothing; peak about -14 dBFS
pub fn tone(midi: f64, rate: f64) -> Vec<f32> {
    let hz = 440.0 * 2f64.powf((midi - 69.0) / 12.0);
    let n = (0.35 * rate) as usize;
    let (rise, fall) = (0.005 * rate, 0.02 * rate);
    (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            let ph = 2.0 * std::f64::consts::PI * hz * t;
            let v = ph.sin() + 0.35 * (2.0 * ph).sin() + 0.12 * (3.0 * ph).sin();
            let env = (i as f64 / rise).min(1.0) * (-t * 6.0).exp() * ((n - i) as f64 / fall).min(1.0);
            (0.2 * v / 1.47 * env) as f32
        })
        .collect()
}

// T::from_sample needs Sample in scope for some formats
#[allow(dead_code)]
fn _uses(_: impl Sample) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buffer_read_at_the_devices_rate() {
        let buf: Vec<f32> = (0..48000).map(|i| i as f32).collect();
        let mut s = Shared { buf: Arc::new(buf), rate: 48000.0, pos: 4800.0, playing: true, cue: Arc::new(Vec::new()), cue_at: 0 };
        // the same rate: the samples as they are, the place in step
        assert_eq!(next_block(&mut s, 48000.0, 4), vec![4800.0, 4801.0, 4802.0, 4803.0]);
        assert_eq!(s.pos / s.rate, 4804.0 / 48000.0);
        // a 44.1 kHz take on a 48 kHz device: 0.91875 of a sample per output sample, between samples linear
        s.rate = 44100.0;
        s.pos = 100.0;
        let v = next_block(&mut s, 48000.0, 3);
        assert!((v[1] - 100.91875).abs() < 1e-3 && (v[2] - 101.8375).abs() < 1e-3, "{v:?}");
        // a new buffer at the same place goes on from there
        s.buf = Arc::new(vec![7.0; 48000]);
        assert_eq!(next_block(&mut s, 48000.0, 1), vec![7.0]);
        // at the end: silence and stopped
        s.pos = 47999.5;
        let v = next_block(&mut s, 48000.0, 3);
        assert!(!s.playing && v == vec![0.0, 0.0, 0.0]);
    }

    #[test]
    fn the_cue_over_the_playback() {
        let t = tone(69.0, 48000.0);
        assert_eq!(t.len(), 16800);
        // A4: the zero crossings going up 1/440 s apart
        let ups: Vec<usize> = (1..t.len()).filter(|&i| t[i - 1] < 0.0 && t[i] >= 0.0).collect();
        let period = (ups[ups.len() - 1] - ups[0]) as f64 / (ups.len() - 1) as f64;
        assert!((period - 48000.0 / 440.0).abs() < 0.05, "{period}");
        let peak = t.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.1 && peak < 0.25 && t[0] == 0.0 && t[t.len() - 1].abs() < 1e-3, "{peak}");
        // stopped: the cue alone; playing: added to the buffer; after it, the buffer alone
        let mut s = Shared { buf: Arc::new(vec![0.5; 48000]), rate: 48000.0, pos: 0.0, playing: false, cue: Arc::new(t.clone()), cue_at: 0 };
        let v = next_block(&mut s, 48000.0, 100);
        assert_eq!(v[..], t[..100]);
        s.playing = true;
        let v = next_block(&mut s, 48000.0, 100);
        assert!((0..100).all(|i| (v[i] - 0.5 - t[100 + i]).abs() < 1e-6));
        s.cue_at = t.len();
        assert_eq!(next_block(&mut s, 48000.0, 2), vec![0.5, 0.5]);
    }

    /// the real output device, playing a buffer of silence (nothing to hear): the place moves with the clock.
    /// PE_AUDIO_TEST=1 to run it (it needs a sound device).
    #[test]
    fn the_device_keeps_time() {
        if std::env::var_os("PE_AUDIO_TEST").is_none() {
            return;
        }
        let p = Player::new().expect("an output device");
        p.play(Arc::new(vec![0.0; 48000 * 10]), 48000, 1.0);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let (t0, (_, a)) = (std::time::Instant::now(), p.state());
        std::thread::sleep(std::time::Duration::from_millis(2000));
        let (playing, b) = p.state();
        let wall = t0.elapsed().as_secs_f64();
        eprintln!("device {} at {} Hz: played {:.3} s in {:.3} s of clock", p.device_name, p.device_rate, b - a, wall);
        assert!(playing && a > 1.0 && ((b - a) - wall).abs() < 0.05, "the playhead drifts: {:.3} s against {:.3} s", b - a, wall);
        p.stop();
        assert!(!p.state().0);
    }
}
