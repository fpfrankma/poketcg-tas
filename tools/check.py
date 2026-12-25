"""check.py <movie.bk2 | movie.mov>...: play whole movies from power-on and report frames, time and when the credits start.

Needs rom/poketcg.gbc and vendor/bizhawk-2.4.1/ (see the README). PICTURE=out.png saves the screen two seconds after the end.
"""
import os
import sys

import gb

rom, name = gb.boot()
for path in sys.argv[1:]:
    movie = gb.load_movie(path)
    g, first = gb.play(movie, rom)
    if first is None:
        end = "the credits do NOT start"
    elif first == len(movie):
        end = "credits start in the last frame"
    else:
        end = f"credits start in frame {first:,}, {len(movie) - first:,} before the end"
    print(f"{path}: {len(movie):,} frames, {g.cycles:,} cycles, {g.cycles / gb.CLOCK:.2f} s, {end} ({name})")
    if os.environ.get("PICTURE"):
        for _ in range(120):
            g.step(0)
        g.screenshot(os.environ["PICTURE"])
    g.close()
