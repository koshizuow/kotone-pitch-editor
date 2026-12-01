-- REAPER test of the Pitch Editor plug-in (CLAP and VST3), by offline renders (no audio device needed): two tracks
-- with the take, the plug-in on each; render with Capture on (captured), Capture off (the take made), the project
-- saved, render again (the take played in place: the same sound), the windows opened; waits for screenshots, quits.
local dir = os.getenv ("PE_TEST_DIR") .. "/"  -- holds take.wav; results go to out/
local function log(s)
  local f = io.open(dir .. "out/lua.log", "a"); f:write(os.date("%H:%M:%S ") .. s .. "\n"); f:close()
end
local function exists(p) local f = io.open(p, "r"); if f then f:close() return true end return false end
log("start " .. reaper.GetAppVersion() .. " resource " .. reaper.GetResourcePath())
local n, found = 0, {}
while true do
  local ok, name = reaper.EnumInstalledFX(n)
  if not ok then break end
  n = n + 1
  if name:find("Pitch Editor") then found[#found + 1] = name end
end
log("installed FX " .. n .. "; ours: " .. table.concat(found, " | "))
local tr = {}
for i = 0, 1 do
  reaper.InsertTrackAtIndex(i, true)
  tr[i + 1] = reaper.GetTrack(0, i)
  reaper.SetOnlyTrackSelected(tr[i + 1])
  reaper.SetEditCurPos(0, false, false)
  reaper.InsertMedia(dir .. "take.wav", 0)
end
local names = { "CLAP: Pitch Editor", "VST3: Pitch Editor" }
local fx = {}
for i = 1, 2 do
  fx[i] = reaper.TrackFX_AddByName(tr[i], names[i], false, -1)
  local _, name = reaper.TrackFX_GetFXName(tr[i], math.max(fx[i], 0), "")
  log(names[i] .. " -> " .. fx[i] .. " (" .. tostring(name) .. "), params " .. reaper.TrackFX_GetNumParams(tr[i], math.max(fx[i], 0)))
end
local function render(name)
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", dir .. "out", true)
  reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", name, true)
  reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true)   -- the whole project
  reaper.GetSetProjectInfo(0, "RENDER_SETTINGS", 0, true)     -- the master mix
  reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
  reaper.GetSetProjectInfo(0, "RENDER_CHANNELS", 2, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", "evaw", true) -- WAV
  local t = reaper.time_precise()
  reaper.Main_OnCommand(42230, 0) -- render, using the most recent settings, closing the dialog
  log(string.format("rendered %s in %.1f s: %s", name, reaper.time_precise() - t, tostring(exists(dir .. "out/" .. name .. ".wav"))))
end
-- one track at a time renders each format alone: solo
local function solo(i) for k = 1, 2 do reaper.SetMediaTrackInfo_Value(tr[k], "I_SOLO", k == i and 1 or 0) end end
for i = 1, 2 do if fx[i] >= 0 then reaper.TrackFX_SetParam(tr[i], fx[i], 0, 1) end end
log("capture on: " .. reaper.TrackFX_GetParam(tr[1], math.max(fx[1], 0), 0) .. " " .. reaper.TrackFX_GetParam(tr[2], math.max(fx[2], 0), 0))
solo(1); render("clap_capture")
solo(2); render("vst3_capture")
for i = 1, 2 do if fx[i] >= 0 then reaper.TrackFX_SetParam(tr[i], fx[i], 0, 0) end end
log("capture off")
local phase, t0 = "settle", reaper.time_precise()
local function step()
  local now = reaper.time_precise()
  if phase == "settle" then
    if now - t0 > 2 then
      reaper.Main_SaveProjectEx(0, dir .. "out/test.rpp", 0)
      log("saved")
      solo(1); render("clap_played")
      solo(2); render("vst3_played")
      solo(0)
      for i = 1, 2 do if fx[i] >= 0 then reaper.TrackFX_Show(tr[i], fx[i], 3) end end
      log("windows shown")
      phase, t0 = "analyse", now
    end
  elseif phase == "analyse" then
    if now - t0 > 25 then
      local f = io.open(dir .. "out/ready", "w"); f:write("ready"); f:close()
      log("ready for screenshots")
      phase, t0 = "shots", now
    end
  elseif phase == "shots" then
    if exists(dir .. "out/shots_done") or now - t0 > 60 then
      log("quit")
      for i = 1, 2 do if fx[i] >= 0 then reaper.TrackFX_Show(tr[i], fx[i], 2) end end
      reaper.Main_SaveProjectEx(0, dir .. "out/test.rpp", 0)
      reaper.Main_OnCommand(40004, 0)
      return
    end
  end
  reaper.defer(step)
end
reaper.defer(step)
