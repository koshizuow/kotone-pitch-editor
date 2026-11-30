# pitch-editor (P0)

A note-based manual pitch editor prototype: the program finds the notes, a person moves them (no automatic tuning).
Python on Linux; the editor is a web page served on the LAN. Plan and decisions: the working notes
(`pitch-editor/README.md`, `opentune-study.md`).

    python -m pe.server TAKE.wav [--port 8796] [--project DIR]

- `pe/analysis.py`: RMVPE pitch (10 ms), notes cut where the pitch settles on another semitone (MIN_HOLD 60 ms);
  each note's pitch is the median of its steadier middle. Chromatic, no key.
- `pe/render.py`: each note's shift (cents) as an offset curve ramped 30 ms at its ends; each stretch of touching
  moved notes goes with 0.4 s of context through Praat's PSOLA at the take's own sample rate, and only the moved
  notes are spliced in, where the waveforms agree best (within 80 ms), with 10 ms crossfades. Everything else is the
  take sample for sample. A render reports the sample ranges it changed; the page patches only those.
  Per note it reports how much of the note PSOLA found periods for (under 80 % the move may not be heard).
- `pe/server.py`: the project (notes, shifts, pitch track) and the API the page uses.
- `web/index.html`: the piano roll (the take's pitch red, as moved blue; notes coloured by how far they moved;
  drag with semitone snap, Alt free; R resets, Ctrl+Z / Ctrl+Shift+Z; B switches between the take and the render).

Tests:

    python tests/check_core.py TAKE.wav OUTDIR     # moved notes measured by RMVPE, neighbours unmoved, rest identical
    node tests/browser.mjs URL OUT.png              # headless Chromium (CDP): drag, snap, patch, R, undo, screenshot

Needs: numpy, scipy, soundfile, librosa, torch, praat-parselmouth (GPL-3; P0 only, the Rust version will not use
it), RVC's `rvc_rmvpe.py` and weights (MIT) — paths in `pe/analysis.py`.
