"""Drive BizHawk 2.4.1's own Game Boy core (libgambatte.dll) from Python.

The console starts with a boot ROM. make_boot() writes a stand-in that takes exactly as long as the real one and hands over the
same registers except for the zero flag, so the real file is not needed. If firmware/cgb_boot.bin exists, boot() uses that instead.
"""
import ctypes as C
import hashlib
import json
import os
import struct
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DLL = os.path.join(ROOT, "vendor", "bizhawk-2.4.1", "dll", "libgambatte.dll")
DLL_SHA1 = "d06cf15530abdb4bc2bb436adf65325b343a7070"      # from BizHawk-2.4.1.zip; the search reads fixed places in its saved states
ROM = os.path.join(ROOT, "rom", "poketcg.gbc")
ROM_SHA1 = "0f8670a583255cff3e5b7ca71b5d7454d928fc48"
REAL_BOOT = os.path.join(ROOT, "firmware", "cgb_boot.bin")
REAL_BOOT_SHA1 = "1293d68bf9643bc4f36954c1e80e38f39864528d"
CREDITS = 0x3911        # address of the game's credits code
CLOCK = 2097152         # emulator cycles per second
FRAME = 35112

A, B, SELECT, START, RIGHT, LEFT, UP, DOWN = 1, 2, 4, 8, 16, 32, 64, 128
POWER = 256
LOG_ORDER = [UP, DOWN, LEFT, RIGHT, START, SELECT, B, A, POWER]
LOG_KEY = "LogKey:#Up|Down|Left|Right|Start|Select|B|A|Power|"
# the BizHawk settings that GB below plays with; a movie made with others would run differently there
SYNC = {"ConsoleMode": 0, "GBACGB": True, "MulticartCompat": False, "RealTimeRTC": False, "RTCDivisorOffset": 0, "EqualLengthFrames": False}

INPUT_CB = C.CFUNCTYPE(C.c_uint32)
MEM_CB = C.CFUNCTYPE(None, C.c_uint32, C.c_uint64)


def need(ok, message):
    """Stop with a message unless ok. Not an assert, because python -O leaves those out."""
    if not ok:
        raise SystemExit("error: " + message)


def sha1(path):
    with open(path, "rb") as f:
        return hashlib.sha1(f.read()).hexdigest()


def _load():
    need(os.path.exists(DLL), "vendor/bizhawk-2.4.1/ is missing: BizHawk 2.4.1, unpacked")
    need(sha1(DLL) == DLL_SHA1, "vendor/bizhawk-2.4.1/dll/libgambatte.dll is not the one from BizHawk 2.4.1")
    d = C.CDLL(DLL)
    p = C.c_void_p
    sig = {
        "create": (p, []), "destroy": (None, [p]),
        "load": (C.c_int, [p, C.c_char_p, C.c_uint32, C.c_uint32]),
        "loadbios": (C.c_int, [p, C.c_char_p, C.c_uint32]),
        "runfor": (C.c_int, [p, p, C.POINTER(C.c_uint32)]),
        "blitto": (None, [p, p, C.c_int]),
        "reset": (None, [p]),
        "setinputgetter": (None, [p, INPUT_CB]),
        "setexeccallback": (None, [p, p]),
        "settimemode": (None, [p, C.c_bool]),
        "setrtcdivisoroffset": (None, [p, C.c_int]),
        "getregs": (None, [p, C.POINTER(C.c_int)]),
        "cpuread": (C.c_uint8, [p, C.c_uint16]),
        "cpuwrite": (None, [p, C.c_uint16, C.c_uint8]),
        "iscgb": (C.c_bool, [p]),
        "setcgbpalette": (None, [p, p]),
        "getmemoryarea": (C.c_bool, [p, C.c_int, C.POINTER(p), C.POINTER(C.c_int)]),
        "newstatelen": (C.c_int, [p]),
        "newstatesave": (C.c_bool, [p, p, C.c_int]),
        "newstateload": (C.c_bool, [p, p, C.c_int]),
    }
    for name, (res, args) in sig.items():
        f = getattr(d, "gambatte_" + name)
        f.restype, f.argtypes = res, args
    return d


_dll = None


def dll():
    global _dll
    if _dll is None:
        _dll = _load()
    return _dll


