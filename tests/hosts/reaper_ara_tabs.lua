-- Two projects open at once (REAPER's project tabs), Kotone (VST3 + ARA) on a track in each: the first with
-- take.wav and take2.wav, the second with take3.wav (copies of the take). The first tab's Kotone window is opened
-- (PE_TAB=2: the second's; scripted on a virtual screen, REAPER closes that one again before it is drawn); the plug-in
-- log's "ara: menu" line must name only the files of the instance's own project.
local dir = os.getenv("PE_TEST_DIR") .. "/"
local function log(s) local f = io.open(dir .. "out/lua.log", "a"); f:write(os.date("%H:%M:%S ") .. s .. "\n"); f:close() end
local function project(files, show)
  local proj = reaper.EnumProjects(-1)
  reaper.InsertTrackAtIndex(0, true); local tr = reaper.GetTrack(proj, 0)
  reaper.SetOnlyTrackSelected(tr)
  for i, f in ipairs(files) do
    reaper.SelectAllMediaItems(proj, false)
    reaper.SetEditCurPos((i - 1) * 10, false, false); reaper.InsertMedia(dir .. f, 0)
  end
  local fx = reaper.TrackFX_AddByName(tr, "VST3: Kotone", false, -1)
  log("project with " .. reaper.CountMediaItems(proj) .. " item(s), fx " .. fx)
  if show then reaper.TrackFX_Show(tr, math.max(fx, 0), 3) end
  return proj
end
local p1 = project({"take.wav", "take2.wav"}, os.getenv("PE_TAB") ~= "2")
reaper.Main_OnCommand(40859, 0) -- new project tab
local p2 = project({"take3.wav"}, os.getenv("PE_TAB") == "2")
log("tabs " .. tostring(p1 ~= p2))
local t0 = reaper.time_precise()
local function step()
  local t = reaper.time_precise() - t0
  if t < 6 then reaper.defer(step) return end
  log("done")
  -- (the projects were never saved: quitting would ask; reaper.sh ends REAPER when the done file is there)
  local f = io.open(dir .. "out/ara_tabs.done", "w"); f:close()
end
reaper.defer(step)
