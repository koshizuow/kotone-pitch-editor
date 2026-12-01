-- the CLAP instance's window opened over the edited project; keys come from outside (undo_keys.py); the project
-- saved when told (after the edit, after Ctrl+Z)
local dir = os.getenv ("PE_TEST_DIR") .. "/"  -- holds edited.rpp (a CLAP instance with a take)
local function log(s) local f = io.open(dir .. "out/lua.log", "a"); f:write(os.date("%H:%M:%S ") .. s .. "\n"); f:close() end
local function exists(p) local f = io.open(p, "r"); if f then f:close() return true end return false end
reaper.Main_openProject("noprompt:" .. dir .. "edited.rpp")
local tr = reaper.GetTrack(0, 0)
reaper.TrackFX_Show(tr, 0, 3)
log("window shown")
local t0, saved1, saved2 = reaper.time_precise(), false, false
local function step()
  local now = reaper.time_precise()
  if now - t0 > 8 and not exists(dir .. "out/ready") then local f = io.open(dir .. "out/ready", "w"); f:write("1"); f:close(); log("ready") end
  if exists(dir .. "out/edited") and not saved1 then reaper.Main_SaveProjectEx(0, dir .. "out/after_edit.rpp", 0); saved1 = true; local f = io.open(dir .. "out/saved1", "w"); f:write("1"); f:close(); log("saved after the edit") end
  if exists(dir .. "out/undone") and not saved2 then reaper.Main_SaveProjectEx(0, dir .. "out/after_undo.rpp", 0); saved2 = true; log("saved after ctrl+z"); reaper.Main_OnCommand(40004, 0); return end
  if now - t0 > 90 then log("timeout"); reaper.Main_OnCommand(40004, 0); return end
  reaper.defer(step)
end
reaper.defer(step)
