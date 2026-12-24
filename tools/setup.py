"""setup.py: check the files you supply and prepare work/ for the search program."""
import hashlib
import os

import gb

RECORD = os.path.join(gb.ROOT, "record", "4217M.bk2")
for path, what in ((gb.ROM, "your own copy of the game (USA)"), (gb.DLL, "BizHawk 2.4.1, unpacked"),
                   (RECORD, "the published movie 4217M from TASVideos (.bk2)")):
    if not os.path.exists(path):
        raise SystemExit(f"missing: {os.path.relpath(path, gb.ROOT)} = {what}")
assert hashlib.sha1(open(gb.ROM, "rb").read()).hexdigest() == gb.ROM_SHA1, "wrong version of the game"
movie = gb.load_movie(RECORD)
assert len(movie) == 10583, f"4217M has 10,583 frames, this file has {len(movie):,}"
work = os.path.join(gb.ROOT, "work")
os.makedirs(work, exist_ok=True)
keys = b"".join(k.to_bytes(2, "little") for k in movie)
open(os.path.join(work, "record.mov"), "wb").write(keys)
open(os.path.join(work, "boot_00.bin"), "wb").write(gb.make_boot(16694, 185 * 17556))
print("ready: work/record.mov and work/boot_00.bin written")
