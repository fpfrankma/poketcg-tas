"""check.py <movie.bk2 | movie.mov>...: play whole movies from power-on and report frames, time and whether the credits start.

Needs rom/poketcg.gbc and vendor/bizhawk-2.4.1/ (see the README). PICTURE=out.png saves the screen two seconds after the end.
"""
import os
import sys

import gb

rom, name = gb.boot()
for path in sys.argv[1:]:
    movie, g, hits = gb.load_movie(path), gb.GB(rom), []
    for k in movie[:-10]:
        g.step(k)
    g.on_exec(lambda addr, _: hits.append(g.frame) if addr == gb.CREDITS else None)
    for k in movie[-10:]:
        g.step(k)
    cycles, reached = g.cycles, bool(hits)
    g.on_exec(None)
    print(f"{path}: {len(movie):,} frames, {cycles:,} cycles, {cycles / gb.CLOCK:.2f} s, "
          f"{'credits start in the last frame' if reached else 'the credits do NOT start'} ({name})")
    if os.environ.get("PICTURE"):
        for _ in range(120):
            g.step(0)
        g.screenshot(os.environ["PICTURE"])
    g.close()
