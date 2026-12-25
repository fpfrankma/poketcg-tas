mod gb;
mod explore;
use gb::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const THREADS: usize = 10;

fn read(p: &str) -> Vec<u8> {
    std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e} (run this from the project root, after tools/setup.py)"))
}

/// The keys of a .mov: two bytes per frame.
fn movie(p: &str) -> Vec<u16> {
    let b = read(p);
    let m: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    // this also catches a .bk2, which is a zip file, and presses of Power, which the search does not know
    if b.len() % 2 != 0 || m.iter().any(|&k| k > 0xff) {
        panic!("{p} is not a .mov of this project");
    }
    m
}

/// Is an on/off option set? 0 and an empty value mean off.
fn on(name: &str) -> bool {
    std::env::var(name).map_or(false, |x| !x.is_empty() && x != "0")
}

/// The output argument, checked before the work starts: its folder has to exist.
fn output(a: &[String], i: usize) -> &str {
    let f = a.get(i).unwrap_or_else(|| panic!("{}: the output name is missing", a[1]));
    let dir = std::path::Path::new(f).parent().filter(|d| !d.as_os_str().is_empty());
    if dir.map_or(false, |d| !d.is_dir()) {
        panic!("{f}: there is no such folder");
    }
    f
}

struct Env {
    api: Api,
    rom: Vec<u8>,
    rec: Vec<u16>,
}

impl Env {
    fn new() -> Env {
        Env {
            api: Api::load("vendor/bizhawk-2.4.1/dll/libgambatte.dll"),
            rom: read("rom/poketcg.gbc"),
            rec: movie("work/record.mov"),
        }
    }
    fn gb(&self, phase: usize) -> Gb {
        Gb::new(self.api, &read(&format!("work/boot_{phase:02}.bin")), &self.rom)
    }
}

