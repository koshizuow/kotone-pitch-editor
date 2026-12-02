# Developing Kotone

How the source is laid out, how to build and test it, and how the release packages are made. For using Kotone, see
the [guide](guide.md).

## Layout

- `core/` (crate `pitch-core`): the notes from a pitch track and the edits as curves (offsets in cents per frame, the
  gain per sample), our own TD-PSOLA (`psola.rs`: pitch marks from the take's f0 track, two-Hann-half grains, cubic
  reads, window-sum normalised) and the renderer (`render.rs`: spans with context, exact entry, best-agreement exit
  splice, gains). No audio I/O or window.
- `track/` (crate `pitch-track`): audio to f0 with RMVPE; the resampler, log mel and decoding in Rust, the network
  through ncnn.
- `app/` (crate `kotone`): the editor (egui / eframe) and the standalone window. The same editor is drawn inside the
  plug-in.
- `plugin/` (crate `kotone-plugin`): the CLAP plug-in, the same file a VST3 plug-in through clap-wrapper. Capture
  mode (`clap.rs`, `engine.rs`) and ARA 2 (`ara.rs`).
- `cli/`: `pe-f0` (audio to f0) and `pe-render` (a take, its f0 and edits to a WAV), for the measurements.
- `third_party/`: four crates of ara2-bridge, with one change (see its README).
- `pe/`, `web/`: the P0 prototype (Python and a web page), frozen; the reference the Rust renderer was measured
  against.
- `tests/`, `tools/`: measurements, DAW tests, the model export and the packaging.

## Building

Needs Rust (stable), a C++ compiler, and ncnn: `NCNN_DIR` names an ncnn install prefix.

- Development: a shared ncnn is linked with an rpath.
- Release: `tools/build_linux.sh NCNN_SOURCE PREFIX` makes a static, CPU-only ncnn
  (`tools/build_ncnn_static.sh`) and builds the programs with it, the source paths remapped, then runs the tests.
- Windows (MSVC): `tools\build_windows.cmd NCNN_SOURCE NCNN_PREFIX` builds the static ncnn with Visual Studio 2022
  Build Tools, then the programs, then runs the tests. Everything is linked with the static C and C++ runtime (no
  Visual C++ Redistributable needed) except MSVC's OpenMP, `vcomp140.dll`, which has no static form: the programs
  delay-load it, the package ships it beside each program file, and the plug-in loads it from beside itself at start
  (a DAW looks for a plug-in's DLLs in its own folders, not the plug-in's).

Machine-specific values go in `local.env`, which is not in the repository: `set -a; . ./local.env; set +a`.

The build's `libkotone_plugin.so` / `kotone_plugin.dll` is the `.clap` file; copied into a bundle as
`Kotone.vst3/Contents/x86_64-linux/Kotone.so` (or `x86_64-win/Kotone.vst3`) it is the VST3 plug-in.

### The pitch model

`tools/export_rmvpe_ncnn.py` converts RVC's `rmvpe.pt` (https://huggingface.co/lj1995/VoiceConversionWebUI) to
`rmvpe.ncnn.param` / `.bin` with pnnx. The programs look for it in `PE_MODELS`, else `kotone-models` beside the
plug-in file, beside the `.vst3` bundle, beside the standalone program, then the user's data folder
(`~/.local/share/kotone/models`, `%LOCALAPPDATA%\kotone\models`).

## Tests

    cargo test --workspace --exclude 'ara2-bridge-*'

- `core`: compares the notes and edit curves with the Python prototype on a real take
  (`tests/export_golden.py PROJECT_DIR core/tests/golden/lead.json`; the golden file comes from a private recording
  and is not in the repository: without it that test is skipped); `core/tests/psola.rs` runs on a made voice.
- `kotone`: drives the window by mouse and keys on a made take (egui_kittest). `tests/app_shot.sh TAKE.wav OUT.png`
  opens it on a virtual screen with a demo edit and checks the picture.
- `kotone-plugin`: drives the plug-in through its C entry. `examples/x11_host.rs` opens its window in a bare X11
  window (`PE_CLAP=FILE.clap` loads a built file as a DAW does).
