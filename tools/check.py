"""check.py <movie.bk2 | movie.mov>...: play whole movies from power-on and report frames, time and when the credits start.

Needs rom/poketcg.gbc and vendor/bizhawk-2.4.1/ (see the README). PICTURE=out.png saves the screen two seconds after the end;
with several movies the files are out-1.png, out-2.png and so on. The exit status is 1 if any movie does not reach the credits, or takes another
number of cycles than its .bk2 says.
"""
import os
import sys

import gb

gb.need(len(sys.argv) > 1, "usage: check.py <movie.bk2 | movie.mov>...")
rom, name = gb.boot()
failed = 0
for number, path in enumerate(sys.argv[1:], 1):
    movie = gb.load_movie(path)
    g, first = gb.play(movie, rom)
    if first is None:
        end = "the credits do NOT start"
        failed += 1
    elif first == len(movie):
        end = "credits start in the last frame"
    else:
        end = f"credits start in frame {first:,}, {len(movie) - first:,} before the end"
    print(f"{path}: {len(movie):,} frames, {g.cycles:,} cycles, {g.cycles / gb.CLOCK:.2f} s, {end} ({name})")
    claimed = gb.claimed_cycles(path)
    if claimed not in (None, g.cycles):
        print(f"{path}: the file says {claimed:,} cycles")
        failed += 1
    if os.environ.get("PICTURE"):
        for _ in range(120):
            g.step(0)
        base, ext = os.path.splitext(os.environ["PICTURE"])
        g.screenshot(base + (f"-{number}" if len(sys.argv) > 2 else "") + ext)
    g.close()
sys.exit(1 if failed else 0)
