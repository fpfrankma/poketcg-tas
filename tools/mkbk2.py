"""mkbk2.py <in.mov> <out.bk2>: write a movie for BizHawk 2.4.1 (settings taken from record/4217M.bk2), then play that file back."""
import os
import sys
import zipfile

import gb

BITS = [(gb.UP, "U"), (gb.DOWN, "D"), (gb.LEFT, "L"), (gb.RIGHT, "R"), (gb.START, "S"), (gb.SELECT, "s"), (gb.B, "B"), (gb.A, "A")]


def play(movie):
    g, hits = gb.GB(gb.boot()[0]), []
    for k in movie[:-10]:
        g.step(k)
    g.on_exec(lambda addr, _: hits.append(g.frame) if addr == gb.CREDITS else None)
    for k in movie[-10:]:
        g.step(k)
    g.on_exec(None)
    return g.cycles, bool(hits)


movie = gb.load_movie(sys.argv[1])
cycles, reached = play(movie)
assert reached, "this movie does not reach the credits"
record = zipfile.ZipFile(os.path.join(gb.ROOT, "record", "4217M.bk2"))
header = []
for line in record.read("Header.txt").decode("utf-8-sig").splitlines():
    key = line.split(" ", 1)[0]
    new = {"Author": "AI-assisted (search program), based on TASVideos movie 4217M", "CycleCount": cycles, "rerecordCount": 0}
    header.append(f"{key} {new[key]}" if key in new else line)
note = ["AI-assisted: found by a computer search written and run by an AI assistant; not played by hand.",
        f"{len(movie)} frames, {cycles} cycles; TASVideos movie 4217M has 10583 frames, 368703573 cycles.",
        "Same goal, route and glitch as 4217M; parts of its input are reused. No reset, no save corruption."]
log = ["[Input]", "LogKey:#Up|Down|Left|Right|Start|Select|B|A|Power|"]
log += ["|" + "".join(c if k & bit else "." for bit, c in BITS) + ".|" for k in movie] + ["[/Input]"]
with zipfile.ZipFile(sys.argv[2], "w", zipfile.ZIP_DEFLATED) as z:
    for name, lines in (("Header.txt", header), ("Comments.txt", note), ("Subtitles.txt", [""]), ("Input Log.txt", log)):
        z.writestr(name, "".join(x + "\r\n" for x in lines))
    z.writestr("SyncSettings.json", record.read("SyncSettings.json"))
back = gb.load_movie(sys.argv[2])
assert back == movie and play(back) == (cycles, True)
print(f"{sys.argv[2]}: {len(back):,} frames, {cycles:,} cycles, reaches the credits")
