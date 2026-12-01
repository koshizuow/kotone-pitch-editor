# Kotone guide

[繁體中文](guide.zh-TW.md)

How to edit a take with Kotone, on its own and in a DAW. For installing, see the [README](../README.md#download-and-install).

- [The window](#the-window)
- [Choosing notes](#choosing-notes)
- [The tools](#the-tools)
- [Moving notes from the keyboard](#moving-notes-from-the-keyboard)
- [Listening](#listening)
- [Moving around](#moving-around)
- [Saving and exporting (standalone)](#saving-and-exporting-standalone)
- [In a DAW with ARA](#in-a-daw-with-ara)
- [Capture mode](#capture-mode)
- [Keys](#keys)
- [When something is wrong](#when-something-is-wrong)

## The window

![The editor: the tool bar, the piano roll, the note cells](images/editor.en.png)

- **The bar at the top**: the take's name and sample rate, the six tools (icons; hover for the name, key and use), Undo and Redo, Play, *Original* /
  *Edited* (what you hear), *Snap* and *Key*, Save and Export (standalone only), and the number of notes.
- **The piano roll**: the take's pitch is the red line; where you changed it, the result is drawn in blue. Each
  note is an outline as thick as the take is loud there. A note's outline turns coloured when it is moved; the
  selected notes are yellow. The piano keys on the left sound when clicked.
- **The cells at the bottom** show the selected note: its pitch, how far it is moved (cents), its vibrato and drift
  (100 % is as sung), its volume, and its start and end. On the right: the take's own pitch of the note and where
  it is.

When a take is opened Kotone first finds its pitch (*Analyzing…*): some seconds, longer for a long take on a slow
processor.

## Choosing notes

- Click a note to choose it; Shift-click or Ctrl-click adds or removes a note.
- Drag on empty space to choose the notes in a box.
- Ctrl+A chooses all, Esc none.
- Left / Right choose the previous or next note (Shift: add it); Home / End the first or last.

## The tools

Pick a tool from the bar, with the keys 1–6, or from the right-click menu.

![The vibrato tool on a long note, its vibrato at 50 %](images/vibrato.en.png)

1. **Pitch**: drag a note up or down. With *Snap* on it moves by semitones (or to the notes of the key); hold Alt
   for no snap. All the chosen notes move together. Pressing a note plays it as it is; dragging it plays it again
   at each semitone it reaches, as it will sound there.

   **The dots on a note.** With the pitch tool, the note under the mouse shows six dots; drag one up or down to change
   that alone (for all the chosen notes), double-click it to flatten it or put it back:

   | | left | middle | right |
   |---|---|---|---|
   | above | **Start**: the movement where the note comes in (a scoop from below); 0 % holds it on the note | **Fine**: the pitch in small steps, never snapped; double-click: the nearest semitone | **End**: the movement where it falls away |
   | below | **Volume** | **Vibrato** | **Drift** |

   Start and end act over the note's first and last 0.2 s at most (a third of a short note).

   ![A long note's dots; the start dragged to 0 %: the overshoot where the note comes in is held on the note (blue)](images/spots.en.png)
2. **Vibrato**: drag up or down to scale the note's vibrato (the quick wobble around its line); double-click
   flattens it.
3. **Drift**: drag to scale the note's slow drift (how its pitch wanders over the note); double-click makes it
   straight.
4. **Volume**: drag to change the note's volume; double-click puts it back.
5. **Split**: click a note to split it there. With a note chosen, X splits it where its pitch changes most, and
   Shift+X splits it at the playhead; J joins the chosen notes.
6. **Bend**: drag on the pitch line to push it up or down softly (a bump as wide as `[` and `]` make it); click a
   bump to choose it, Delete removes it.

R puts the chosen notes back as sung (pitch, vibrato, drift, volume, start and end). Undo is Ctrl+Z, Redo Ctrl+Shift+Z or
Ctrl+Y.

**Snap and Key.** *Snap* on: dragging stops at semitones. Choose a key in *Key* to stop at the notes of that key
instead (and to move by the key's steps with Up / Down). Kotone never guesses the key and never moves a note you
did not move.

## Moving notes from the keyboard

With notes chosen:

- Up / Down: to the next semitone (or the next note of the key).
- Alt+Up / Down: 5 cents.
- Ctrl+Shift+Up / Down: 1 cent.

## Listening

- Space plays from the playhead and stops; Enter stops and goes back to where playing started.
- B switches between the *Original* take and the *Edited* one, also while playing.
- A change is heard as soon as it has been processed (*Processing…* in the bar).

In the plug-in, playback is the DAW's: Kotone plays the edited take in place of the track.

## Moving around

- Mouse wheel: up and down in pitch; sideways (or Alt+wheel) in time.
- Ctrl+wheel: zoom in time; Shift+wheel: zoom in pitch.
- Ctrl+0: fit the view to the chosen notes; Ctrl+Shift+0: to the whole take.

![The right-click menu](images/menu.en.png)

The right-click menu also has *Middle C as C3* (the note names some DAWs use), the language, and the typeface
(Source Han Sans, or the rounder jf open huninn).

## Saving and exporting (standalone)

- **Save** (Ctrl+S) writes the edits beside the take as `TAKE.wav.pe.json`; they are read again when the take is
  opened.
- **Export** (Ctrl+E) writes `TAKE_edited.wav` beside the take: 24-bit, the take's sample rate.

In the plug-in there is nothing to save: the edits are kept in the DAW's project.

## In a DAW with ARA

Checked in REAPER 7 (Windows and Linux). In other DAWs with ARA 2 for VST3 it should work the same way; it has not
been checked yet.

1. Put **Kotone (VST3)** on the vocal track as a track effect. REAPER starts it as an ARA plug-in by itself.
2. Open Kotone's window. It shows the take of the item you have selected (or the one Kotone plays). When the
   track has several takes, a menu at the top of the window chooses which one to edit.
3. Edit. Each change is heard in the DAW's playback and renders as soon as it is processed, with Kotone's window
   open or closed.
4. Save the project as usual: the edits are saved in it and come back when it is opened, also when the project has
   been moved with its audio.

**Undo** in the DAW (REAPER's Ctrl+Z) does not undo Kotone's edits: use Undo in Kotone's window. Its history is
kept while the window is closed (until the project is closed). REAPER keeps "minimal undo states" for ARA
plug-ins, as Celemony also advises for Melodyne.

Moving or trimming the items is fine: Kotone edits the whole recording, and each item plays its part of it.

## Capture mode

Where the DAW has no ARA (or with the CLAP plug-in), Kotone records the audio instead:

1. Put Kotone on the track and open its window.
2. Turn on **Transfer** at the top of the window and play the stretch you want to edit in the DAW.
3. Turn Transfer off. What was played becomes the take, placed by song position, and opens in the editor.
4. Edit. When the DAW plays over that stretch, Kotone plays the edited take in place of the track.

The take and the edits are kept in the DAW's project.

## Keys

| Key | |
|---|---|
| 1–6 | Pitch, Vibrato, Drift, Volume, Split, Bend |
| Space | play / stop |
| Enter | stop and go back |
| B | original / edited |
| Up / Down | a semitone (or the key's next note); Alt: 5 cents; Ctrl+Shift: 1 cent |
| Left / Right, Home / End | the previous / next, first / last note (Shift: add) |
| Ctrl+A, Esc | choose all, none |
| R | put the chosen notes back |
| X, Shift+X | split the chosen notes; at the playhead |
| J | join the chosen notes |
| `[` `]` | the bend's width |
| Delete | remove the chosen bend |
| Ctrl+Z, Ctrl+Shift+Z / Ctrl+Y | undo, redo |
| Ctrl+0, Ctrl+Shift+0 | fit the chosen notes, everything |
| Ctrl+S, Ctrl+E | save, export (standalone) |

## When something is wrong

- **It says *Couldn't open: … rmvpe.ncnn.param / .bin could not be loaded***: the pitch model was not found. Check that
  `rmvpe.ncnn.param` and `rmvpe.ncnn.bin` are directly in `%LOCALAPPDATA%\kotone\models` or
  `~/.local/share/kotone/models`.
- **Windows says `VCOMP140.DLL` is missing**: keep `vcomp140.dll` where the package has it (beside `kotone.exe`,
  inside `Kotone.vst3\Contents\x86_64-win`, and in the `CLAP\Kotone` folder).
- **The DAW does not list Kotone**: rescan the plug-in folders; on Linux, REAPER uses ARA for the VST3 only.
- Other problems: [Issues](https://github.com/koshizuow/kotone-pitch-editor/issues).
