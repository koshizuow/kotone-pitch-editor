"""Notes -> audio, at the take's own sample rate.

Each note's gain (dB, ramped over 10 ms at its ends; no PSOLA) is applied last. Each note's shift (cents), and its
modulation and drift scaled (Melodyne's three pitch tools: the note's centre, its
fast movement round its slow line, the slow line), become an offset curve over its frames, ramped over RAMP at its ends (between two touching
notes the curve glides from one shift to the other). Every stretch of touching moved notes goes, with CONTEXT of the
take round it, through Praat's PSOLA (overlap-add: the formants stay) with its pitch points moved by the curve. PSOLA
re-places every period, so its output is out of phase with the take even where nothing moved: it is used only over the
moved notes, entered and left where the two waveforms agree best (SEARCH), with 10 ms crossfades. Untouched audio is
the take itself, sample for sample."""
import numpy as np

HOP = .01
RAMP = .03
SEARCH = .08              # s searched for each splice, before the first moved note and after the last (0.2 s let a
                          # splice land inside the note before, whose pitch then moved 10 c with PSOLA's own pitch)
GAIN_RAMP = .01           # s: a note's gain fades in and out over this at its ends
GAIN_RAMP_N = lambda rate: max(1, int(GAIN_RAMP * rate))
CONTEXT = .4              # s of the take around a moved stretch given to PSOLA (its pitch analysis over a whole long
                          # phrase lost the periods of some notes, which then did not move: 2026-11-30, a note at
                          # 112 s in a 30 s phrase; over the note +-0.4 s they were all found)


DRIFT_WIN = 35            # frames: a note's slow drift is its pitch's centred moving average over 350 ms (about two
                          # periods of a 5-7 Hz vibrato; 150 ms let half the vibrato into the drift, so a flattened
                          # note kept 48 % of it); the rest of its movement round that (vibrato, wobble) is its modulation


def split(midi, nt):
    """a note's pitch movement (semitones from its pitch, per frame a..b; 0 where unvoiced) as (drift, modulation):
    the slow part (moving average over DRIFT_WIN, unvoiced frames left out) and the rest"""
    a, b = nt['a'], nt['b']
    seg = midi[a:b] - nt['pitch']
    v = np.isfinite(seg)
    d = np.where(v, seg, 0.0)
    # the mean over frames i-h .. i+h inside the note (np.convolve 'same' gave the wrong length for a note shorter
    # than the window: such a note could not be edited)
    h, n = DRIFT_WIN // 2, len(d)
    cs, cv = np.r_[0, np.cumsum(d)], np.r_[0, np.cumsum(v.astype(float))]
    lo, hi = np.maximum(np.arange(n) - h, 0), np.minimum(np.arange(n) + h + 1, n)
    drift = np.where(v, (cs[hi] - cs[lo]) / np.maximum(cv[hi] - cv[lo], 1e-9), 0.0)
    return drift, np.where(v, d - drift, 0.0)


def is_edited(nt):
    return bool(nt.get('shift')) or nt.get('mod', 1.0) != 1.0 or nt.get('drift', 1.0) != 1.0


