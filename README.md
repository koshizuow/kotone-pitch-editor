# Kotone (kotone-pitch-editor)

Kotone (琴音) is a pitch editor for recorded vocals: the notes are moved by hand, nothing is tuned automatically. A
standalone window and a CLAP / VST3 plug-in (ARA 2, or capture mode where the DAW has no ARA). The P0 prototype below (Python) is frozen.
Licensed under the Apache License 2.0 (`LICENSE`); `third_party/` keeps its own licenses, and the packages' other
parts are listed in `THIRD-PARTY.md`.

## Install (0.1, a preview)

The packages on the Releases page (`kotone-VERSION-windows-x64.zip`, `kotone-VERSION-linux-x86_64.tar.gz`) hold:

- `kotone-models/`: the pitch model. Copy the folder's contents to `%LOCALAPPDATA%\kotone\models` (Windows) or
  `~/.local/share/kotone/models` (Linux), so that `rmvpe.ncnn.param` is directly in it. The plug-ins and the
  standalone window look there (the standalone also finds `kotone-models` beside itself).
- `kotone.clap`: the CLAP plug-in. Into `C:\Program Files\Common Files\CLAP` or `~/.clap`.
- `Kotone.vst3`: the VST3 plug-in, with ARA 2. Into `C:\Program Files\Common Files\VST3` or `~/.vst3`.
- `kotone` / `kotone.exe`: the standalone window, `kotone TAKE.wav` (on Windows a WAV can be dropped on the
  program). Ctrl+S saves the edits beside the take, Ctrl+E exports `TAKE_edited.wav`.

Needs: Windows 10 or 11, x64, with Microsoft's Visual C++ Redistributable 2015–2022 (x64)
(https://aka.ms/vs/17/release/vc_redist.x64.exe; most machines with audio software have it); or Linux x86_64 with
glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40 or newer), X11 or XWayland.

In a DAW with ARA 2, put Kotone (VST3) on the track and open its window: it shows the take under
the selection. Checked in REAPER 7 (Windows and Linux) only so far. In a DAW without ARA, or with the CLAP: turn on
Capture, play the stretch, turn it off, then edit (see `plugin/` below). The notes are found, never tuned: every
move is by hand. Not yet: time stretching, starting the DAW's transport from the window, other DAWs checked, a
file dialog in the standalone window.

## P0 prototype

A note-based manual pitch editor prototype: the program finds the notes, a person moves them (no automatic tuning).
Python on Linux; the editor is a web page served on the LAN. Plan and decisions: the working notes
(`pitch-editor/README.md`, `opentune-study.md`).

    python -m pe.server TAKE.wav [--port 8796] [--project DIR]

(PE_EXTERNAL: the folder with RVC's `rvc_rmvpe.py` and the stub; PE_RMVPE: the weights; PE_PROJECTS: where projects
go. Machine-specific values go in `local.env`, which is not in the repository: `set -a; . ./local.env; set +a`.)

- `pe/analysis.py`: RMVPE pitch (10 ms), notes cut where the pitch settles on another semitone (MIN_HOLD 60 ms);
  each note's pitch is the median of its steadier middle. Chromatic, no key.
- `pe/render.py`: each note's gain (dB, 10 ms ramps, no PSOLA) applied last; its shift (cents), and its modulation and drift scaled (drift: its pitch's 350 ms moving
  average; modulation: the rest), as an offset curve ramped 30 ms at its ends; each stretch of touching
  moved notes goes with 0.4 s of context through Praat's PSOLA at the take's own sample rate, and only the moved
  notes are spliced in, where the waveforms agree best (within 80 ms), with 10 ms crossfades. Everything else is the
  take sample for sample. A render reports the sample ranges it changed; the page patches only those.
  Per note it reports how much of the note PSOLA found periods for (under 80 % the move may not be heard).
- `pe/server.py`: the project (notes, shifts, pitch track) and the API the page uses.
- `web/index.html`: the piano roll, Melodyne-like (notes as blobs as thick as the take is loud; the take's pitch red, as
  edited blue; notes coloured by how far they moved; four tools: pitch, vibrato (modulation), drift, gain;
  drag with semitone snap, Alt free; R resets, Ctrl+Z / Ctrl+Shift+Z; B switches between the take and the render).

Tests:

    python tests/check_core.py TAKE.wav OUTDIR     # moved notes measured by RMVPE, neighbours unmoved, rest identical
    python tests/check_mod.py TAKE.wav             # vibrato flattened / doubled, drift taken out, measured
    python tests/check_gain.py TAKE.wav            # +3 / -6 dB notes measured, the rest identical, back to 0 restores
    node tests/browser.mjs URL OUT.png              # headless Chromium (CDP): drag, snap, patch, R, undo, screenshot

Needs: numpy, scipy, soundfile, librosa, torch, praat-parselmouth (GPL-3; P0 only, the Rust version will not use
it), RVC's `rvc_rmvpe.py` and weights (MIT) — paths in `pe/analysis.py`.

## Rust (the way forward; the web P0 above is frozen as the reference)

