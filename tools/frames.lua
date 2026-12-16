-- MAME script for `frames`: writes to OUT every read of the players' inputs ("R", address, mask, value) and
-- every picture ("P", 384x224 32-bit pixels) and write to the sound chip ("Q", register, value, microseconds), in order, while PLAY presses the buttons.
local out=io.open(os.getenv("OUT"),"wb"); out:setvbuf("full",1<<20)
local space=manager.machine.devices[":maincpu"].spaces["program"]
tap=space:install_read_tap(0x804000,0x804021,"in",function(o,d,m) out:write("R",string.pack("<I4I2I2",o,m&0xffff,d&0xffff)) end)
local latch=0
qtap=manager.machine.devices[":audiocpu"].spaces["program"]:install_write_tap(0xd000,0xd002,"q",function(o,d,m)
 if o==0xd000 then latch=latch&0xff|d<<8 elseif o==0xd001 then latch=latch&0xff00|d
 else out:write("Q",string.pack("<I2I2I4",d,latch,math.floor(manager.machine.time:as_double()*1e6))) end end)
local screen=manager.machine.screens[":screen"]
dofile(os.getenv("PLAY"))
emu.register_frame_done(function() out:write("P",(screen:pixels())) end)
stop=emu.add_machine_stop_notifier(function() out:close() end)
