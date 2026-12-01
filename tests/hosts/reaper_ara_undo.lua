-- REAPER's undo of an edit made in Kotone (ARA): the take as in reaper_ara.lua, the Kotone window opened; the plug-in
-- applies PE_ARA_TEST_EDIT as if edited in its window. Then rendered (out/u_edited.wav), undone (u_undone.wav) and
-- redone (u_redone.wav), REAPER's undo descriptions logged.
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
local function undo_state() return "undo: " .. tostring(reaper.Undo_CanUndo2(0)) .. " / redo: " .. tostring(reaper.Undo_CanRedo2(0)) end
log("set up; " .. undo_state())
local function render(name)
  os.remove(dir .. "out/" .. name .. ".wav")
  reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
  reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", dir .. "out", true); reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", name, true)
  reaper.Main_OnCommand(42230, 0); log("rendered " .. name .. "; " .. undo_state())
end
local function edited()
  local f = io.open(dir .. "out/plugin.log"); if not f then return false end
  local s = f:read("a"); f:close(); return s:find("test edit applied", 1, true) ~= nil
end
local t0, stage, at = reaper.time_precise(), 0, 0
local function step()
  local t = reaper.time_precise() - t0
  if t > tonumber(os.getenv("PE_UNDO_TIMEOUT") or "60") then log("timed out at stage " .. stage); stage = 9 end
  if stage == 0 and edited() then stage, at = 1, t; log("edit seen; " .. undo_state()) end
  -- (a moment for REAPER to take in what the plug-in told it)
  if stage == 1 and t - at > 2 then render("u_edited"); reaper.Main_OnCommand(40029, 0); log("undo"); stage, at = 2, t end
  if stage == 2 and t - at > 2 then render("u_undone"); reaper.Main_OnCommand(40030, 0); log("redo"); stage, at = 3, t end
  if stage == 3 and t - at > 2 then render("u_redone"); stage = 9 end
  if stage == 9 then local f = io.open(dir .. "out/ara_undo.done", "w"); f:close(); return end
  reaper.defer(step)
end
reaper.defer(step)
