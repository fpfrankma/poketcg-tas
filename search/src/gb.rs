//! Minimal binding to BizHawk 2.4.1's libgambatte.dll, one core per thread.
use std::cell::UnsafeCell;
use std::ffi::c_void;

extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(m: *mut c_void, name: *const u8) -> *mut c_void;
    fn GetCurrentProcess() -> *mut c_void;
    fn SetPriorityClass(p: *mut c_void, c: u32) -> i32;
}

pub fn low_priority() {
    unsafe {
        SetPriorityClass(GetCurrentProcess(), 0x4000);
    }
}

type Core = *mut c_void;
type ExecCb = extern "C" fn(u32, u64);
type InputCb = extern "C" fn() -> u32;

#[derive(Clone, Copy)]
pub struct Api {
    create: extern "C" fn() -> Core,
    destroy: extern "C" fn(Core),
    loadbios: extern "C" fn(Core, *const u8, u32) -> i32,
    load: extern "C" fn(Core, *const u8, u32, u32) -> i32,
    runfor: extern "C" fn(Core, *mut i16, *mut u32) -> i32,
    setinputgetter: extern "C" fn(Core, InputCb),
    setexeccallback: extern "C" fn(Core, Option<ExecCb>),
    settimemode: extern "C" fn(Core, bool),
    setrtcdivisoroffset: extern "C" fn(Core, i32),
    cpuread: extern "C" fn(Core, u16) -> u8,
    cpuwrite: extern "C" fn(Core, u16, u8),
    getregs: extern "C" fn(Core, *mut i32),
    getmemoryarea: extern "C" fn(Core, i32, *mut *mut u8, *mut i32) -> bool,
    newstatelen: extern "C" fn(Core) -> i32,
    newstatesave: extern "C" fn(Core, *mut u8, i32) -> bool,
    newstateload: extern "C" fn(Core, *const u8, i32) -> bool,
    setcgbpalette: extern "C" fn(Core, *const u32),
    blitto: extern "C" fn(Core, *mut u32, i32),
}

impl Api {
    pub fn load(path: &str) -> Api {
        let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
        unsafe {
            let m = LoadLibraryW(w.as_ptr());
            assert!(!m.is_null(), "cannot load {path}");
            macro_rules! f {
                ($n:literal) => {{
                    let p = GetProcAddress(m, concat!("gambatte_", $n, "\0").as_ptr());
                    assert!(!p.is_null(), $n);
                    std::mem::transmute(p)
                }};
            }
            Api {
                create: f!("create"),
                destroy: f!("destroy"),
                loadbios: f!("loadbios"),
                load: f!("load"),
                runfor: f!("runfor"),
                setinputgetter: f!("setinputgetter"),
                setexeccallback: f!("setexeccallback"),
                settimemode: f!("settimemode"),
                setrtcdivisoroffset: f!("setrtcdivisoroffset"),
                cpuread: f!("cpuread"),
                cpuwrite: f!("cpuwrite"),
                getregs: f!("getregs"),
                getmemoryarea: f!("getmemoryarea"),
                newstatelen: f!("newstatelen"),
                newstatesave: f!("newstatesave"),
                newstateload: f!("newstateload"),
                setcgbpalette: f!("setcgbpalette"),
                blitto: f!("blitto"),
            }
        }
    }
}

/// What the CPU did around the glitched jump (06:52fa reached through JumpToFunctionInTable).
#[derive(Clone, Default, Debug)]
pub struct Trace {
    pub prev: u32,
    pub armed: bool,
    pub credits: bool,
    /// frames since trace_on
    pub frame: u32,
    /// frame of the glitched jump, and its cycle offset in that frame
    pub arm_frame: u32,
    pub arm_c: u64,
    /// times (frame, cycle) at which every fourth timer interrupt starts its extra work, up to the glitched jump
    pub quart: Vec<(u32, u64)>,
    /// the first such time after the jump
    pub after: Option<(u32, u64)>,
}

pub struct Tls {
    pub keys: u16,
    pub polls: u32,
    pub t: Trace,
}

thread_local! {
    static TLS: UnsafeCell<Tls> = UnsafeCell::new(Tls { keys: 0, polls: 0, t: Trace {
        prev: 0, armed: false, credits: false, frame: 0, arm_frame: 0, arm_c: 0, quart: Vec::new(), after: None } });
}

pub fn tls<R>(f: impl FnOnce(&mut Tls) -> R) -> R {
    TLS.with(|t| f(unsafe { &mut *t.get() }))
}

extern "C" fn input_cb() -> u32 {
    tls(|t| {
        t.polls += 1;
        t.keys as u32
    })
}

extern "C" fn exec_cb(a: u32, c: u64) {
    tls(|s| {
        let t = &mut s.t;
        if a == 0x020D {
            if !t.armed {
                t.quart.push((t.frame, c));
            } else if t.after.is_none() {
                t.after = Some((t.frame, c));
            }
        }
        if t.armed {
            if a == 0x3911 || a == 0x57FC && (0x56B0..0x56C8).contains(&t.prev) {
                t.credits = true;
            }
        } else if a == 0x52FA && t.prev == 0x05B5 {
            t.armed = true;
            t.arm_c = c;
            t.arm_frame = t.frame;
        }
        t.prev = a;
    })
}