def _delay(m):
    """Machine code that takes exactly m M-cycles (m >= 40). Clobbers A, B, D, E."""
    out = bytearray()
    inner_full = 65536 * 7 - 1          # dec de / ld a,d / or e / jr nz with de = 0
    outer_iter = 3 + inner_full + 1 + 3  # ld de,0 ... dec b / jr nz
    n = (m - 30) // outer_iter
    if n > 0:
        n = min(n, 255)
        out += bytes([0x06, n, 0x11, 0, 0, 0x1B, 0x7A, 0xB3, 0x20, 0xFB, 0x05, 0x20, 0xF5])
        m -= 2 + n * outer_iter - 1
    k = (m - 3 + 1) // 7
    if k > 0:
        k = min(k, 65535)
        out += bytes([0x11, k & 255, k >> 8, 0x1B, 0x7A, 0xB3, 0x20, 0xFB])
        m -= 3 + k * 7 - 1
    assert 0 <= m < 40, m
    return bytes(out) + b"\x00" * m


def make_boot(before_lcd, lcd_on_m):
    """before_lcd: M-cycles before the LCD is switched on; lcd_on_m: M-cycles after that."""
    c = bytearray([0x31, 0xFE, 0xFF])                       # ld sp,$fffe
    c += bytes([0x3E, 0x80, 0xE0, 0x4C])                    # KEY0 = cartridge CGB flag
    c += _delay(before_lcd)
    c += bytes([0x3E, 0x91, 0xE0, 0x40])                    # LCD on
    c += _delay(lcd_on_m)
    c += bytes([0x01, 0x00, 0x01, 0x11, 0x56, 0xFF, 0x21, 0x0D, 0x00])
    c += bytes([0xC3, 0xFC, 0x00])                          # jp $00fc
    assert len(c) <= 0xFC, len(c)
    rom = bytearray(0x900)
    rom[:len(c)] = c
    rom[0xFC:0x100] = bytes([0x3E, 0x11, 0xE0, 0x50])       # ld a,$11 / ldh [$50],a
    return bytes(rom)


def boot():
    """(boot ROM, name): the real one if it is there, else the stand-in."""
    if os.path.exists(REAL_BOOT):
        b = open(REAL_BOOT, "rb").read()
        need(hashlib.sha1(b).hexdigest() == REAL_BOOT_SHA1, "firmware/cgb_boot.bin is not the Game Boy Color boot ROM")
        return b, "real boot ROM"
    return make_boot(16694, 185 * 17556), "stand-in boot ROM"


def claimed_cycles(path):
    """The length a .bk2 gives in its header, or None."""
    if not path.lower().endswith(".bk2"):
        return None
    for line in zipfile.ZipFile(path).read("Header.txt").decode("utf-8-sig").splitlines():
        if line.startswith("CycleCount "):
            return int(line.split()[1])


def load_movie(path):
    """One key mask per frame, from a BizHawk .bk2 or a .mov of this project (two bytes per frame)."""
    if not zipfile.is_zipfile(path):
        need(not path.lower().endswith(".bk2"), f"{path} is not a readable .bk2 file")
        b = open(path, "rb").read()
        need(len(b) % 2 == 0, f"{path} is not a .mov of this project: odd length")
        keys = list(struct.unpack(f"<{len(b) // 2}H", b))
        need(all(k < 2 * POWER for k in keys), f"{path} is not a .mov of this project: it holds buttons that do not exist")
        return keys
    z, out = zipfile.ZipFile(path), []
    need({"Input Log.txt", "SyncSettings.json"} <= set(z.namelist()), f"{path} is not a movie of BizHawk 2.4.1")
    sync = json.loads(z.read("SyncSettings.json").decode("utf-8-sig")).get("o") or {}
    other = {k: sync.get(k) for k in SYNC if sync.get(k) != SYNC[k]}
    need(not other, f"{path} was made with other settings than this tool plays with: {other}")
    for line in z.read("Input Log.txt").decode("utf-8-sig").splitlines():
        if line.startswith("LogKey:"):
            need(line.strip() == LOG_KEY, f"{path} has other input columns than a Game Boy movie of BizHawk 2.4.1: {line.strip()}")
        elif line.startswith("|"):
            need(len(line.strip().strip("|")) == len(LOG_ORDER), f"{path} has an input line with other columns: {line.strip()}")
            out.append(sum(bit for ch, bit in zip(line.strip().strip("|"), LOG_ORDER) if ch != "."))
    return out


def load_set(path):
    """The movies of an .all file."""
    b, o, out = open(path, "rb").read(), 4, []
    need(len(b) >= 4, f"{path} is not a set of movies (.all)")
    for _ in range(struct.unpack_from("<I", b, 0)[0]):
        need(o + 4 <= len(b), f"{path} is not a set of movies (.all), or it is cut off")
        n = struct.unpack_from("<I", b, o)[0]
        need(o + 4 + 2 * n <= len(b), f"{path} is not a set of movies (.all), or it is cut off")
        out.append(list(struct.unpack_from(f"<{n}H", b, o + 4)))
        o += 4 + 2 * n
    need(o == len(b), f"{path} is not a set of movies (.all): data is left over at the end")
    return out


