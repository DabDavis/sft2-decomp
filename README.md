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
No sound CPU yet: a stand-in answers the two things the game asks it.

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

## The rewrite (rust/ssf2t/src/game)
The game's functions, rewritten in Rust one at a time. Each file starts with a table that ties a rewrite to the address of
the original. Memory keeps the original's layout, so rewrites and originals can be mixed freely.

- `target/release/natcheck build/ssf2xjr1 SECONDS [SEED...] [only=NAME,NAME] [swap]`: a bot plays, and each time the game enters a
  rewritten function both versions run from the same state. Registers, memory and hardware accesses must agree. A seed ending
  in "v" is a two-player run. With `swap` the rewrites take the originals' place and every picture is compared with an
  untouched run's.
- `target/release/prof build/ssf2xjr1 SECONDS build/prof.txt [SEED...]` counts what is executed; `tools/fn.py` then lists functions with
  counts, callers and names (`-t`: the most costly ones, `-l`: the same without calls).
- Passed 2026-12-16: 60 rewrites, all reached, no difference over three 240 s runs (seeds 1, 2v, 3); swapped in, 28,624 pictures
  the same (seeds 4, 5v).
- Tables read relative to the program counter are encrypted with the code; the same table read through an address register is not.

## Playing (rust/play)
`cargo build --release -p play`, then `target/release/play [ROM_PREFIX] [GFX]` (default build/ssf2xjr1 and build/gfx.bin).
A window drawn with wgpu, 4:3 with sharp pixels. No sound yet. Settings are kept in ROM_PREFIX.eeprom.

- Player 1: arrows, A S D punches, Z X C kicks, 1 start, 5 coin. Player 2: I J K L, T Y U, B N M, 2 and 6.
- Game controllers: the first two play P1 and P2. X Y R1 punches, A B R2 kicks, Start, Select for a coin.
- F2 test switch, 9 service coin, P pause, Tab fast, F11 full screen, Esc quit.
- On a 60 Hz display one game frame is run per picture, so the game is 0.6% fast (the board runs at 59.64 Hz).

## Credits and license
MIT, see LICENSE. The interrupt timing follows MAME's 68000 core, and the board and picture its CPS1 and CPS2 drivers and EEPROM
device (BSD-3-Clause), and MAME is the reference
for everything here. The test suite is SingleStepTests/m68000. The game is Capcom's; this project is not affiliated with
Capcom.
