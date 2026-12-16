-- MAME script for `frames`: writes to OUT every read of the players' inputs ("R", address, mask, value) and
-- every picture ("P", 384x224 32-bit pixels), in order, while PLAY presses the buttons.
local out=io.open(os.getenv("OUT"),"wb"); out:setvbuf("full",1<<20)
local space=manager.machine.devices[":maincpu"].spaces["program"]
tap=space:install_read_tap(0x804000,0x804021,"in",function(o,d,m) out:write("R",string.pack("<I4I2I2",o,m&0xffff,d&0xffff)) end)
local screen=manager.machine.screens[":screen"]
dofile(os.getenv("PLAY"))
emu.register_frame_done(function() out:write("P",(screen:pixels())) end)
stop=emu.add_machine_stop_notifier(function() out:close() end)
