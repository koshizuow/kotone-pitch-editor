-- the project with an edit put into the CLAP instance's state: opened, the CLAP track rendered alone
local dir = os.getenv ("PE_TEST_DIR") .. "/"  -- holds edited.rpp
local function log(s) local f = io.open(dir .. "out/lua.log", "a"); f:write(os.date("%H:%M:%S ") .. s .. "\n"); f:close() end
reaper.Main_openProject("noprompt:" .. dir .. "edited.rpp")
log("opened, tracks " .. reaper.CountTracks(0))
local t1, t2 = reaper.GetTrack(0, 0), reaper.GetTrack(0, 1)
reaper.SetMediaTrackInfo_Value(t1, "I_SOLO", 1); reaper.SetMediaTrackInfo_Value(t2, "I_SOLO", 0)
local t0 = reaper.time_precise()
local function step()
  -- the render with the edits is made on the plug-in's own thread after loading: give it time
  if reaper.time_precise() - t0 < 5 then reaper.defer(step) return end
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", dir .. "out", true)
  reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", "clap_edited", true)
  reaper.Main_OnCommand(42230, 0)
  log("rendered")
  reaper.Main_OnCommand(40004, 0)
end
reaper.defer(step)
