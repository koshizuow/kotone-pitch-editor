#!/bin/bash
# The plug-in in REAPER (Linux), on a virtual screen, by renders (no audio device needed), with REAPER's own config
# kept apart from the user's (-cfgfile).
#   PE_TEST_DIR=DIR REAPER_DIR=…/REAPER xvfb-run -a -s "-screen 0 1600x1000x24" tests/hosts/reaper.sh capture|edited|ara|ara_edited
# capture: DIR/take.wav on two tracks, the CLAP and the VST3 on them, rendered with Capture on, then off (the take
#   played in place: the renders equal the take), the windows opened and read back (PE_SHOT), out/test.rpp saved.
# edited: DIR/edited.rpp (out/test.rpp with the CLAP state replaced by one from examples/make_state.rs) rendered:
#   out/clap_edited.wav must equal make_state's expected render.
# ara: DIR/take.wav (48 kHz) as two items, Kotone (VST3 + ARA) on the track, rendered to out/ara.wav; then
#   tests/hosts/check_ara.py DIR/take.wav DIR/out/ara.wav (the regions read by the plug-in itself, sample for sample).
# ara_edited: PE_ARA_PROJECT (tests/hosts/ara_archive.py out/ara.rpp STATE OUT.rpp; OUT in out/ as REAPER saved it,
#   or moved beside take.wav, where REAPER names the audio otherwise) rendered to out/ara_edited.wav; then
#   check_ara.py DIR/take.wav DIR/out/ara_edited.wav EXPECTED.f32 (make_state's).
# ara_tabs: two project tabs (DIR/take.wav and take2.wav in one, take3.wav in the other: copies of the take), the first
#   tab's Kotone window open: out/plugin.log's "ara: menu" line must list take.wav and take2.wav only. REAPER is ended
#   at out/ara_tabs.done (the projects are not saved).
# ara_undo: as ara, the Kotone window open, PE_ARA_TEST_EDIT=STATE applied by the plug-in as if edited there; rendered
#   edited, after REAPER's undo and after its redo (out/u_edited.wav, u_undone.wav, u_redone.wav); ended at
#   out/ara_undo.done. Measured with REAPER 7.54: all three equal make_state's render. REAPER's undo point ("Edit FX
#   parameter") holds no ARA data: it keeps minimal undo states for ARA plug-ins (checked and greyed in the FX
#   window's compatibility settings) and asks for no archive on undo, content change notified or not. Edits are
#   undone in Kotone's own window, as Celemony advises for Melodyne in REAPER.
# ara_reopen: as ara, the window open; with PE_ARA_TEST_EDIT=STATE PE_ARA_TEST_EDIT_IN_EDITOR=1 PE_ARA_TEST_UNDO=1 the
#   plug-in makes the edit in the editor, REAPER renders (out/r_edited.wav: make_state's render, heard without the
#   editor playing), the window is closed and opened again, one step is undone there (its undo history kept) and
#   REAPER renders again (out/r_undone.wav: the take). Ended at out/ara_reopen.done.
set -e
D=${PE_TEST_DIR:?}; RP=${REAPER_DIR:?}; here=$(dirname "$(realpath "$0")")
mkdir -p "$D/cfg" "$D/out"; rm -f "$D/out/$1.done"; [ -f "$D/cfg/reaper.ini" ] || printf '[REAPER]\n' > "$D/cfg/reaper.ini"
export PE_LOG="$D/out/plugin.log" PE_SHOT="$D/out/gl"
"$RP/reaper" -cfgfile "$D/cfg/reaper.ini" -nosplash -new "$here/reaper_$1.lua" > "$D/out/reaper.stdout" 2>&1 &
pid=$!
for i in $(seq 1 600); do
  [ -f "$D/out/ready" ] && [ ! -f "$D/out/shots_done" ] && touch "$D/out/shots_done"
  kill -0 $pid 2>/dev/null || break
  [ -f "$D/out/$1.done" ] && break
  sleep 0.5
done
kill $pid 2>/dev/null || true
cat "$D/out/lua.log"
