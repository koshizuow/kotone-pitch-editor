-- Kotone as VST3 + ARA in REAPER (Linux REAPER uses ARA for VST3 only): the take as two items on one track (the
-- first trimmed by 0.7 s and moved to 1.5 s, 4 s long; the second at 6 s, 2 s long), Kotone on the track, the project
-- rendered at 48 kHz, take.wav's rate (check_ara.py compares) and saved to out/ara.rpp.
local dir = os.getenv("PE_TEST_DIR") .. "/"  -- holds take.wav; results go to out/
local function log(s) local f = io.open(dir .. "out/lua.log", "a"); f:write(os.date("%H:%M:%S ") .. s .. "\n"); f:close() end
reaper.GetSetProjectInfo(0, "PROJECT_SRATE", 48000, true); reaper.GetSetProjectInfo(0, "PROJECT_SRATE_USE", 1, true)
reaper.InsertTrackAtIndex(0, true); local tr = reaper.GetTrack(0, 0)
reaper.SetOnlyTrackSelected(tr)
local function item(pos, offs, len)
  reaper.SelectAllMediaItems(0, false)
  reaper.SetEditCurPos(pos, false, false); reaper.InsertMedia(dir .. "take.wav", 0)
  local it = reaper.GetMediaItem(0, reaper.CountMediaItems(0) - 1)
  reaper.SetMediaItemInfo_Value(it, "D_POSITION", pos); reaper.SetMediaItemInfo_Value(it, "D_LENGTH", len)
  reaper.SetMediaItemInfo_Value(it, "D_FADEINLEN", 0); reaper.SetMediaItemInfo_Value(it, "D_FADEOUTLEN", 0)
  reaper.SetMediaItemInfo_Value(it, "D_FADEINLEN_AUTO", 0); reaper.SetMediaItemInfo_Value(it, "D_FADEOUTLEN_AUTO", 0)
  reaper.SetMediaItemTakeInfo_Value(reaper.GetActiveTake(it), "D_STARTOFFS", offs)
end
item(1.5, 0.7, 4.0)
item(6.0, 0.0, 2.0)
log("items " .. reaper.CountMediaItems(0))
local fx = reaper.TrackFX_AddByName(tr, "VST3: Kotone", false, -1)
local _, nm = reaper.TrackFX_GetFXName(tr, math.max(fx, 0), "")
log("fx " .. fx .. " " .. tostring(nm))
reaper.UpdateArrange()
local t0 = reaper.time_precise()
local function step()
  if reaper.time_precise() - t0 < 3 then reaper.defer(step) return end
  reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
  reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true)
  -- (an existing file would bring up REAPER's overwrite question, which waits forever)
  os.remove(dir .. "out/" .. "ara" .. ".wav")
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", dir .. "out", true); reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", "ara", true)
  reaper.Main_OnCommand(42230, 0); log("rendered")
  reaper.Main_SaveProjectEx(0, dir .. "out/ara.rpp", 0); reaper.Main_OnCommand(40004, 0)
end
reaper.defer(step)
