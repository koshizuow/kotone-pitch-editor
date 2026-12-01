# Kotone

A pitch editor for recorded vocals. Kotone (琴音) finds the notes; you move them by hand. Nothing is tuned
automatically.

[繁體中文](README.zh-TW.md)

![Kotone's piano roll: the take's pitch in red, a note moved up a semitone in blue, its vibrato halved](docs/images/editor.en.png)

**Kotone is an early preview (0.1).** It works in REAPER and on its own; other DAWs have not been checked yet.

## Features

- **Notes you can move.** The take is cut into notes on a piano roll. Each note's pitch, vibrato, drift and
  volume can be changed on its own; notes can be split, joined, and bent with a soft push on the pitch curve.
- **Only by hand.** Nothing is corrected for you. Dragging snaps to semitones, or to a key you choose (never
  guessed); hold Alt for no snap, or move by 5 cents or 1 cent from the keyboard.
- **The rest of the take is left alone.** Only the notes you change go through the pitch shifter (our own
  TD-PSOLA); everything else is the take, sample for sample.
- **In the DAW with ARA 2.** As a VST3 plug-in in a DAW with ARA (checked in REAPER 7 on Windows and Linux),
  Kotone reads the track's audio itself: open its window and edit. The edits are saved in the DAW's project and
  heard in playback and renders, with the window open or closed.
- **Capture mode** for DAWs without ARA, and as a CLAP plug-in: record the stretch into the plug-in, then edit it.
- **A standalone window** for WAV files: save the edits beside the take, export the edited take.
- **Pitch detection** by RMVPE, on the CPU; no graphics card needed.
- **English and Traditional Chinese** (the system's language, or chosen in the menu).

| | |
|---|---|
| ![The vibrato tool: a long note's vibrato at 50 %](docs/images/vibrato.en.png) | ![The right-click menu: tools, zoom, language, font](docs/images/menu.en.png) |
| The vibrato tool: drag to scale a note's vibrato, double-click to flatten it. | The right-click menu: the tools, zoom, middle C, language and font. |

## Requirements

- **Windows** 10 or 11, x64, with Microsoft's
  [Visual C++ Redistributable 2015–2022 (x64)](https://aka.ms/vs/17/release/vc_redist.x64.exe) (most machines with
  audio software have it already).
- **Linux** x86_64 with glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40 or newer), X11 or XWayland.
- For ARA: a DAW with ARA 2 support for VST3. REAPER on Linux supports ARA for VST3 only.

## Download and install

Download `kotone-VERSION-windows-x64.zip` or `kotone-VERSION-linux-x86_64.tar.gz` from
[Releases](https://github.com/koshizuow/kotone-pitch-editor/releases) and unpack it.

1. **The pitch model.** Copy the contents of `kotone-models/` to `%LOCALAPPDATA%\kotone\models` (Windows) or
   `~/.local/share/kotone/models` (Linux), so that `rmvpe.ncnn.param` is directly in that folder.
2. **The plug-ins.** Copy `Kotone.vst3` to `C:\Program Files\Common Files\VST3` (Windows) or `~/.vst3` (Linux), and
   `kotone.clap` to `C:\Program Files\Common Files\CLAP` or `~/.clap` if your DAW uses CLAP. Then let the DAW scan
   for new plug-ins.
3. **The standalone window.** `kotone TAKE.wav` from a terminal; on Windows a WAV file can also be dropped on
   `kotone.exe`.

How to use it: the [guide](docs/guide.md).

## Building from source

See [docs/development.md](docs/development.md): the layout of the source, building on Linux and Windows, the tests
(including those that drive REAPER and Celemony's ARATestHost), and how the packages are made.

## License

Apache License 2.0 ([LICENSE](LICENSE)). The third-party parts (ara2-bridge, the VST3 SDK, CLAP, ncnn, the RMVPE
weights, the typefaces and the Rust crates) are listed in [THIRD-PARTY.md](THIRD-PARTY.md); the packages carry their
licence texts.
