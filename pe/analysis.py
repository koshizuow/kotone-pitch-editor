"""Audio -> pitch track -> notes.

pitch: RMVPE (RVC's MIT weights), 10 ms frames, Hz (0 where unvoiced), on the GPU when there is one.
notes: each voiced run cut where the pitch moves to another semitone and stays there (MIN_HOLD), as Melodyne,
VariAudio and Flex Pitch segment; a note's pitch is the median of its steadier part. Chromatic, no key: nothing is
judged right or wrong here, the person decides."""
import os, sys
import numpy as np
from scipy.ndimage import median_filter

HOP = .01                 # s per frame
MIN_HOLD = .06            # s a new semitone must last to start a note (shorter: a glide or an ornament)
MIN_NOTE = .05            # s; shorter notes are merged into the one before
EXTERNAL = os.environ.get('PE_EXTERNAL', 'external')  # the folder with rvc_stub/ and rvc_rmvpe.py
RMVPE_WEIGHTS = os.environ.get('PE_RMVPE', 'rmvpe.pt')


def pitch_hz(x, rate):
    """RMVPE f0 (Hz, 0 unvoiced) per 10 ms of mono float audio `x` at `rate`"""
    import librosa, torch
    sys.path[:0] = [EXTERNAL + '/rvc_stub', EXTERNAL]
    from rvc_rmvpe import RMVPE
    m = RMVPE(RMVPE_WEIGHTS, is_half=False, device='cuda' if torch.cuda.is_available() else 'cpu')
    y = librosa.resample(x.astype(np.float32), orig_sr=rate, target_sr=16000)
    f = m.infer_from_audio(y, thred=0.03)
    n = int(np.ceil(len(x) / rate / HOP))
    return np.pad(f, (0, max(0, n - len(f))))[:n].astype(np.float64)


def to_midi(f):
    out = np.full(len(f), np.nan)
    v = f > 0
    out[v] = 69 + 12 * np.log2(f[v] / 440.0)
    return out


def segment(midi):
    """[(start frame, end frame)] of notes in a MIDI track (nan unvoiced)"""
    q = np.where(np.isfinite(midi), np.round(np.nan_to_num(midi)), -1).astype(int)
    q = median_filter(q, 5)
    hold, out, i, n = int(MIN_HOLD / HOP), [], 0, len(q)
    while i < n:
        if q[i] < 0:
            i += 1
            continue
        j = i
        while j < n and q[j] >= 0:
            j += 1
        a, cur, k = i, q[i], i
        while k < j:
            if q[k] != cur:
                m = k
                while m < j and q[m] == q[k]:
                    m += 1
                if m - k >= hold:
                    out.append([a, k]); a, cur = k, q[k]
                k = m
            else:
                k += 1
        out.append([a, j])
        i = j
    merged = []
    for a, b in out:                                      # too short: joined to the note before when they touch
        if merged and (b - a) * HOP < MIN_NOTE and merged[-1][1] == a:
            merged[-1][1] = b
        else:
            merged.append([a, b])
    return [(a, b) for a, b in merged if (b - a) * HOP >= MIN_NOTE]


def note_pitch(midi, a, b):
    """a note's pitch (MIDI, fractional): the median of its middle (after the first 30 %, the attack's scoop), then
    of the frames within 50 c of that"""
    seg = midi[a + int(.3 * (b - a)):b]
    seg = seg[np.isfinite(seg)]
    if len(seg) < 3:
        seg = midi[a:b][np.isfinite(midi[a:b])]
    c = np.median(seg)
    near = seg[abs(seg - c) < .5]
    return float(np.median(near if len(near) >= 3 else seg))


def analyze(x, rate):
    """{'f0': Hz per frame, 'notes': [{id, a, b (frames), pitch (MIDI), shift (cents, 0)}]}"""
    f0 = pitch_hz(x, rate)
    midi = to_midi(f0)
    notes = [{'id': i, 'a': a, 'b': b, 'pitch': round(note_pitch(midi, a, b), 3), 'shift': 0.0}
             for i, (a, b) in enumerate(segment(midi))]
    return f0, notes