def offsets(notes, n, midi=None):
    """cents per frame: each edited note's shift, plus its modulation and drift scaled (mod, drift: 1 as sung,
    0 flat, 2 twice), all ramped in and out over RAMP at the note's ends"""
    off = np.zeros(n)
    rr = int(RAMP / HOP)
    for nt in notes:
        a, b = nt['a'], min(nt['b'], n)
        if not is_edited(nt) or b <= a:
            continue
        shape = np.ones(b - a)
        k = min(rr, (b - a) // 2)
        if k:
            shape[:k] = np.linspace(0, 1, k + 1)[1:]
            shape[-k:] = np.minimum(shape[-k:], np.linspace(1, 0, k + 1)[:-1])
        c = np.full(b - a, float(nt.get('shift', 0.0)))
        if midi is not None and (nt.get('mod', 1.0) != 1.0 or nt.get('drift', 1.0) != 1.0):
            drift, mod = split(midi, dict(nt, b=b))
            c += 100 * ((nt.get('mod', 1.0) - 1) * mod + (nt.get('drift', 1.0) - 1) * drift)
        off[a:b] += c * shape
    return off


def phrases(A, rate, n):
    """[(first frame, end frame)] where the take sounds (energy over its 95th percentile minus 50 dB), with gaps under
    150 ms bridged"""
    k = int(HOP * rate)
    e = 10 * np.log10((A[:n * k].reshape(n, k) ** 2).mean(1) + 1e-14)
    on = e > np.percentile(e, 95) - 50
    out, i = [], 0
    while i < n:
        if on[i]:
            j = i
            while j < n and on[j]:
                j += 1
            if out and i - out[-1][1] < int(.15 / HOP):
                out[-1][1] = j
            else:
                out.append([i, j])
            i = j
        else:
            i += 1
    return [tuple(p) for p in out]


class Renderer:
    """holds the take (mono float64 `A` at `rate`) and the rendered result; render(notes) redoes only the phrases whose
    offsets changed and returns the sample ranges that changed (the stretches spliced before and now, not whole
    phrases: a client patches only those)"""

    def __init__(self, A, rate, midi=None):
        """midi: the take's pitch (MIDI per frame, nan unvoiced), needed for the modulation and drift edits"""
        self.A, self.rate, self.midi = A, rate, midi
        self.n = int(len(A) / rate / HOP)
        self.P = A.copy()          # the pitch edits (PSOLA spliced in)
        self.B = A.copy()          # the output: P with each note's gain
        self.gains = {}            # note id -> (first sample, end sample, dB) as last rendered
        self.ph = phrases(A, rate, self.n)
        self.off = np.zeros(self.n)
        # per note id: the share of its middle where PSOLA found periods (under 0.8 the move may not be heard)
        self.coverage = {}
        # per phrase: the sample ranges spliced from PSOLA (the rest of B is A)
        self.spliced = {}

    def render(self, notes):
        off = offsets(notes, self.n, self.midi)
        changed = []
        for a, b in self.ph:
            if np.array_equal(off[a:b], self.off[a:b]):
                continue
            s0, s1 = int(a * HOP * self.rate), min(len(self.A), int(b * HOP * self.rate))
            old = self.spliced.pop((a, b), [])
            for i0, i1 in old:
                self.P[i0:i1] = self.A[i0:i1]
            new = []
            if np.any(off[a:b]):
                new = self._phrase(a, b, s0, s1, off, [nt for nt in notes if is_edited(nt) and a <= nt['a'] < b])
                self.spliced[(a, b)] = new
            for r in sorted(old + new):
                if changed and r[0] <= changed[-1][1]:
                    changed[-1] = (changed[-1][0], max(changed[-1][1], r[1]))
                else:
                    changed.append(tuple(r))
        self.off = off
        # the gains: the notes whose gain changed, and every range whose pitch changed, are P times the gain curve
        gains = {nt['id']: (int(nt['a'] * HOP * self.rate), min(len(self.A), int(nt['b'] * HOP * self.rate)), float(nt.get('gain', 0.0)))
                 for nt in notes if nt.get('gain', 0.0) or nt['id'] in self.gains}
        redo = list(changed)
        for i, g in gains.items():
            if self.gains.get(i, (0, 0, 0.0))[2] != g[2]:
                redo.append((max(0, g[0] - GAIN_RAMP_N(self.rate)), min(len(self.A), g[1] + GAIN_RAMP_N(self.rate))))
        self.gains = {i: g for i, g in gains.items() if g[2]}
        merged = []
        for r in sorted(redo):
            if merged and r[0] <= merged[-1][1]:
                merged[-1] = (merged[-1][0], max(merged[-1][1], r[1]))
            else:
                merged.append(tuple(r))
        for s0, s1 in merged:
            self.B[s0:s1] = self.P[s0:s1] * self._gain(s0, s1)
        return merged

    def _gain(self, s0, s1):
        """the gain (linear) per sample over [s0, s1): each note's dB, ramped over GAIN_RAMP at its ends"""
        g = np.zeros(s1 - s0)
        r = GAIN_RAMP_N(self.rate)
        for a, b, db in self.gains.values():
            if b <= s0 or a >= s1 or not db:
                continue
            idx = np.arange(max(a, s0), min(b, s1))
            shape = np.minimum(1, np.minimum((idx - a + 1) / r, (b - idx) / r))
            g[idx - s0] += db * shape
        return 10 ** (g / 20)

    def _phrase(self, a, b, s0, s1, off, moved):
        """the moved notes of the phrase [s0, s1): each stretch of touching ones through PSOLA in its own window"""
        rate = self.rate
        spans = []
        for nt in sorted(moved, key=lambda m: m['a']):
            fa, fb = int(nt['a'] * HOP * rate), int(nt['b'] * HOP * rate)
            if spans and fa <= spans[-1][1] + int(.02 * rate):
                spans[-1][1] = max(spans[-1][1], fb)
                spans[-1][2].append(nt)
            else:
                spans.append([fa, fb, [nt]])
        done = []
        for fa, fb, nts in spans:
            r = self._span(fa, fb, max(s0, fa - int(CONTEXT * rate)), min(s1, fb + int(CONTEXT * rate)), off, nts)
            if r:
                done.append(r)
        return done

    def _span(self, fa, fb, s0, s1, off, nts):
        import parselmouth
        from parselmouth.praat import call
        A, rate = self.A, self.rate
        snd = parselmouth.Sound(A[s0:s1], rate)
        man = call(snd, 'To Manipulation', 0.01, 60, 1200)
        pt = call(man, 'Extract pitch tier')
        cnt = call(pt, 'Get number of points')
        pts = [(call(pt, 'Get time from index', i), call(pt, 'Get value at index', i)) for i in range(1, cnt + 1)]
        call(pt, 'Remove points between', 0, snd.duration + 1)
        t0 = s0 / rate
        for t, v in pts:
            c = np.interp(t0 + t, np.arange(self.n) * HOP, off)
            call(pt, 'Add point', t, v * 2 ** (c / 1200))
        call([pt, man], 'Replace pitch tier')
        # how much of each note's middle has periods to move (gaps over 30 ms count as missing)
        pp = call(man, 'Extract pulses')
        tp = np.array([call(pp, 'Get time from index', i) for i in range(1, call(pp, 'Get number of points') + 1)]) + t0
        for nt in nts:
            m0, m1 = (nt['a'] + .1 * (nt['b'] - nt['a'])) * HOP, (nt['b'] - .1 * (nt['b'] - nt['a'])) * HOP
            gaps = np.diff(np.r_[m0, np.sort(tp[(tp >= m0) & (tp <= m1)]), m1])
            self.coverage[nt['id']] = round(float(1 - gaps[gaps > .03].sum() / max(m1 - m0, 1e-6)), 3)
        y = call(man, 'Get resynthesis (overlap-add)').values[0]
        y = np.pad(y, (0, max(0, s1 - s0 - len(y))))[:s1 - s0]
        w = int(.01 * rate)
        ramp = np.linspace(0, 1, w)

        def best(lo, hi, towards):
            bc, bi = np.inf, min(max(towards, s0), s1 - w)
            for i in range(max(s0, lo), min(s1 - w, hi), max(1, int(.001 * rate))):
                u, v = A[i:i + w], y[i - s0:i - s0 + w]
                den = np.sqrt(np.dot(u, u) * np.dot(v, v))
                c = np.dot(u, v) / den if den > 0 else 1.0
                cost = (1 - c) * np.sqrt(np.mean(u ** 2)) + 1e-9 * abs(i - towards)
                if cost < bc:
                    bc, bi = cost, i
            return bi
        i0 = best(fa - int(SEARCH * rate), fa, fa)
        i1 = best(fb, fb + int(SEARCH * rate), fb)
        if i1 <= i0 + w:
            return None
        B = self.P
        B[i0:i0 + w] = A[i0:i0 + w] * (1 - ramp) + y[i0 - s0:i0 - s0 + w] * ramp
        B[i0 + w:i1] = y[i0 - s0 + w:i1 - s0]
        B[i1:i1 + w] = y[i1 - s0:i1 - s0 + w] * (1 - ramp) + A[i1:i1 + w] * ramp
        return (i0, i1 + w)
