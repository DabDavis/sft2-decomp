local dbg=manager.machine.debugger; if dbg then dbg:command("trace "..os.getenv("TR")..",maincpu,noloop"); dbg.execution_state="run" else print("no debugger") end
local m=manager.machine
local ports={} 
for tag,p in pairs(m.ioport.ports) do for name,f in pairs(p.fields) do ports[name]=f end end
local out=os.getenv("OUT"); local n=0; math.randomseed(7)
local names={"P1 Up","P1 Down","P1 Left","P1 Right","P1 Button 1","P1 Button 2","P1 Button 3","P1 Button 4","P1 Button 5","P1 Button 6"}
local l=io.open(out..".ports","w"); for k,_ in pairs(ports) do l:write(k,"\n") end l:close()
local function set(k,v) if ports[k] then ports[k]:set_value(v) end end
emu.register_frame_done(function() n=n+1
 local s=n-1500
 if s>0 then set("Coin 1",(s<300 and s%40<6) and 1 or 0); set("1 Player Start",(s>320 and s%200<6) and 1 or 0)
  if s>400 and n%5==0 then for _,k in ipairs(names) do set(k,math.random()<0.3 and 1 or 0) end end end
 if n%600==0 then m.video:snapshot() end
end)