def save_set(path, movies):
    with open(path, "wb") as f:
        f.write(struct.pack("<I", len(movies)))
        for m in movies:
            f.write(struct.pack(f"<I{len(m)}H", len(m), *m))


class GB:
    def __init__(self, boot):
        d = self.d = dll()
        self.h = d.gambatte_create()
        need(os.path.exists(ROM), "rom/poketcg.gbc is missing: your own copy of the game (USA)")
        rom = open(ROM, "rb").read()
        need(hashlib.sha1(rom).hexdigest() == ROM_SHA1, "rom/poketcg.gbc is not the USA version")
        self.keys = 0
        self.polled = 0
        r = d.gambatte_loadbios(self.h, boot, len(boot))
        if r:
            raise RuntimeError(f"loadbios {r}")
        r = d.gambatte_load(self.h, rom, len(rom), 2)
        if r:
            raise RuntimeError(f"load {r}")

        def getter():
            self.polled += 1
            return self.keys & 0xFF
        self._cb = INPUT_CB(getter)
        d.gambatte_setinputgetter(self.h, self._cb)
        d.gambatte_settimemode(self.h, True)
        d.gambatte_setrtcdivisoroffset(self.h, 0)
        lut = (C.c_uint32 * 32768)()
        for i in range(32768):
            r, gr, b = (i & 31) * 255 // 31, (i >> 5 & 31) * 255 // 31, (i >> 10 & 31) * 255 // 31
            lut[i] = 0xFF000000 | r << 16 | gr << 8 | b
        d.gambatte_setcgbpalette(self.h, lut)
        self.snd = (C.c_int16 * ((FRAME + 4096) * 2))()
        self.n = C.c_uint32()
        self.cycles = 0
        self.frame = 0
        self.slen = d.gambatte_newstatelen(self.h)
        self._exec = None

    def step(self, keys=0):
        """One BizHawk frame (EqualLengthFrames off). Returns True if it was a lag frame."""
        self.keys = keys
        if keys & POWER:
            self.d.gambatte_reset(self.h)
        self.polled = 0
        self.n.value = FRAME
        self.d.gambatte_runfor(self.h, self.snd, C.byref(self.n))
        self.cycles += self.n.value
        self.frame += 1
        return self.polled == 0

    def save(self):
        b = (C.c_uint8 * self.slen)()
        assert self.d.gambatte_newstatesave(self.h, b, self.slen)
        return b, self.cycles, self.frame

    def load(self, st):
        assert self.d.gambatte_newstateload(self.h, st[0], self.slen)
        self.cycles, self.frame = st[1], st[2]

    def rd(self, a):
        return self.d.gambatte_cpuread(self.h, a)

    def area(self, which):
        p, n = C.c_void_p(), C.c_int()
        assert self.d.gambatte_getmemoryarea(self.h, which, C.byref(p), C.byref(n))
        return C.string_at(p, n.value)

    def regs(self):
        r = (C.c_int * 10)()
        self.d.gambatte_getregs(self.h, r)
        return dict(zip("PC SP A B C D E F H L".split(), r))

    def on_exec(self, fn):
        self._exec = MEM_CB(fn) if fn else None
        self.d.gambatte_setexeccallback(self.h, C.cast(self._exec, C.c_void_p) if fn else None)

    def screenshot(self, path):
        """Save the picture buffer: the last picture, partly the one before it if the last step ended in mid-picture."""
        import zlib
        buf = (C.c_uint32 * (160 * 144))()
        self.d.gambatte_blitto(self.h, buf, 160)
        rows = bytearray()
        for y in range(144):
            rows.append(0)
            for x in range(160):
                v = buf[y * 160 + x]
                rows += bytes([(v >> 16) & 255, (v >> 8) & 255, v & 255])

        def ch(t, d):
            return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
        open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + ch(b"IHDR", struct.pack(">IIBBBBB", 160, 144, 8, 2, 0, 0, 0))
                               + ch(b"IDAT", zlib.compress(bytes(rows))) + ch(b"IEND", b""))

    def close(self):
        if self.h:
            self.d.gambatte_destroy(self.h)
            self.h = None


def play(movie, rom):
    """Play a whole movie from power-on: (the console, frame in which the credits code first runs, or None)."""
    g, first = GB(rom), []

    def watch(addr, _):
        if addr == CREDITS and not first:
            first.append(g.frame + 1)       # step() counts a frame when it is over
    g.on_exec(watch)
    for k in movie:
        g.step(k)
    g.on_exec(None)
    return g, first[0] if first else None
