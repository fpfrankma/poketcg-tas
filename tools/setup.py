"""setup.py: check the files you supply and prepare work/ for the search program. Plays the 2020 movie once, about half a minute."""
import os

import gb

RECORD = os.path.join(gb.ROOT, "record", "4217M.bk2")
for path, what in ((gb.ROM, "your own copy of the game (USA)"), (gb.DLL, "BizHawk 2.4.1, unpacked"),
                   (RECORD, "the published movie 4217M from TASVideos (.bk2)")):
    if not os.path.exists(path):
        raise SystemExit(f"missing: {os.path.relpath(path, gb.ROOT)} = {what}")
gb.need(gb.sha1(gb.ROM) == gb.ROM_SHA1, "rom/poketcg.gbc is not the USA version")
gb.need(gb.sha1(gb.DLL) == gb.DLL_SHA1, "vendor/bizhawk-2.4.1/dll/libgambatte.dll is not the one from BizHawk 2.4.1")
movie = gb.load_movie(RECORD)
gb.need(len(movie) == 10583, f"4217M has 10,583 frames, this file has {len(movie):,}")
g, first = gb.play(movie, gb.boot()[0])
gb.need(first == len(movie) and g.cycles == 368703573, f"4217M should reach the credits in its last frame after 368,703,573 cycles; "
        f"here: credits in frame {first}, {g.cycles:,} cycles")
g.close()
work = os.path.join(gb.ROOT, "work")
os.makedirs(work, exist_ok=True)
keys = b"".join(k.to_bytes(2, "little") for k in movie)
open(os.path.join(work, "record.mov"), "wb").write(keys)
open(os.path.join(work, "boot_00.bin"), "wb").write(gb.make_boot(16694, 185 * 17556))
print("4217M plays back as published")
print("ready: work/record.mov and work/boot_00.bin written")
