local out=os.getenv("OUT")
local cpu=manager.machine.devices[":maincpu"]
for n,_ in pairs(cpu.spaces) do print("space",n) end
for r,_ in pairs(manager.machine.memory.regions) do print("region",r) end
local function dump(sp,file)
  local f=io.open(file,"wb"); local t={}
  for a=0,0x3fffff,2 do local w=sp:read_u16(a); t[#t+1]=string.char((w>>8)&255,w&255)
    if #t==4096 then f:write(table.concat(t)); t={} end end
  f:write(table.concat(t)); f:close() end
local n=0
emu.register_frame_done(function() n=n+1
 if n==5 then dump(cpu.spaces["program"],out..".data.bin")
  if cpu.spaces["opcodes"] then dump(cpu.spaces["opcodes"],out..".op.bin") else print("no opcode space") end
  manager.machine:exit() end end)
