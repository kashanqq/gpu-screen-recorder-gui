-- Add to your Hyprland Lua config (e.g. conf/keybindings/gsr.lua, then require it).
-- The daemon starts itself on first key press; to get the tray icon at login
-- also start it on launch:
hl.on("hyprland.start", function() hl.exec_cmd("gsr-daemon") end)

hl.bind("ALT + F9",  hl.dsp.exec_cmd("gsr-ctl toggle"),   { description = "Start/stop screen recording" })
hl.bind("ALT + F10", hl.dsp.exec_cmd("gsr-ctl save"),     { description = "Save replay buffer" })
hl.bind("ALT + Z",   hl.dsp.exec_cmd("gsr-ctl settings"), { description = "Recorder settings" })