pub struct Gb {
    api: Api,
    h: Core,
    snd: Vec<i16>,
    pub slen: usize,
}

impl Drop for Gb {
    /// A core holds about 1.5 MB, and the search makes thousands of them.
    fn drop(&mut self) {
        (self.api.destroy)(self.h);
    }
}

pub const FRAME: u32 = 35112;

impl Gb {
    pub fn new(api: Api, boot: &[u8], rom: &[u8]) -> Gb {
        let h = (api.create)();
        assert_eq!((api.loadbios)(h, boot.as_ptr(), boot.len() as u32), 0);
        assert_eq!((api.load)(h, rom.as_ptr(), rom.len() as u32, 2), 0);
        (api.setinputgetter)(h, input_cb);
        (api.settimemode)(h, true);
        (api.setrtcdivisoroffset)(h, 0);
        let slen = (api.newstatelen)(h) as usize;
        Gb { api, h, snd: vec![0; (FRAME as usize + 4096) * 2], slen }
    }
    #[inline]
    pub fn step(&mut self, keys: u16) -> u32 {
        tls(|t| t.keys = keys & 0xFF);
        let mut n = FRAME;
        tls(|t| t.t.frame += 1);
        (self.api.runfor)(self.h, self.snd.as_mut_ptr(), &mut n);
        n
    }
    /// Run only part of a frame (samples of two T-cycles); the next step() finishes it.
    pub fn partial(&mut self, keys: u16, samples: u32) {
        tls(|t| t.keys = keys & 0xFF);
        let mut n = samples;
        if n > 0 {
            (self.api.runfor)(self.h, self.snd.as_mut_ptr(), &mut n);
        }
    }
    pub fn trace_on(&mut self) {
        tls(|t| t.t = Trace::default());
        (self.api.setexeccallback)(self.h, Some(exec_cb));
    }
    pub fn trace_off(&mut self) -> Trace {
        (self.api.setexeccallback)(self.h, None);
        tls(|t| t.t.clone())
    }
    pub fn save(&mut self) -> Vec<u8> {
        let mut v = vec![0u8; self.slen];
        assert!((self.api.newstatesave)(self.h, v.as_mut_ptr(), self.slen as i32));
        v
    }
    pub fn save_ref(&self, v: &mut Vec<u8>) {
        v.resize(self.slen, 0);
        assert!((self.api.newstatesave)(self.h, v.as_mut_ptr(), self.slen as i32));
    }
    pub fn load(&mut self, s: &[u8]) {
        assert!((self.api.newstateload)(self.h, s.as_ptr(), self.slen as i32));
    }
    /// Make picture() return the console's own 15-bit colours.
    pub fn colours(&mut self) {
        let lut: Vec<u32> = (0..32768).collect();
        (self.api.setcgbpalette)(self.h, lut.as_ptr());
    }
    /// The emulator's picture buffer, 160 x 144: the last picture, partly the one before it if the last step ended in mid-picture; red in the low five bits (see colours()).
    pub fn picture(&self) -> Vec<u16> {
        let mut b = vec![0u32; 160 * 144];
        (self.api.blitto)(self.h, b.as_mut_ptr(), 160);
        b.into_iter().map(|c| c as u16).collect()
    }
    pub fn rd(&self, a: u16) -> u8 {
        (self.api.cpuread)(self.h, a)
    }
    pub fn wr(&mut self, a: u16, v: u8) {
        (self.api.cpuwrite)(self.h, a, v)
    }
    pub fn regs(&self) -> [i32; 10] {
        let mut r = [0i32; 10];
        (self.api.getregs)(self.h, r.as_mut_ptr());
        r
    }
    pub fn wram(&self) -> &[u8] {
        self.area(2)
    }
    /// 2 = work RAM, 3 = save RAM, 5 = high RAM
    pub fn area(&self, which: i32) -> &[u8] {
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        assert!((self.api.getmemoryarea)(self.h, which, &mut p, &mut n));
        unsafe { std::slice::from_raw_parts(p, n as usize) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The interrupt just before the jump must be in the trace, however long the trace has been running.
    #[test]
    fn trace_keeps_the_last_interrupt_before_the_jump() {
        tls(|t| t.t = Trace::default());
        for f in 1..=40 {
            tls(|t| t.t.frame = f);
            exec_cb(0x020D, 100 + f as u64);
        }
        exec_cb(0x05B5, 500);
        exec_cb(0x52FA, 501);
        exec_cb(0x020D, 900);
        tls(|t| {
            assert!(t.t.armed);
            assert_eq!(t.t.quart.len(), 40);
            assert_eq!(t.t.quart.last(), Some(&(40, 140)));
            assert_eq!(t.t.after, Some((40, 900)));
        });
    }
}
