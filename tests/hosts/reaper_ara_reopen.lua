-- Kotone's own undo across its window closed and opened again (ARA): the take as in reaper_ara.lua, the window open;
-- the plug-in makes PE_ARA_TEST_EDIT in the editor as the user would (PE_ARA_TEST_EDIT_IN_EDITOR), REAPER renders
-- (out/r_edited.wav), the window is closed and opened again, the plug-in undoes one step there (PE_ARA_TEST_UNDO)
-- and REAPER renders again (out/r_undone.wav: the take as it was).
local dir = os.getenv("PE_TEST_DIR") .. "/"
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
local fx = reaper.TrackFX_AddByName(tr, "VST3: Kotone", false, -1)
reaper.TrackFX_Show(tr, math.max(fx, 0), 3)
reaper.SelectAllMediaItems(0, false)
reaper.UpdateArrange()
local function render(name)
  os.remove(dir .. "out/" .. name .. ".wav")
  reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
  reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", dir .. "out", true); reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", name, true)
  reaper.Main_OnCommand(42230, 0); log("rendered " .. name)
end
local function logged(what)
  local f = io.open(dir .. "out/plugin.log"); if not f then return false end
  local s = f:read("a"); f:close(); return s:find(what, 1, true) ~= nil
end
local t0, stage, at = reaper.time_precise(), 0, 0
local function step()
  local t = reaper.time_precise() - t0
  if t > 90 then log("timed out at stage " .. stage); stage = 9 end
  if stage == 0 and logged("test edit applied") then stage, at = 1, t; log("edited") end
  -- (a moment for the render)
  if stage == 1 and t - at > 3 then render("r_edited"); reaper.TrackFX_Show(tr, 0, 2); log("window closed"); stage, at = 2, t end
  if stage == 2 and t - at > 1 then reaper.TrackFX_Show(tr, 0, 3); log("window opened"); stage = 3 end
  if stage == 3 and logged("test undo applied") then stage, at = 4, t; log("undone") end
  if stage == 4 and t - at > 3 then render("r_undone"); stage = 9 end
  if stage == 9 then local f = io.open(dir .. "out/ara_reopen.done", "w"); f:close(); return end
  reaper.defer(step)
end
reaper.defer(step)
