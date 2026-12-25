# Pokémon Trading Card Game in 2:55.78

An AI-assisted, tool-assisted run of **Pokémon Trading Card Game** (Game Boy Color, USA). It goes from power-on to the credits two frames faster than the fastest published run, which had stood since June 2020.

![Photo finish: both runs side by side in slow motion](media/finish.gif)

| | frames | emulated cycles | time |
|---|---|---|---|
| [TASVideos 4217M](https://tasvideos.org/4217M) (2020) | 10,583 | 368,703,573 | 2:55.81 |
| **[`movie/poketcg-10581.bk2`](movie/poketcg-10581.bk2)** | **10,581** | **368,633,946** | **2:55.78** |

Emulated cycles are BizHawk's unit, 2,097,152 a second. The clock cycles further down are half as long.

Same rules as the 2020 run: no resets, no save corruption. It uses the same route and glitch and reuses parts of that run's input, so most of the credit belongs to its author. The last two frames came from a computer search written and run by an AI assistant. Nobody played this by hand, and it is not submitted to TASVideos.

## What happens in the run

1. Race through the intro, the practice duel and the talking.
2. Pick a starter deck, then edit it so that its card data doubles as program code.
3. Start one duel and press the right buttons. The game jumps into memory it should never run, slides through the cards and lands in the credits.

## Why two frames were hard

The slide only reaches the credits if the game's music timer interrupts it at the right moment: the music routine has to start **916 to 932 clock cycles after the jump, a window of about 4 millionths of a second**. Saving one frame moves that moment by 592 cycles, so a faster run misses by default, and the game hangs or carries on without credits.

Apart from that steady drift, the timer only shifts against the picture while the screen is off, during screen changes. So the search has to be fast *and* arrive with the timer in the right place:

- **Race:** follow the 2020 run screen by screen, keeping the fastest inputs. The search runs many small independent races instead of one big one, so that they arrive with different timers.
- **Endings:** from every distinct arrival at the final deal, race the last seconds and fire the glitch. The cards dealt are always the same; what differs is the frame and the timer.
- **Tune:** take the near misses and nudge the timer with harmless button presses.

About 880 different arrivals went through the ending. The closest one that was fast enough landed on cycle 912, four short. Tuning moved it to 916.

The glitch can only fire at moments 0.017 s apart, about one frame, and this run uses the second one before the 2020 run's. The next would need about one more frame; no search has reached it yet.

## Watch it

Open the `.bk2` in [BizHawk 2.4.1](https://github.com/TASEmulators/BizHawk/releases/tag/2.4.1) with your own copy of the game (SHA-1 `0F8670A583255CFF3E5B7CA71B5D7454D928FC48`) and the Game Boy Color boot ROM.

## Check it

`tools/check.py` plays the whole movie on BizHawk's own emulator core and reports the frame in which the credits code first runs. That takes about half a minute. It needs Windows, Python 3 and two things of yours:

- `rom/poketcg.gbc`: your copy of the game
- `vendor/bizhawk-2.4.1/`: BizHawk 2.4.1, unpacked

```
python tools/check.py movie/poketcg-10581.bk2
```

```
movie/poketcg-10581.bk2: 10,581 frames, 368,633,946 cycles, 175.78 s, credits start in the last frame (stand-in boot ROM)
```

The stand-in boot ROM takes exactly as long as the real one. Put the real one at `firmware/cgb_boot.bin` and it is used instead; the counts are the same. The 2020 movie plays back to its published cycle count in the same setup. What has not been tried yet is playback in the BizHawk window itself.

## Search for a faster one

This also needs Rust, Git Bash (not the `bash` of WSL) and the 2020 movie, saved as `record/4217M.bk2`.

```
python tools/setup.py
cd search && cargo build --release && cd ..
bash search/find.sh
```

It looks for a movie of at most 10,580 frames, one less than the movie here, and stops at the first one it finds. To search for another of the same length, run `LIMIT=10581 bash search/find.sh`.

Two modes of the search program show the numbers above. `search/target/release/tcgsearch.exe phase record` prints on which cycle after the jump a movie's music routine starts (928 for the 2020 run; for a `.mov` give its name). That is the figure used here, counted on from the interrupt before the jump; the measured one next to it can differ by a few cycles. `tsweep` tries other timer positions.

| path | what it does |
|---|---|
| `search/src/explore.rs` | the race: runs many inputs side by side, merges equal game states, keeps the fastest |
| `search/src/main.rs` | the steps: `race`, `enders`, `tune`, plus a few for studying the timer |
| `search/src/gb.rs` | drives the emulator core and traces the glitch |
| `tools/` | check a movie, write a `.bk2`, prepare the search |

## Credits

- The author of [TASVideos 4217M](https://tasvideos.org/4217M), for the route, the glitch setup and much of the input ([their notes](https://tasvideos.org/6776S) are worth reading), and the earlier runs it builds on.
- [pret/poketcg](https://github.com/pret/poketcg), the disassembly that made the game readable.
- [BizHawk](https://github.com/TASEmulators/BizHawk) and Gambatte, the emulator.

The code is MIT licensed. No game files are included. Pokémon belongs to Nintendo, Creatures and GAME FREAK; this is an unaffiliated fan project.
