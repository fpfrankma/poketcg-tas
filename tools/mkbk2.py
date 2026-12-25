"""mkbk2.py <in.mov> <out.bk2>: write a movie for BizHawk 2.4.1 (settings taken from record/4217M.bk2), then play that file back.

The author and the first comment line describe the movie in this repository. For another one, set AUTHOR and NOTE.
"""
import os
import sys
import zipfile

import gb

BITS = [(gb.UP, "U"), (gb.DOWN, "D"), (gb.LEFT, "L"), (gb.RIGHT, "R"), (gb.START, "S"), (gb.SELECT, "s"), (gb.B, "B"), (gb.A, "A")]
AUTHOR = os.environ.get("AUTHOR", "AI-assisted (search program), based on TASVideos movie 4217M")
NOTE = os.environ.get("NOTE", "AI-assisted: found by a computer search written and run by an AI assistant; not played by hand.")


def play(movie):
    g, first = gb.play(movie, gb.boot()[0])
    cycles = g.cycles
    g.close()
    return cycles, first


gb.need(len(sys.argv) == 3, "usage: mkbk2.py <in.mov> <out.bk2>")
movie = gb.load_movie(sys.argv[1])
gb.need(not any(k & gb.POWER for k in movie), "this movie presses Power, which the search program does not know")
cycles, first = play(movie)
gb.need(first is not None, "this movie does not reach the credits")
gb.need(first == len(movie), f"the credits start in frame {first}: cut the {len(movie) - (first or 0)} frames after it")
record = zipfile.ZipFile(os.path.join(gb.ROOT, "record", "4217M.bk2"))
header = []
for line in record.read("Header.txt").decode("utf-8-sig").splitlines():
    key = line.split(" ", 1)[0]
    new = {"Author": AUTHOR, "CycleCount": cycles, "rerecordCount": 0}
    header.append(f"{key} {new[key]}" if key in new else line)
note = [NOTE,
        f"{len(movie)} frames, {cycles} cycles; TASVideos movie 4217M has 10583 frames, 368703573 cycles.",
        "Same goal, route and glitch as 4217M; parts of its input are reused. No reset, no save corruption."]
log = ["[Input]", "LogKey:#Up|Down|Left|Right|Start|Select|B|A|Power|"]
log += ["|" + "".join(c if k & bit else "." for bit, c in BITS) + ".|" for k in movie] + ["[/Input]"]
with zipfile.ZipFile(sys.argv[2], "w", zipfile.ZIP_DEFLATED) as z:
    for name, lines in (("Header.txt", header), ("Comments.txt", note), ("Subtitles.txt", [""]), ("Input Log.txt", log)):
        z.writestr(name, "".join(x + "\r\n" for x in lines))
    z.writestr("SyncSettings.json", record.read("SyncSettings.json"))
back = gb.load_movie(sys.argv[2])
gb.need(back == movie and play(back) == (cycles, first), f"{sys.argv[2]} does not play back like {sys.argv[1]}")
print(f"{sys.argv[2]}: {len(back):,} frames, {cycles:,} cycles, reaches the credits")
