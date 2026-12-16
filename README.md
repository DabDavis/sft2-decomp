# Super Street Fighter II Turbo decomp (CPS2)

Reverse-engineering tools for the arcade Super Street Fighter II Turbo, and a 68000 core in Rust that is checked
against MAME instruction by instruction. The aim is to name and rewrite the game's code function by function, each
rewrite checked against the original.

**No ROM data is included, and none may be committed.** You need your own copies of `ssf2xjr1` (Japan 940223) and
`ssf2t` (World 940223, its parent). Everything derived from them stays in `build/` and `ref/`, which git ignores.

Needs Rust, Python 3 with `capstone`, and MAME (0.276 used). `tools/replay.sh` looks for the ROM zips in `$ROMS`.

## Tools
- tools/dump.lua     MAME script: dump the program space (data view) and the opcodes space (decrypted view)
- tools/play.lua     MAME script: CPU trace (TR=file or fifo) with scripted coins, start and random buttons
- tools/flow.py      code follower: PREFIX [PCS]; PCS is a file of traced addresses
- tools/codemap.py  find all encrypted regions (code + inline tables) by comparing the two sets' decrypted views
- tools/dis68k.py    PREFIX START-END...: disassemble ranges of the decrypted view

build/qsound_hle/dl-1425.bin may be a zero-filled 24576-byte file if you lack the real one: MAME then starts, but
its sound means nothing.

## Known so far
- Reset at 000332. A5 = FF8000 (game state). Instructions and PC-relative reads use the decrypted view; other reads use the data view.
- Scheduler at 000228: 16 task slots of 0x20 bytes at FF0000; byte 0 is the state. 0002B0 starts a task, 00029A resumes one.
- trap #0-#14 are the kernel calls (handlers 000966-000B94).
- Code also exists above 1 MB (10FF12, 130BE0, 1531B8: animation lookups next to their tables).
- All 18,105 instructions traced in ssf2xjr1 are byte-identical at the same address in ssf2t.

## 68000 core (rust/m68k)
One instruction per step, with the real cycle counts and data-access order. `Bus::fetch` serves instructions and
PC-relative operands (decrypted view), read/write the rest (plain view). Not emulated: trace exceptions, and the
address error exception (the step returns `Fault::AddressError` instead).

Checks:
- `target/release/examples/sst ref/m68000/v1`: the SingleStepTests suite (clone github.com/SingleStepTests/m68000 into
  ref/m68000). STOP has one named exception in the runner: the suite ends inside the instruction.
- `tools/replay.sh GAME SECONDS [START FRAME] [SEED]`: plays the game in MAME and compares registers, flags and cycle
  count before every instruction. Only hardware reads (400000-8FFFFF) and the moment of each interrupt come from MAME.
- MAME's debugger symbol SP is the supervisor stack pointer, also in user mode; `pc` in a tracelog is 2 ahead.
- Passed 2026-12-15: 70 s of ssf2xjr1 (seed 7: select, two fights against Dee Jay) = 73,111,580 instructions, and 70 s of
  ssf2t (seed 11: attract with a demo fight, select) = 73,593,948 instructions.
- The program space is 4 MB: sfx.09 (tables, no code found) sits at 300000. 380000 up is empty.
- The CPU runs at about 11.8 MHz (51.63 s of 16 MHz cycles in 70 s), MAME's clock for CPS2. Level 2 interrupts come about
  59 times a second; level 4 appeared only in the ssf2xjr1 run.

## Credits and license
MIT, see LICENSE. The interrupt acknowledge timing follows MAME's 68000 core (BSD-3-Clause), and MAME is the reference
for everything here. The test suite is SingleStepTests/m68000. The game is Capcom's; this project is not affiliated with
Capcom.
