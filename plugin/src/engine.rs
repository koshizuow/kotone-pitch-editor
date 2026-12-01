//! What runs on the audio thread, kept apart from the plug-in API so it can be tested as it is: the take captured
//! from the track by song position while armed and the host plays; the render played in its place over the captured
//! stretch; elsewhere the track as it comes; a cue tone over everything. Nothing here allocates or waits: the other
//! threads' buffers are taken with try_lock (when busy, the last ones are used for this block).
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

/// The take as captured: one buffer indexed by the song's sample, and the written stretch lo..hi
pub struct Capture {
    pub buf: Vec<f32>,
    pub lo: usize,
    pub hi: usize,
}

/// What plays in place of the track: from song sample `at`, these samples (the render, or the take while none)
pub struct Playback {
    pub at: usize,
    pub samples: Arc<Vec<f32>>,
}

/// Between the audio thread and the rest
#[derive(Default)]
pub struct Shared {
    /// recording the track into `capture` while the host plays
    pub armed: AtomicBool,
    pub capture: Mutex<Option<Capture>>,
    pub playback: Mutex<Option<Arc<Playback>>>,
    /// a cue to sound from its start (replaces the last)
    pub cue: Mutex<Option<Arc<Vec<f32>>>>,
    /// the host's transport as last seen: playing, and the song sample (-1: unknown)
    pub playing: AtomicBool,
    pub position: AtomicI64,
}

/// The audio thread's own state
pub struct Engine {
    pub shared: Arc<Shared>,
    playback: Option<Arc<Playback>>,
    cue: Option<(Arc<Vec<f32>>, usize)>,
}

impl Engine {
    pub fn new(shared: Arc<Shared>) -> Engine {
        Engine { shared, playback: None, cue: None }
    }

