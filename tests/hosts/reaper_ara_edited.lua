-- PE_ARA_PROJECT (out/ara.rpp with an edit in Kotone's ARA archive, by ara_archive.py; beside it as out/ara_edited.rpp,
-- or elsewhere, where REAPER gives the audio other IDs) opened and rendered to out/ara_edited.wav: the archive's edits
-- rendered on loading, played wherever the modification's regions play. Then Kotone's window is opened for 10 s (with
-- PE_SHOT, read back: the editor on the modification's audio, with the edit).
local dir = os.getenv("PE_TEST_DIR") .. "/"
local function log(s) local f = io.open(dir .. "out/lua.log", "a"); f:write(os.date("%H:%M:%S ") .. s .. "\n"); f:close() end
reaper.Main_openProject("noprompt:" .. os.getenv("PE_ARA_PROJECT"))
log("opened, items " .. reaper.CountMediaItems(0))
local t0, phase = reaper.time_precise(), "settle"
local tr = reaper.GetTrack(0, 0)
local function step()
  local now = reaper.time_precise()
  if phase == "settle" then
    if now - t0 < 3 then reaper.defer(step) return end
    reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
    reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true)
    -- (an existing file would bring up REAPER's overwrite question, which waits forever)
    os.remove(dir .. "out/" .. "ara_edited" .. ".wav")
    reaper.GetSetProjectInfo_String(0, "RENDER_FILE", dir .. "out", true); reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", "ara_edited", true)
    reaper.Main_OnCommand(42230, 0); log("rendered")
    reaper.TrackFX_Show(tr, 0, 3); log("window shown")
    phase, t0 = "window", now
    reaper.defer(step)
  elseif now - t0 < 10 then
    reaper.defer(step)
  else
    reaper.TrackFX_Show(tr, 0, 2); log("window closed")
    reaper.Main_SaveProjectEx(0, dir .. "out/ara_edited_saved.rpp", 0); log("saved")
    -- (saved to its own file too: a modified project brings up REAPER's save question on quitting, which waits)
    reaper.Main_SaveProject(0, false)
    reaper.Main_OnCommand(40004, 0)
  end
end
reaper.defer(step)
