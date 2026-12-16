-- MAME script for `replay`: streams registers and cycles before every instruction (TR) and
-- the value of every read from 400000-8FFFFF in order (RD), then plays like play.lua.
local dbg=manager.machine.debugger
local cpu=manager.machine.devices[":maincpu"]
if os.getenv("SYMS") then for k,_ in pairs(cpu.state) do print("state",k) end end
rdf=io.open(os.getenv("RD"),"w"); rdf:setvbuf("full",65536)
tap=cpu.spaces["program"]:install_read_tap(0x400000,0x8fffff,"rd",function(o,d,m) rdf:write(string.format("%x %x %x\n",o,d,m)) end)
local f,a={}, {}
for i=0,7 do f[#f+1]="%x";a[#a+1]="d"..i end
for i=0,6 do f[#f+1]="%x";a[#a+1]="a"..i end
for _,n in ipairs{"sp","usp","sr","totalcycles"} do f[#f+1]="%x";a[#a+1]=n end
dbg:command('trace '..os.getenv("TR")..',maincpu,noloop,{tracelog "@%x '..table.concat(f," ")..'\\n",pc,'..table.concat(a,",")..'}')
dbg.execution_state="run"
dofile(os.getenv("PLAY"))
stopn=emu.add_machine_stop_notifier(function() rdf:close() end)