fn parallel<T: Sync, R: Send>(jobs: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<(usize, R)>> = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..THREADS.min(jobs.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= jobs.len() {
                    break;
                }
                let r = f(&jobs[i]);
                out.lock().unwrap().push((i, r));
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// A set of movies: count, then length and keys of each.
fn movies(f: &str) -> Vec<Vec<u16>> {
    let b = read(f);
    let bad = || -> ! { panic!("{f} is not a set of movies (.all), or it is cut off") };
    let u = |o: usize| b.get(o..o + 4).map_or_else(|| bad(), |x| u32::from_le_bytes(x.try_into().unwrap()) as usize);
    let mut o = 4;
    let v = (0..u(0)).map(|_| {
        let n = u(o);
        let v = b.get(o + 4..o + 4 + 2 * n).unwrap_or_else(|| bad()).chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        o += 4 + 2 * n;
        v
    }).collect();
    if o != b.len() {
        bad();
    }
    v
}

/// The states at the ends of many movies; movies that begin alike are played only once up to where they part.
fn ends(env: &Env, ms: &[Vec<u16>]) -> Vec<Vec<u8>> {
    let mut idx: Vec<usize> = (0..ms.len()).collect();
    idx.sort_by(|&a, &b| ms[a].cmp(&ms[b]));
    let chunks: Vec<&[usize]> = idx.chunks((ms.len() / (THREADS * 3)).max(8)).collect();
    let mut res: Vec<(usize, Vec<u8>)> = parallel(&chunks, |c| {
        let mut g = env.gb(0);
        let mut marks: Vec<(usize, Vec<u8>)> = vec![(0, g.save())];
        let mut out = vec![];
        let mut prev: &[u16] = &[];
        for &i in c.iter() {
            let m = &ms[i];
            let same = m.iter().zip(prev).take_while(|(a, b)| a == b).count();
            while marks.last().unwrap().0 > same {
                marks.pop();
            }
            let (at, st) = marks.last().unwrap();
            let at = *at;
            g.load(st);
            for (j, &k) in m[at..].iter().enumerate() {
                let f = at + j;
                // a mark where the previous movie parts from this one, and now and then on the way
                if f > at && (f == same || f % 1024 == 0 || f > 9800 && f % 64 == 0) {
                    marks.push((f, g.save()));
                }
                g.step(k);
            }
            out.push((i, g.save()));
            prev = m;
        }
        out
    }).into_iter().flatten().collect();
    res.sort_by_key(|x| x.0);
    res.into_iter().map(|x| x.1).collect()
}

/// Play `keys` from `base` untouched: (frames up to and including the jump, cycles from the jump to the every-fourth timer
/// interrupt, credits reached). The cycles are the last such interrupt before the jump plus one period.
fn natural(g: &mut Gb, base: &[u8], keys: &[u16]) -> Option<(usize, i64, bool)> {
    measured(g, base, keys).map(|x| (x.0, x.1, x.2))
}

/// The same, and the cycles to the interrupt that really came, if the game was still there to see it.
fn measured(g: &mut Gb, base: &[u8], keys: &[u16]) -> Option<(usize, i64, bool, Option<i64>)> {
    g.load(base);
    g.trace_on();
    let mut start = vec![0u64];
    for &k in keys.iter().chain([0u16; 5].iter()) {
        let n = g.step(k);
        start.push(start.last().unwrap() + 2 * n as u64);
        if tls(|t| t.t.armed && t.t.frame >= t.t.arm_frame + 3 || t.t.credits) {
            break;
        }
    }
    let t = g.trace_off();
    if !t.armed {
        return None;
    }
    let at = |f: u32, c: u64| start[f as usize - 1] as i64 + c as i64;
    let jump = at(t.arm_frame, t.arm_c);
    let last = t.quart.iter().map(|q| at(q.0, q.1)).filter(|&q| q < jump).last()?;
    Some((t.arm_frame as usize, last + 69632 - jump, t.credits, t.after.map(|q| at(q.0, q.1) - jump)))
}

/// What tune compares: the game without the buttons held and the timer's position, and whether the timer handler is at work.
struct Still(u64, u64, bool);
impl Still {
    fn of(g: &Gb) -> Still {
        Still(explore::sig_still(g), explore::screen(g), explore::in_timer(g))
    }
    /// Is g the same game as the unedited run, which goes on through `want` with `keys`? While either of them is inside the timer
    /// handler they cannot be compared; then the next frames decide. Plays on in g.
    fn same(g: &mut Gb, want: &[Still], keys: &[u16]) -> bool {
        for (i, w) in want.iter().enumerate() {
            let s = Still::of(g);
            if (s.0, s.1) == (w.0, w.1) {
                return true;
            }
            if !s.2 && !w.2 {
                return false;
            }
            g.step(keys[i]);
        }
        false
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code)]
enum Ctx {
    Run,
    Text,
    YesNo,
    DeckMenu,
    ArenaList,
    BenchList,
    PlayMenu,
    DuelMenu,
    AaronFirst,
}

impl Ctx {
}

fn main() {
    low_priority();
    let a: Vec<String> = std::env::args().collect();
    let env = Env::new();
    match a[1].as_str() {
        // phase <movie...>: replay whole movies ending in the jump; where the timer interrupt falls after it
        "phase" => {
            let ms: Vec<Vec<u16>> = a[2..].iter().map(|f| if f == "record" { env.rec.clone() } else { movie(f) }).collect();
            for (f, n) in a[2..].iter().zip(parallel(&ms, |m| {
                let mut g = env.gb(0);
                let c = m.len().saturating_sub(14);
                m[..c].iter().for_each(|&k| { g.step(k); });
                let st = g.save();
                measured(&mut g, &st, &m[c..]).map(|x| (c + x.0, x.1, x.2, x.3))
            })) {
                match n {
                    Some((n, at, credits, seen)) => println!("{f}: jump in frame {n}, interrupt at {at} (measured {}), credits {credits}", seen.map_or("nothing".to_string(), |x| x.to_string())),
                    None => println!("{f}: no jump in the last 14 frames"),
                }
            }
        }
        // race <from> <to> <width> <slack> <out file> [log every]: beat the record's own inputs between two of its frames
        "race" => {
            let file = output(&a, 6);
            explore::SETT.store(on("SETT"), Ordering::Relaxed);
            explore::PHASE.store(on("PHASE"), Ordering::Relaxed);
            explore::EDIT.store(on("EDIT"), Ordering::Relaxed);
            explore::CARDS.store(on("CARDS"), Ordering::Relaxed);
            let (from, to): (usize, usize) = (a[2].parse().unwrap(), a[3].parse().unwrap());
            let (width, slack): (usize, usize) = (a[4].parse().unwrap(), a[5].parse().unwrap());
            let mut g = env.gb(0);
            let refm = std::env::var("REF").map_or(env.rec.clone(), |f| movie(&f));
            // REF: another movie to follow instead of the 2020 one. Only here: the other modes and the frame numbers in find.sh are tied to it
            // START: a whole movie whose end corresponds to the reference's frame <from>, or a set of them (.all)
            let pres: Vec<Vec<u16>> = std::env::var("START").map_or(vec![refm[..from].to_vec()], |f| if f.ends_with(".all") { movies(&f) } else { vec![movie(&f)] });
            // CUTDEAL: the movies are complete; use them up to the final shuffle only (<from> must be 10371, the frame before it)
            let mut pres = pres;
            if on("CUTDEAL") {
                assert!(from == 10371);
                pres = parallel(&pres, |p| {
                    let mut g = env.gb(0);
                    let mut last = 0u8;
                    for (i, &k) in p.iter().enumerate() {
                        g.step(k);
                        let c = g.rd(0xCACC);
                        if i > 10300 && c.wrapping_sub(last) >= 0x40 {
                            return p[..i].to_vec();
                        }
                        last = c;
                    }
                    panic!("no shuffle");
                });
                pres.sort();
                pres.dedup();
            }
            let start: Vec<explore::Racer> = ends(&env, &pres).into_iter().zip(&pres).map(|(st, p)| explore::Racer { st, path: p.clone(), prog: from, since: from }).collect();
            // COUNT: only starts with this random count; of equal game states with the same timer position one is enough
            let want = std::env::var("COUNT").ok().map(|c| u8::from_str_radix(&c, 16).unwrap());
            let ids = parallel(&start, |n| {
                let mut g = env.gb(0);
                g.load(&n.st);
                (g.rd(0xCACC), n.path.len(), explore::until_timer(&g), explore::sig_still(&g))
            });
            let mut had = std::collections::HashSet::new();
            let start: Vec<explore::Racer> = start.into_iter().zip(ids).filter(|(_, id)| want.map_or(true, |w| w == id.0) && (want.is_none() || had.insert(*id))).map(|x| x.0).collect();
            if on("SHOWSTARTS") {
                let mut g = env.gb(0);
                let mut m: BTreeMap<(usize, u32), usize> = BTreeMap::new();
                for n in &start {
                    g.load(&n.st);
                    *m.entry((n.path.len(), explore::until_timer(&g))).or_insert(0) += 1;
                }
                println!("starts by length and timer: {:?}", m.iter().map(|(k, v)| (k.0, k.1, *v)).collect::<Vec<_>>());
            }
            let pre: Vec<u16> = vec![];
            println!("{} starts", start.len());
            let t0 = std::time::Instant::now();
            let num = |n: &str, d: i64| std::env::var(n).map_or(d, |x| x.parse().unwrap());
            let o = explore::RaceOpt { salt: (num("SALT", 0) as u64).wrapping_mul(0xA24BAED4963EE407), threads: THREADS, width, slack: slack as i64, surplus: num("SURPLUS", 3) as i32,
                log: a.get(7).map_or(0, |x| x.parse().unwrap()), extra: num("EXTRA", 0) as usize,
                jitter: num("JITTER", 0) as usize, full: num("KEYS", 0) > 0, per_slot: num("SLOT", 1 << 30) as usize };
            let multi = num("MULTI", 0) as u64;
            let rf = explore::reference(&env, &refm, from, to);
            let w = if multi == 0 { explore::race(&env, &rf, &refm, from, to, start, &o) } else {
                // many small independent races, each on one thread with its own seed and its own draw of STARTS starts
                let per = num("STARTS", 1 << 30) as usize;
                let (sref, seed) = (&start, num("SALT", 0) as u64);
                let all = parallel(&(0..multi).collect::<Vec<u64>>(), |&i| {
                    let mut r = Rng((seed * 100003 + i + 1).wrapping_mul(0x9E3779B97F4A7C15));
                    let mut idx: Vec<usize> = (0..sref.len()).collect();
                    (0..idx.len()).for_each(|k| { let q = k + (r.next() % (idx.len() - k) as u64) as usize; idx.swap(k, q); });
                    idx.truncate(per);
                    let o = explore::RaceOpt { salt: r.next(), threads: 1, ..o.clone() };
                    let w = explore::race(&env, &rf, &refm, from, to, idx.iter().map(|&k| sref[k].clone()).collect(), &o);
                    println!("  race {i}: {} arrivals, quickest {:?}, {:?}", w.len(), w.iter().map(|n| n.path.len()).min(), t0.elapsed());
                    w
                });
                let mut had = std::collections::HashSet::new();
                let mut w: Vec<explore::Racer> = all.into_iter().flatten().filter(|n| had.insert(n.path.clone())).collect();
                w.sort_by_key(|n| n.path.len());
                w
            };
            // both counted from power-on
            println!("record {to} frames, race {:?} frames, {} winners, {:?}", w.first().map(|n| n.path.len()), w.len(), t0.elapsed());
            // every arrival, for later use: count, then length and keys of each
            let mut all: Vec<u8> = (w.len() as u32).to_le_bytes().to_vec();
            for n in &w {
                all.extend(((pre.len() + n.path.len()) as u32).to_le_bytes());
                pre.iter().chain(&n.path).for_each(|k| all.extend(k.to_le_bytes()));
            }
            std::fs::write(format!("{file}.all"), all).unwrap();
            // the glitch itself, untouched: play the rest of the reference after 0, 1, 2... idle frames while that still beats it
            if on("AIM") {
                let tail: Vec<u16> = refm[to..].to_vec();
                let shots = parallel(&w, |n| {
                    let mut g = env.gb(0);
                    let len = pre.len() + n.path.len();
                    (0..20usize).filter(|i| len + i + tail.len() < refm.len()).filter_map(|i| {
                        let keys: Vec<u16> = vec![0; i].into_iter().chain(tail.iter().copied()).collect();
                        natural(&mut g, &n.st, &keys).map(|r| (len + r.0, r.1, r.2, i)).filter(|r| r.0 < refm.len())
                    }).collect::<Vec<_>>()
                });
                let mut l: Vec<(usize, i64, bool, usize, usize)> = shots.iter().enumerate().flat_map(|(j, v)| v.iter().map(move |r| (r.0, r.1, r.2, r.3, j))).collect();
                l.sort();
                let mut phases: Vec<i64> = l.iter().map(|x| x.1).collect();
                phases.sort();
                phases.dedup();
                let mut by: BTreeMap<usize, Vec<i64>> = BTreeMap::new();
                l.iter().for_each(|x| by.entry(x.0).or_default().push(x.1));
                for (k, v) in by.iter_mut() {
                    v.sort();
                    v.dedup();
                    println!("  {k} frames: {} positions, {:?}", v.len(), v.iter().step_by((v.len() / 12).max(1)).collect::<Vec<_>>());
                }
                println!("{} shots faster than the reference, {} different timer positions, {} reach the credits", l.len(), phases.len(), l.iter().filter(|x| x.2).count());
                let mut near = l.clone();
                near.sort_by_key(|x| (x.1 - 925).abs());
                for x in l.iter().filter(|x| x.2).take(5).chain(near.iter().take(5)) {
                    println!("  {} frames, interrupt at {}, credits {}, idle {}, arrival {}", x.0, x.1, x.2, x.3, x.4);
                }
                for (q, x) in l.iter().filter(|x| x.2).take(5).enumerate() {
                    let n = &w[x.4];
                    let m: Vec<u16> = pre.iter().chain(&n.path).copied().chain(vec![0; x.3]).chain(tail.iter().copied()).chain(std::iter::repeat(0)).take(x.0).collect();
                    std::fs::write(format!("{file}.win{q}"), m.iter().flat_map(|k| k.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
                }
            }
            // length, random count and timer position of every arrival
            if on("LIST") {
                let t: String = w.iter().map(|n| { g.load(&n.st); format!("{} {:02x} {}\n", n.path.len(), g.rd(0xCACC), explore::until_timer(&g)) }).collect();
                std::fs::write(format!("{file}.txt"), t).unwrap();
            }
            // quickest arrival for every random count (and Aaron's deck)
            let mut tab: BTreeMap<(u8, u8), (usize, usize)> = BTreeMap::new();
            for n in &w {
                g.load(&n.st);
                let e = tab.entry((g.rd(0xCACC), g.rd(0xD695))).or_insert((n.path.len(), 0));
                e.1 += 1;
            }
            println!("{}", tab.iter().map(|(k, v)| format!("{:02x}/{}@{}x{}", k.0, k.1, v.0, v.1)).collect::<Vec<_>>().join(" "));
            if let Some(n) = w.first() {
                let out = n.path.clone();
                println!("written: {} keys, calls {:02x}", out.len(), { g.load(&n.st); g.rd(0xCACC) });
                std::fs::write(file, out.iter().flat_map(|k| k.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
            }
        }
        // enders <set.all> <width> <slack> <limit> <out>: from every distinct arrival at the final deal (record frame 10371, right count)
        // race the ending on its own and fire the glitch. Of arrivals with the same length and timer position only the first is used, or
        // with ALL=1 one for every game state. Writes the movies that reach the credits, and all endings (<out>.all)
        "enders" => {
            let file = output(&a, 6);
            if format!("{file}.all") == a[2] {
                panic!("the output {file}.all would replace the input");
            }
            explore::PHASE.store(true, Ordering::Relaxed);
            explore::CARDS.store(true, Ordering::Relaxed);
            let (width, slack, limit): (usize, i64, usize) = (a[3].parse().unwrap(), a[4].parse().unwrap(), a[5].parse().unwrap());
            let num = |n: &str, d: usize| std::env::var(n).map_or(d, |x| x.parse().unwrap());
            let (jitter, slot, extra) = (num("JITTER", 0), num("SLOT", 6), num("EXTRA", 2));
            let refm = env.rec.clone();
            let ms = movies(&a[2]);
            let mut g = env.gb(0);
            let mut had = std::collections::HashSet::new();
            let mut starts: Vec<(usize, u32, Vec<u8>, &Vec<u16>)> = vec![];
            for (st, m) in ends(&env, &ms).into_iter().zip(&ms) {
                g.load(&st);
                let t = explore::until_timer(&g);
                if g.rd(0xCACC) == 0xcb && had.insert((m.len(), t, if num("ALL", 0) > 0 { explore::sig_still(&g) } else { 0 })) {
                    starts.push((m.len(), t, st, m));
                }
            }
            starts.sort_by_key(|x| (x.0, x.1));
            println!("{} distinct starts", starts.len());
            let rf = explore::reference(&env, &refm, 10371, 10575);
            let tail: Vec<u16> = refm[10575..].to_vec();
            let t0 = std::time::Instant::now();
            let wins = std::sync::atomic::AtomicUsize::new(0);
            let numbered: Vec<_> = starts.iter().enumerate().collect();
            let all: Vec<Vec<Vec<u16>>> = parallel(&numbered, |&(start, (len, t, st, m))| {
                let mut g = env.gb(0);
                let o = explore::RaceOpt { salt: *t as u64, threads: 1, width, slack, surplus: 3, log: 0, extra, jitter, full: false, per_slot: slot };
                let w = explore::race(&env, &rf, &refm, 10371, 10575, vec![explore::Racer { st: st.clone(), path: vec![], prog: 10371, since: 10371 }], &o);
                let mut out: BTreeMap<(usize, i64), (bool, Vec<u16>)> = BTreeMap::new();
                for n in &w {
                    for i in 0..30usize {
                        if len + n.path.len() + i + tail.len() > limit {
                            break;
                        }
                        let keys: Vec<u16> = vec![0; i].into_iter().chain(tail.iter().copied()).collect();
                        if let Some(r) = natural(&mut g, &n.st, &keys) {
                            let total = len + n.path.len() + r.0;
                            if total <= limit {
                                // the jump can come in a frame after the last key. Of equal shots, keep one that reaches the credits
                                let e = out.entry((total, r.1)).or_default();
                                if e.1.is_empty() || r.2 && !e.0 {
                                    *e = (r.2, m.iter().chain(&n.path).copied().chain(keys).chain(std::iter::repeat(0)).take(total).collect());
                                }
                            }
                        }
                    }
                }
                if !out.is_empty() {
                    println!("{len} {t} {}", out.iter().map(|(k, x)| format!("{}:{}{}", k.0, k.1, if x.0 { "!" } else { "" })).collect::<Vec<_>>().join(" "));
                }
                // named after the start and the shot, so that the same search gives the same names
                for (i, (k, x)) in out.iter().filter(|x| x.1.0).enumerate() {
                    wins.fetch_add(1, Ordering::Relaxed);
                    let name = format!("{file}{start}_{i}.mov");
                    std::fs::write(&name, x.1.iter().flat_map(|k| k.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
                    println!("CREDITS {} frames, interrupt at {}: {name}", k.0, k.1);
                }
                out.into_values().map(|x| x.1).collect()
            });
            let all: Vec<Vec<u16>> = all.into_iter().flatten().collect();
            let mut b: Vec<u8> = (all.len() as u32).to_le_bytes().to_vec();
            for m in &all {
                b.extend((m.len() as u32).to_le_bytes());
                m.iter().for_each(|k| b.extend(k.to_le_bytes()));
            }
            std::fs::write(format!("{file}.all"), b).unwrap();
            println!("{} shots, {} reach the credits, {:?}", all.len(), wins.into_inner(), t0.elapsed());
        }
        // tune <set.all> <reach> <candidates> <out>: arrivals at the duel menu (record frame 10575) whose timer interrupt falls within
        // <reach> cycles of 925, near the middle of the window (916 to 932): shift it into the window with harmless buttons at the screen
        // switches. FROM = first frame whose timer shifts count; buttons change from 6 frames before such a shift
        "tune" => {
            let file = output(&a, 5);
            // a harmless button changes neither the settings, the deck nor the cards
            explore::SETT.store(true, Ordering::Relaxed);
            explore::EDIT.store(true, Ordering::Relaxed);
            explore::CARDS.store(true, Ordering::Relaxed);
            let reach: i64 = a[3].parse().unwrap();
            let max: usize = a[4].parse().unwrap();
            let from: usize = std::env::var("FROM").map_or(9860, |x| x.parse().unwrap());
            let limit: usize = std::env::var("LIMIT").map_or(10582, |x| x.parse().unwrap());
            let cap: usize = std::env::var("CAP").map_or(400, |x| x.parse().unwrap());
            const AIM: i64 = 925;
            let set = movies(&a[2]);
            let tail: Vec<u16> = env.rec[10575..].to_vec();
            let shots: Vec<Vec<(usize, i64, bool, Vec<u16>)>> = parallel(&set, |m| {
                if m.len() + tail.len() > limit {
                    return vec![];
                }
                let mut g = env.gb(0);
                m.iter().for_each(|&k| { g.step(k); });
                let st = g.save();
                (0..=limit - m.len() - tail.len()).filter_map(|i| {
                    let keys: Vec<u16> = vec![0; i].into_iter().chain(tail.iter().copied()).collect();
                    let (n, p, c) = natural(&mut g, &st, &keys)?;
                    let full: Vec<u16> = m.iter().copied().chain(keys).chain(std::iter::repeat(0)).take(m.len() + n).collect();
                    (full.len() <= limit).then_some((full.len(), p, c, full))
                }).collect()
            });
            let mut c: Vec<(usize, i64, bool, Vec<u16>)> = shots.into_iter().flatten().collect();
            c.sort_by_key(|x| ((x.1 - AIM).abs(), x.0, x.1, !x.2));
            c.dedup_by_key(|x| (x.1, x.0));
            println!("{} arrivals, {} candidates, nearest {:?}", set.len(), c.len(), c.iter().take(12).map(|x| (x.0, x.1, x.2)).collect::<Vec<_>>());
            c.retain(|x| (x.1 - AIM).abs() <= reach);
            let mut wins = 0;
            for (n, p, ok, m) in c.iter().take(max) {
                let t0 = std::time::Instant::now();
                // the screen switches of this movie
                let mut g = env.gb(0);
                let (mut last, mut runs) = (0u32, Vec::<(usize, usize, u32)>::new());
                for (i, &k) in m[..m.len() - 8].iter().enumerate() {
                    g.step(k);
                    let t = explore::until_timer(&g);
                    let d = (last + 2 * 139264 - 1184 - t) % 139264;
                    if i >= from && d != 0 {
                        match runs.last_mut() {
                            // a window opens 6 frames before its shift and must not reach into the shift before
                            Some(r) if i <= r.1 + 6 => { r.1 = i; r.2 = (r.2 + d) % 139264; }
                            _ => runs.push((i, i, d)),
                        }
                    }
                    last = t;
                }
                runs.retain(|r| r.2 > 8 && r.2 < 139256);
                // starts of the windows, checkpoints in between
                let win: Vec<usize> = runs.iter().map(|r| r.0.saturating_sub(6)).collect();
                if win.is_empty() {
                    println!("{n} frames at {p} {ok}: no screen switch from frame {from} on, nothing to change");
                    continue;
                }
                let mut cp = vec![];
                let mut g = env.gb(0);
                // what the game looks like before every frame from the first window on
                let mut still = vec![];
                for (i, &k) in m.iter().enumerate() {
                    if win.contains(&i) {
                        cp.push((g.save(), explore::until_timer(&g)));
                    }
                    if i >= win[0] {
                        still.push(Still::of(&g));
                    }
                    g.step(k);
                }
                // is an edited run, now before frame i, still the same game?
                let same = |g: &mut Gb, i: usize| Still::same(g, &still[i - win[0]..(i + 4 - win[0]).min(still.len())], &m[i..]);
                let mut states: Vec<(Vec<u8>, Vec<u16>, u32)> = vec![(cp[0].0.clone(), m[..win[0]].to_vec(), cp[0].1)];
                let mut won = None;
                let mut sizes = vec![];
                for q in 0..win.len() {
                    let end = if q + 1 < win.len() { win[q + 1] } else { m.len() };
                    let stop = (runs[q].1 + 2).min(end);
                    // which single changes give another timing
                    let masks: Vec<u16> = (0..=255u16).filter(|k| k & 0x30 != 0x30 && k & 0xC0 != 0xC0 && k & 0x0F != 0x0F).collect();
                    let jobs: Vec<usize> = (win[q]..(runs[q].1 + 1).min(win[q] + 14).min(end)).collect();
                    let edits: Vec<Vec<(u32, Vec<(usize, u16)>)>> = parallel(&jobs, |&j| {
                        let mut g = env.gb(0);
                        g.load(&cp[q].0);
                        m[win[q]..j].iter().for_each(|&k| { g.step(k); });
                        let st = g.save();
                        let mut out: BTreeMap<u32, Vec<(usize, u16)>> = BTreeMap::new();
                        // the movie's own key first, then keys that contain it, then the rest
                        let mut ks = masks.clone();
                        ks.sort_by_key(|&k| (k != m[j], k & m[j] != m[j], (k ^ m[j]).count_ones()));
                        for &k in &ks {
                            g.load(&st);
                            g.step(k);
                            m[j + 1..stop].iter().for_each(|&k| { g.step(k); });
                            let t = explore::until_timer(&g);
                            if same(&mut g, stop) {
                                let e = out.entry(t).or_default();
                                if e.len() < 3 {
                                    e.push((j, k));
                                }
                            }
                        }
                        out.into_iter().collect()
                    });
                    let mut opts: BTreeMap<u32, Vec<(usize, u16)>> = BTreeMap::new();
                    edits.into_iter().flatten().for_each(|(t, e)| { opts.entry(t).or_default().extend(e); });
                    // the unchanged movie needs only one entry; for every other timing a few different ways
                    let own = opts.iter().find(|(_, v)| v.iter().any(|e| m[e.0] == e.1)).map(|(t, _)| *t);
                    let nt = opts.len();
                    let opts: Vec<(usize, u16)> = opts.into_iter().flat_map(|(t, mut v)| {
                        v.sort_by_key(|e| (m[e.0] != e.1, (m[e.0] ^ e.1).count_ones(), e.0));
                        v.truncate(if Some(t) == own { 1 } else { 5 });
                        v
                    }).collect();
                    let jobs: Vec<(usize, usize)> = (0..states.len()).flat_map(|i| (0..opts.len()).map(move |j| (i, j))).collect();
                    let sref = &states;
                    let res = parallel(&jobs, |&(i, j)| {
                        let mut keys: Vec<u16> = m[win[q]..end].to_vec();
                        keys[opts[j].0 - win[q]] = opts[j].1;
                        let mut g = env.gb(0);
                        if q + 1 < win.len() {
                            g.load(&sref[i].0);
                            keys.iter().for_each(|&k| { g.step(k); });
                            let (t, st) = (explore::until_timer(&g), g.save());
                            if !same(&mut g, end) {
                                return None;
                            }
                            Some((st, sref[i].1.iter().copied().chain(keys).collect::<Vec<u16>>(), t, false))
                        } else {
                            let r = natural(&mut g, &sref[i].0, &keys)?;
                            Some((vec![], sref[i].1.iter().copied().chain(keys).collect::<Vec<u16>>(), (r.1.max(0)) as u32, r.2))
                        }
                    });
                    let mut next: Vec<(Vec<u8>, Vec<u16>, u32, bool)> = res.into_iter().flatten().collect();
                    if let Some(x) = next.iter().find(|x| x.3) {
                        won = Some(x.1.clone());
                    }
                    let goal = if q + 1 < win.len() { cp[q + 1].1 as i64 + 2 * (AIM - p) } else { AIM };
                    next.sort_by_key(|x| ((x.2 as i64 - goal).abs(), x.2));
                    next.dedup_by_key(|x| x.2);
                    next.truncate(cap);
                    // normal-speed cycles everywhere; until_timer counts at double speed
                    let unit = if q + 1 < win.len() { 2 } else { 1 };
                    sizes.push((nt, next.len(), next.first().map_or(0, |x| (x.2 as i64 - goal) / unit)));
                    states = next.into_iter().map(|x| (x.0, x.1, x.2)).collect();
                    if states.is_empty() {
                        break;
                    }
                }
                let end = won.map_or("no".to_string(), |x| {
                    let file = format!("{file}{wins}.mov");
                    std::fs::write(&file, x.iter().flat_map(|k| k.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
                    wins += 1;
                    format!("CREDITS {} frames: {file}", x.len())
                });
                println!("{n} frames at {p} {ok}: (choices, timings, distance to goal) {sizes:?} {:?} {end}", t0.elapsed());
            }
            println!("{wins} movies reach the credits");
        }
        // tsweep <set.all> <step> <width> <slack> <max ending>: research only. From one arrival at the final deal (record frame 10371,
        // right count) force the music timer to every position, race the ending, and list which positions reach the glitch in how many
        // frames and how many cycles after the jump the timer interrupt then comes. Positions are normal-speed cycles: asked for, measured
        "tsweep" => {
            explore::PHASE.store(true, Ordering::Relaxed);
            explore::CARDS.store(true, Ordering::Relaxed);
            let (step, width, slack, longest): (u64, usize, i64, usize) = (a[3].parse().unwrap(), a[4].parse().unwrap(), a[5].parse().unwrap(), a[6].parse().unwrap());
            assert!(step > 0, "the step must be 1 or more");
            let refm = env.rec.clone();
            let mut set = movies(&a[2]);
            set.sort_by_key(|m| m.len());
            let mut g = env.gb(0);
            let m = set.iter().find(|m| { g = env.gb(0); m.iter().for_each(|&k| { g.step(k); }); g.rd(0xCACC) == 0xcb }).unwrap().clone();
            let st = g.save();
            println!("start: {} frames, timer {}", m.len(), explore::until_timer(&g));
            let rf = explore::reference(&env, &refm, 10371, 10575);
            let tail: Vec<u16> = refm[10575..].to_vec();
            let (lo, hi) = (std::env::var("LO").map_or(0, |x| x.parse().unwrap()), std::env::var("HI").map_or(69632, |x| x.parse().unwrap()));
            let pos: Vec<u64> = (0..).map(|i| lo + i * step).take_while(|&t| t < hi).collect();
            let t0 = std::time::Instant::now();
            let res = parallel(&pos, |&t| {
                let mut g = env.gb(0);
                g.load(&st);
                // t: normal-speed cycles from this frame boundary to the next every-fourth interrupt
                let (j, rem) = (t / 17408, t % 17408);
                let steps = (rem / 128).min(130);
                g.partial(0, ((rem - steps * 128) / 2) as u32);
                g.wr(0xFF04, 0);
                if steps == 0 {
                    // due at once: do what the overflow does, reload the timer and ask for the interrupt
                    let (reload, asked) = (g.rd(0xFF06), g.rd(0xFF0F));
                    g.wr(0xFF05, reload);
                    g.wr(0xFF0F, asked | 4);
                } else {
                    g.wr(0xFF05, (256 - steps as i32) as u8);
                }
                g.wr(0xCAC3, ((4 - j) % 4) as u8);
                g.step(0);
                let real = (explore::until_timer(&g) + 1184) % 139264;
                let o = explore::RaceOpt { salt: t, threads: 1, width, slack, surplus: 3, log: 0, extra: 2, jitter: 0, full: false, per_slot: 6 };
                let w = explore::race(&env, &rf, &refm, 10372, 10575, vec![explore::Racer { st: g.save(), path: vec![0], prog: 10371, since: 10372 }], &o);
                let mut out: Vec<(usize, i64, bool)> = w.iter().flat_map(|n| {
                    let mut v = vec![];
                    for i in 0..12usize {
                        if n.path.len() + i + 7 > longest {
                            break;
                        }
                        let keys: Vec<u16> = vec![0; i].into_iter().chain(tail.iter().copied()).collect();
                        if let Some(r) = natural(&mut g, &n.st, &keys) {
                            v.push((n.path.len() + r.0, r.1, r.2));
                        }
                    }
                    v
                }).filter(|x| x.0 <= longest).collect();
                out.sort();
                out.dedup();
                println!("{t} {} {}", real / 2, out.iter().map(|x| format!("{}:{}{}", x.0, x.1, if x.2 { "!" } else { "" })).collect::<Vec<_>>().join(" "));
            });
            println!("{} positions, {:?}", res.len(), t0.elapsed());
        }
        // tailkeys <movie> <frames>: every other key in one of the last frames of a movie that ends in the jump: how the timer's landing moves
        "tailkeys" => {
            let m = movie(&a[2]);
            let back: usize = a[3].parse().unwrap();
            let c = m.len().checked_sub(back).unwrap_or_else(|| panic!("the movie has only {} frames", m.len()));
            let mut g = env.gb(0);
            m[..c].iter().for_each(|&k| { g.step(k); });
            let st = g.save();
            let own = natural(&mut g, &st, &m[c..]).unwrap_or_else(|| panic!("no jump, or no timer interrupt before it, in the last {back} frames: try more"));
            println!("own: {own:?}");
            let masks: Vec<u16> = (0..=255u16).filter(|k| k & 0x30 != 0x30 && k & 0xC0 != 0xC0 && k & 0x0F != 0x0F).collect();
            let rows = parallel(&(0..back).collect::<Vec<_>>(), |&j| {
                let mut g = env.gb(0);
                let mut out: BTreeMap<(usize, i64, bool), Vec<u16>> = BTreeMap::new();
                for &k in &masks {
                    let mut keys = m[c..].to_vec();
                    keys[j] = k;
                    if let Some(r) = natural(&mut g, &st, &keys) {
                        out.entry(r).or_default().push(k);
                    }
                }
                out
            });
            for (j, r) in rows.iter().enumerate() {
                println!("frame {} key {}: {}", c + j, m[c + j], r.iter().map(|(k, v)| format!("{}:{}{}x{}(e.g. {})", k.0 as i64 - own.0 as i64, k.1, if k.2 { "!" } else { "" }, v.len(), v[0])).collect::<Vec<_>>().join(" "));
            }
        }
        // splice <out> <piece...>: pieces are <from>-<to> of the record, or movie files; checks the end against record frame CHECK
        "splice" => {
            let file = output(&a, 2);
            let mut m: Vec<u16> = vec![];
            for p in &a[3..] {
                match p.split_once('-').and_then(|(x, y)| Some((x.parse::<usize>().ok()?, y.parse::<usize>().ok()?))) {
                    Some((x, y)) => m.extend(&env.rec[x..y]),
                    None => m.extend(movie(p)),
                }
            }
            explore::EDIT.store(true, Ordering::Relaxed);
            explore::SETT.store(true, Ordering::Relaxed);
            let end: usize = std::env::var("CHECK").expect("set CHECK to the record frame at which the pieces end").parse().unwrap();
            explore::CARDS.store(end > 10357, Ordering::Relaxed);
            let r = parallel(&[&env.rec[..end], &m[..]], |k| {
                let mut g = env.gb(0);
                k.iter().for_each(|&k| { g.step(k); });
                (explore::screen(&g), g.rd(0xCACC), explore::until_timer(&g))
            });
            println!("{} frames for {end}: same screen, deck and settings {}, calls {:02x} vs {:02x}, timer {} vs {}", m.len(), r[0].0 == r[1].0, r[1].1, r[0].1, r[1].2, r[0].2);
            std::fs::write(file, m.iter().flat_map(|k| k.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        }
        // list <set.all> <out.txt>: length, random count and timer position at the end of every movie
        "list" => {
            let file = output(&a, 3);
            let ms = movies(&a[2]);
            let mut g = env.gb(0);
            let t: String = ends(&env, &ms).iter().zip(&ms).map(|(st, m)| { g.load(st); format!("{} {:02x} {}\n", m.len(), g.rd(0xCACC), explore::until_timer(&g)) }).collect();
            std::fs::write(file, t).unwrap();
        }
        // film <set.all> <tail> <after> <out.bin>: pictures of the last <tail> frames of every movie and <after> idle frames beyond
        "film" => {
            let file = output(&a, 5);
            let ms = movies(&a[2]);
            let (tail, after): (usize, usize) = (a[3].parse().unwrap(), a[4].parse().unwrap());
            let cut: Vec<Vec<u16>> = ms.iter().map(|m| m[..m.len() - tail].to_vec()).collect();
            let jobs: Vec<(Vec<u8>, &Vec<u16>)> = ends(&env, &cut).into_iter().zip(&ms).collect();
            let v = parallel(&jobs, |(st, m)| {
                let mut g = env.gb(0);
                g.load(st);
                // after loading: a saved state brings its own colour table
                g.colours();
                let mut o: Vec<u8> = vec![];
                for &k in m[m.len() - tail..].iter().chain(std::iter::repeat(&0).take(after)) {
                    g.step(k);
                    g.picture().iter().for_each(|c| o.extend(c.to_le_bytes()));
                }
                o
            });
            std::fs::write(file, v.concat()).unwrap();
            println!("{} movies x {} pictures", ms.len(), tail + after);
        }
        x => panic!("unknown mode {x}"),
    }
}