`core/` (crate `pitch-core`): the notes from a pitch track and the edits as curves (offsets in cents per frame, the
gain per sample), no audio I/O or window. `cargo test` compares it with the Python prototype on a real take
(`tests/export_golden.py PROJECT_DIR core/tests/golden/lead.json`; the golden file is derived from a private recording
and is not in the repository: without it that test is skipped).
Next: PSOLA and the pitch tracker in Rust, then the native editor, then the VST3 + ARA plug-in.

`track/` (crate `pitch-track`): audio to f0 with RMVPE; the resampler, log mel and decoding in Rust, the network
through ncnn (`NCNN_DIR`, an install prefix; models: `rmvpe.ncnn.param/.bin` from `tools/export_rmvpe_ncnn.py`).
A shared ncnn is linked with an rpath (development); for a release, `tools/build_ncnn_static.sh NCNN_SOURCE PREFIX`
makes a static CPU-only one and `NCNN_DIR=PREFIX cargo build --release` puts it into the program.
`pe-f0 TAKE.wav MODEL_DIR OUT.f64 [THREADS]`, checked with `tests/compare_f0.py OUT.f64 PROTOTYPE_f0.npy`.

`core/src/psola.rs`, `render.rs`: our own TD-PSOLA (pitch marks from the take's f0 track, two-Hann-half grains, cubic
reads, window-sum normalised) and the renderer (spans with context, exact entry, best-agreement exit splice, gains).
`pe-render TAKE.wav F0.f64 EDITS.json OUT.wav` (crate `cli`); `tests/check_rust_render.py` measures it with RMVPE next
to the Praat prototype, `tests/quality.py` compares HNR and the spectral envelope; `core/tests/psola.rs` runs on a
made voice.

`plugin/` (crate `kotone-plugin`): the editor as a CLAP plug-in in capture mode. Turn on Capture (the
button above the editor, or the parameter) and play the track in the host: it is recorded by song position; turn it
off and it becomes the take, edited in the same editor, its render played in place of the track over that stretch.
The take, its f0 and the edits are kept in the host's project; a loaded project is rendered without opening the
window. The build's `libkotone_plugin.so` / `.dll` is the `.clap` file; the pitch model goes in
`kotone-models/` beside it (or PE_MODELS). `cargo test -p kotone-plugin` drives it through its C entry;
`examples/x11_host.rs` opens its window in a bare X11 window (PE_CLAP=FILE.clap loads the built file as a host
does). The same file is a VST3 plug-in (clap-wrapper).

ARA 2 (`plugin/src/ara.rs`): in a DAW with ARA the plug-in reads the track's audio itself, with no capture: bound as
playback renderer it plays the regions the DAW assigns it in place of the track. The window edits an audio
modification (the whole source as the take): the one of the DAW's selection, else one this instance plays, or chosen
from the menu in the strip when there are several (those of the instance's own project: a DAW can have several
open); each finished render plays wherever its regions play, the editor playing or not. Undo is the window's own:
its history is kept with the modification while the window is closed. REAPER's undo leaves ARA edits alone (it keeps
minimal undo states for ARA plug-ins, as Celemony advises for Melodyne). The edits are kept in
the DAW's project through the ARA archive (each modification by the ID the DAW gives it; REAPER's ID is the file as
the project refers to it, so a moved project is matched by the file's name) and rendered again on loading. The
document model is ara2-bridge's (`third_party/`, see its README); the VST3 gets ARA through clap-wrapper. REAPER on
Linux uses ARA for VST3 only. Checked with Celemony's ARATestHost (`tests/hosts/aratesthost.sh`: all twelve test
cases) and in REAPER (`tests/hosts/reaper.sh ara`: two regions, one trimmed and moved, equal to the take sample for
sample; `ara_edited`: an edit put in the archive by `ara_archive.py`, rendered as make_state's expected render, the
project opened where it was saved and moved; `ara_tabs`: two projects open, the menu of one; `ara_reopen`: an edit
in the editor heard in REAPER's render, undone after the window was closed and opened again; `ara_undo`: REAPER's
own undo measured; `check_ara.py` compares). Not yet: time stretching, starting the host's
transport from the editor.

`app/` (crate `kotone`): the native window (egui / eframe), look C. `./run.sh TAKE.wav`. Tools 1 pitch,
2 vibrato, 3 drift, 4 gain, 5 scissors, 6 push (a Gaussian push on the pitch; [ ] its width); X cut (Shift+X at the playhead), J join, R reset, arrows, Ctrl+Z, Space,
B; Home/End; Ctrl+0 fits the view to the selection, Ctrl+Shift+0 to everything; Up/Down a semitone (or the next note
of the key), Alt 5 cents, Ctrl+Shift 1 cent; the right button opens the tools. A key can be chosen by hand for the snap
(never guessed, nothing snaps everything). A piano key sounds when clicked, the dragged note at each semitone it
reaches. A box by dragging on empty space. Playback: the default output through cpal (the playhead from the samples
played; a new render is swapped in at the same place); Ctrl+S saves the project beside the take (TAKE.wav.pe.json, read again on
opening), Ctrl+E exports TAKE_edited.wav (24-bit, the take's rate).
`cargo test -p kotone` drives the window by mouse and keys on a made take (egui_kittest). `tests/app_shot.sh TAKE.wav OUT.png` opens it on a virtual
screen with a demo edit and checks the picture.
