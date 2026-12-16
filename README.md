# Super Street Fighter II Turbo decomp (CPS2)

Reverse-engineering tools for the arcade Super Street Fighter II Turbo, and a 68000 core in Rust that is checked
against MAME instruction by instruction. The aim is to name and rewrite the game's code function by function, each
rewrite checked against the original.

**No ROM data is included, and none may be committed.** You need your own copies of `ssf2xjr1` (Japan 940223) and
`ssf2t` (World 940223, its parent). Everything derived from them stays in `build/` and `ref/`, which git ignores.

Needs Rust, Python 3 with `capstone`, and MAME (0.276 used). `tools/replay.sh` looks for the ROM zips in `build/roms`, or `$ROMS`.

## Tools
- tools/dump.lua     MAME script: dump the program space (data view) and the opcodes space (decrypted view)
- tools/play.lua     MAME script: CPU trace (TR=file or fifo) with scripted coins, start and random buttons
- tools/flow.py      code follower: PREFIX [PCS]; PCS is a file of traced addresses
- tools/codemap.py  find all encrypted regions (code + inline tables) by comparing the two sets' decrypted views
- tools/dis68k.py    PREFIX START-END...: disassemble ranges of the decrypted view

- tools/gfx.py, tools/frames.sh: see "The picture" below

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

## The board (rust/ssf2t)
`board.rs` is the CPS2 board as the 68000 sees it: memory map, object RAM banks, inputs, 93C46 EEPROM, interrupts.
The sound board goes in with `add_sound`; without it a stand-in answers the two things the game asks it.

- `tools/replay.sh` with `CHECK=lockstep` checks board and core together. The board times the interrupts and answers every
  hardware read; MAME's reads are only compared, apart from the players' inputs. Each run starts from a blank EEPROM.
- `target/release/run build/ssf2xjr1 SECONDS [SEED]` plays the game without MAME, pressing random buttons.

Facts:
- 262 lines of 64 us; a line is 755.2 CPU cycles. Power-on is the start of line 240 (vertical blank, level 2).
- Level 4 comes at the lines written to 804150 and 804152. The game uses only the second; 106 hex (262) means never.
- The sound program puts 77 in 619FFF when it is up, and the game waits for that. Commands go to 618001-618019 and
  are sent with 61801F, which the game first checks for FF (taken). Nothing else is read back from the sound CPU.
- Autovector interrupts wait for the E clock, and how late an interrupt may come before an instruction ends depends on the
  instruction (`Cpu::irq_lead`, from the microcode in MAME's m68000-sdf.cpp).
- The game fills its object list from the end of object RAM and writes no end marker.
- The EEPROM is read and formatted by 00877E and 0087DC.

## The picture (rust/ssf2t/src/video.rs)
Three tile layers and the objects, drawn as MAME does. `python3 tools/gfx.py build/roms/ssf2t.zip build/gfx.bin` makes
the graphics file (needs numpy; both sets use the same graphics).

- `tools/frames.sh GAME SECONDS [START FRAME] [SEED]` runs MAME at full speed with random buttons and compares every pixel
  of every picture. Only the players' inputs come from MAME, so it also checks the board and core, about 6 times faster
  than real time.
- Passed 2026-12-16: 35,785 pictures of ssf2xjr1 (600 s, seed 21) and 23,857 of ssf2t (400 s, seed 11), no pixel different.
- Level 4 interrupts split the screen: the lines above are drawn with the registers as they were. Colours do not split:
  the whole picture gets the palette of vertical blank. That is MAME's behaviour; a real board may differ.
- Objects shown are those latched at the vertical blank before, so they are a frame behind the layers.
- A MAME script's `screen:pixels()` at the end of a frame gives the picture before, in the current palette. Snapshots
  are right, and were used to check the palette's timing.
- Not done: the flipped screen (bit 15 of 804122).

## The sound (rust/z80, sound.rs, qsound.rs)
A Z80 at 8 MHz with an interrupt every 4 ms takes the commands from the shared RAM and plays on the QSound chip.
`python3 tools/snd.py build/roms/ssf2t.zip build/sound.bin [dl-1425.bin]` makes the sound file (both sets use the same).

- `target/release/examples/sst ref/z80/v1` runs the SingleStepTests suite for the Z80 (github.com/SingleStepTests/z80, 1.6 GB):
  1,604,000 tests, none wrong: registers, hidden ones too, memory, ports, cycles.
- `tools/frames.sh` also compares what is written to the sound chip, if build/sound.bin is there. Passed 2026-12-16: 74,400 writes in 60 s of ssf2xjr1
  (seed 21) and 99,621 in 80 s of ssf2t (seed 3, start 900), in the same order for each register. In longer runs a few hundred differ: MAME does
  not run the two CPUs in step, so once in a while a command falls on the other side of a 4 ms tick there. `CHIP=FROM:TO` lists both sides.
- `target/release/wav build/ssf2xjr1 build/sound.bin SECONDS OUT.wav [SEED]` records the sound of a random game.
- The chip follows MAME's qsoundhle.cpp. Its tables (panning, and the filters that make sounds seem to come from beside the speakers) are in
  dl-1425.bin. Without that file plain stereo panning is used; the rest is the same.
- The sound program uses pan positions 110-130, the echo (feedback 27FF, 2AB samples long) and the chip's first mode with filters 1 and 2. The ADPCM voices do get
  used, for a few sounds.

## The rewrite
The game's functions in Rust, the program that checks them against the originals, and a window to play in are in
[ssf2t-rust](https://github.com/DabDavis/ssf2t-rust). `tools/fn.py` reads the rewrites' names from a checkout next to this one.

- `target/release/prof build/ssf2xjr1 SECONDS build/prof.txt [SEED...]` counts what is executed; `tools/fn.py` then lists functions with
  counts, callers and names (`-t`: the most costly ones, `-l`: the same without calls, `-c`: rewrites with unchecked parts).

- `target/release/probe build/ssf2xjr1 SECONDS ADDR REG[,REG...] [SEED...]` shows what registers or words of memory hold each time the game
  gets to an address; `d3@` is the instruction that set d3 last.
- `tools/flow.py build/ssf2xjr1 PCS` (PCS: the addresses in prof.txt) finds more code the more play it has seen: 64,826 instructions so far.
- A SEED is a number; with "v" after it two people play, with "m" the bot makes special moves, throws and supers (41vm: both).

## Credits and license
MIT, see LICENSE. The QSound chip follows MAME's, by superctr and Valley Bell (BSD-3-Clause). The interrupt timing follows MAME's 68000 core, and the board and picture its CPS1 and CPS2 drivers and EEPROM
device (BSD-3-Clause), and MAME is the reference
for everything here. The test suites are SingleStepTests/m68000 and z80. The game is Capcom's; this project is not affiliated with
Capcom.