- Measurements: `pe-f0 TAKE.wav MODEL_DIR OUT.f64` with `tests/compare_f0.py`; `pe-render` with
  `tests/check_rust_render.py` (moved notes measured by RMVPE next to the Praat prototype) and `tests/quality.py`
  (HNR and the spectral envelope).

### In DAWs

- Celemony's ARATestHost: `tests/hosts/aratesthost.sh` (all twelve test cases).
- REAPER (Linux), on a virtual screen, by offline renders, with its own config (`-cfgfile`):
  `tests/hosts/reaper.sh MODE` (the modes are described at the top of the script).
  - `capture`, `edited`: capture mode, and a saved edit rendered.
  - `ara`: two regions, one trimmed and moved, equal to the take sample for sample.
  - `ara_edited`: an edit put in the archive by `ara_archive.py`, rendered as `make_state`'s expected render, the
    project opened where it was saved and moved.
  - `ara_tabs`: two projects open, the menu of one.
  - `ara_reopen`: an edit made in the window heard in REAPER's render, undone after the window was closed and
    opened again.
  - `ara_undo`: REAPER's own undo measured. It leaves ARA edits alone: REAPER keeps minimal undo states for ARA
    plug-ins, as Celemony advises for Melodyne.
  - `check_ara.py` compares the renders.
- clap-validator and Steinberg's VST3 validator.

## ARA notes

In a DAW with ARA the plug-in reads the track's audio itself. Bound as playback renderer it plays the regions the
DAW assigns it in place of the track. The window edits an audio modification (the whole source as the take): the one
of the DAW's selection, else one this instance plays, or one chosen from the menu in the strip (those of the
instance's own project: a DAW can have several open). Each finished render plays wherever its regions play, the
window open or not. Undo is the window's own; its history is kept with the modification while the window is
closed.

The edits are kept in the DAW's project through the ARA archive, each modification by the ID the DAW gives it.
REAPER's ID is the file as the project refers to it, so a moved project is matched by the file's name. The document
model is ara2-bridge's; the VST3 gets ARA through clap-wrapper. REAPER on Linux uses ARA for VST3 only.

## Release packages

The release workflow (`.github/workflows/release.yml`) builds them: Linux in Ubuntu 24.04 with `tools/build_linux.sh`,
Windows with MSVC with `tools/build_windows.cmd`, then packs both with `tools/package.sh` and checks them (no build
paths in the programs, no Visual C++ runtime needed, every Linux library found). A pushed version tag makes a draft
release, downloaded, tried and published by hand; run by hand it keeps the packages as the run's artifacts. By hand:

    NCNN_SOURCE=… tools/package.sh linux|windows VERSION BUILD_DIR MODEL_DIR OUT_DIR

puts the programs, the model, `LICENSE`, `THIRD-PARTY.md`, every licence text (`licenses/`, the crates' from
`tools/crate_licenses.py`) and the install notes into one archive. Build releases with the source paths remapped
(`--remap-path-prefix`, and for C/C++ `-ffile-prefix-map` or MSVC's `/experimental:deterministic /pathmap:`), so
that no build machine's paths end up in the programs.

## The P0 prototype

The first version, kept as the reference: Python on Linux, the editor a web page.

    python -m pe.server TAKE.wav [--port 8796] [--project DIR]

`PE_EXTERNAL`: the folder with RVC's `rvc_rmvpe.py` and its stub; `PE_RMVPE`: the weights; `PE_PROJECTS`: where
projects go. Needs numpy, scipy, soundfile, librosa, torch, praat-parselmouth (GPL-3.0; the prototype only, the Rust
programs do not use it).

- `pe/analysis.py`: RMVPE pitch (10 ms), notes cut where the pitch settles on another semitone (60 ms); each note's
  pitch the median of its steadier middle.
- `pe/render.py`: each moved stretch through Praat's PSOLA with 0.4 s of context, spliced in where the waveforms
  agree best, with 10 ms crossfades; everything else the take sample for sample.
- `web/index.html`: the piano roll.
- Tests: `tests/check_core.py`, `check_mod.py`, `check_gain.py`, `tests/browser.mjs` (headless Chromium).