    /// One block: `ins` and `outs` the channels (the same count; mono or stereo), `at` the song sample at the block's
    /// start while the host plays (None when stopped)
    pub fn process(&mut self, ins: &[&[f32]], outs: &mut [&mut [f32]], at: Option<usize>) {
        let n = outs.first().map_or(0, |o| o.len());
        let s = &self.shared;
        s.playing.store(at.is_some(), Ordering::Relaxed);
        if let Some(a) = at {
            s.position.store(a as i64, Ordering::Relaxed);
        }
        if let Ok(mut p) = s.playback.try_lock() {
            // (a new render: taken here, dropped there, never freed on this thread unless it was the last holder,
            // which the other side avoids by keeping its own copy)
            if let Some(new) = p.take() {
                self.playback = Some(new);
            }
        }
        if let Ok(mut c) = s.cue.try_lock() {
            if let Some(new) = c.take() {
                self.cue = Some((new, 0));
            }
        }
        let armed = s.armed.load(Ordering::Relaxed);
        for (k, out) in outs.iter_mut().enumerate() {
            let inp = ins.get(k).or(ins.first());
            match inp {
                Some(i) => out.copy_from_slice(&i[..n]),
                None => out.fill(0.0),
            }
        }
        match at {
            Some(a) if armed => {
                if let Ok(mut c) = s.capture.try_lock() {
                    if let Some(c) = c.as_mut() {
                        let end = (a + n).min(c.buf.len());
                        if end > a {
                            let k = 1.0 / ins.len().max(1) as f32;
                            for (j, v) in c.buf[a..end].iter_mut().enumerate() {
                                *v = ins.iter().map(|ch| ch[j]).sum::<f32>() * k;
                            }
                            if c.hi <= c.lo {
                                (c.lo, c.hi) = (a, end);
                            } else {
                                (c.lo, c.hi) = (c.lo.min(a), c.hi.max(end));
                            }
                        }
                    }
                }
            }
            Some(a) => {
                if let Some(p) = &self.playback {
                    let (lo, hi) = (p.at, p.at + p.samples.len());
                    for j in 0..n {
                        let t = a + j;
                        if t >= lo && t < hi {
                            let v = p.samples[t - lo];
                            for out in outs.iter_mut() {
                                out[j] = v;
                            }
                        }
                    }
                }
            }
            None => {}
        }
        if let Some((cue, pos)) = &mut self.cue {
            for j in 0..n {
                let Some(v) = cue.get(*pos) else { break };
                for out in outs.iter_mut() {
                    out[j] += v;
                }
                *pos += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(e: &mut Engine, input: &[f32], at: Option<usize>) -> Vec<f32> {
        let mut out = vec![9.0; input.len()];
        e.process(&[input], &mut [&mut out[..]], at);
        out
    }

    #[test]
    fn captured_then_replaced() {
        let shared = Arc::new(Shared::default());
        let mut e = Engine::new(shared.clone());
        let block: Vec<f32> = (0..64).map(|i| i as f32).collect();
        // not armed: the track as it is, nothing kept
        assert_eq!(run(&mut e, &block, Some(1000)), block);
        // armed with a buffer, playing from 1000: kept at the song's place, heard as it is meanwhile
        *shared.capture.lock().unwrap() = Some(Capture { buf: vec![0.0; 4096], lo: 0, hi: 0 });
        shared.armed.store(true, Ordering::Relaxed);
        assert_eq!(run(&mut e, &block, Some(1000)), block);
        assert_eq!(run(&mut e, &block, Some(1064)), block);
        // stopped: nothing kept
        run(&mut e, &[5.0; 64], None);
        {
            let c = shared.capture.lock().unwrap();
            let c = c.as_ref().unwrap();
            assert_eq!((c.lo, c.hi), (1000, 1128));
            assert_eq!(c.buf[1000..1064], block[..]);
            assert_eq!(c.buf[1064..1128], block[..]);
            assert_eq!(c.buf[999], 0.0);
        }
        // the end of the buffer: kept up to it
        run(&mut e, &block, Some(4090));
        assert_eq!(shared.capture.lock().unwrap().as_ref().unwrap().hi, 4096);
        // disarmed, a render over 1000..1128: played there in place of the track, the track around it
        shared.armed.store(false, Ordering::Relaxed);
        *shared.playback.lock().unwrap() = Some(Arc::new(Playback { at: 1000, samples: Arc::new(vec![-1.0; 128]) }));
        let out = run(&mut e, &block, Some(960));
        assert_eq!(out[..40], block[..40]);
        assert!(out[40..].iter().all(|v| *v == -1.0));
        let out = run(&mut e, &block, Some(1100));
        assert!(out[..28].iter().all(|v| *v == -1.0) && out[28..] == block[28..]);
        // stopped: the track (no render where the host is not playing)
        assert_eq!(run(&mut e, &block, None), block);
        assert_eq!(shared.position.load(Ordering::Relaxed), 1100);
    }

    #[test]
    fn stereo_summed_and_the_cue_over_it() {
        let shared = Arc::new(Shared::default());
        let mut e = Engine::new(shared.clone());
        *shared.capture.lock().unwrap() = Some(Capture { buf: vec![0.0; 100], lo: 0, hi: 0 });
        shared.armed.store(true, Ordering::Relaxed);
        let (l, r) = (vec![1.0f32; 10], vec![0.0f32; 10]);
        let (mut ol, mut or) = (vec![0.0; 10], vec![0.0; 10]);
        e.process(&[&l, &r], &mut [&mut ol, &mut or], Some(0));
        assert_eq!(shared.capture.lock().unwrap().as_ref().unwrap().buf[..10], [0.5; 10]);
        assert_eq!((ol[0], or[0]), (1.0, 0.0), "each channel as it came");
        // a cue: added to both channels from its start, across blocks, then gone
        *shared.cue.lock().unwrap() = Some(Arc::new(vec![0.25; 15]));
        e.process(&[&l, &r], &mut [&mut ol, &mut or], None);
        assert!(ol.iter().all(|v| *v == 1.25) && or.iter().all(|v| *v == 0.25));
        e.process(&[&l, &r], &mut [&mut ol, &mut or], None);
        assert!(ol[..5].iter().all(|v| *v == 1.25) && ol[5..].iter().all(|v| *v == 1.0));
    }
}
