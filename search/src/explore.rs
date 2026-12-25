//! Frame-by-frame search with merging of equivalent states: every way to answer prompts, not just the greedy one.
use crate::gb::*;
use crate::Env;
use std::collections::HashSet;

/// Cycles (at double speed) from the frame boundary to the next every-fourth timer interrupt, from the emulator's own saved
/// clock; a period is 139264. If the frame ends between the timer's overflow and the handler's count, the result is 34816 too large.
pub fn until_timer(g: &Gb) -> u32 {
    thread_local!(static BUF: std::cell::RefCell<Vec<u8>> = std::cell::RefCell::new(vec![]));
    BUF.with(|b| {
        let mut b = b.borrow_mut();
        g.save_ref(&mut b);
        let v = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let next = v(82854).wrapping_sub(v(82914));
        // the handler tests the counter before it adds one: extra work when it is divisible by 4
        next.wrapping_add((4 - (g.wram()[0xAC3] & 3) as u32) % 4 * 34816)
    })
}

/// Also compare the saved settings.
pub static SETT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Keep states apart that differ only in the timer's position.
pub static PHASE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the game can still tell apart: where it is (stack), joypad, cursors, random counter. Not the timer's position.
pub fn sig(g: &Gb) -> u64 {
    let mut h = 0u64;
    let mut add = |c: u8| h = (h.rotate_left(5) ^ c as u64).wrapping_mul(0x517cc1b727220a95);
    let r = g.regs();
    for x in [r[0] as u16, r[1] as u16] {
        add(x as u8);
        add((x >> 8) as u8);
    }
    let sp = r[1] as u16;
    for i in 0..40u16 {
        if (0xD000..0xDFFE).contains(&sp.wrapping_add(i)) {
            add(g.rd(sp + i));
        }
    }
    let hr = g.area(5);
    for i in [0x0F, 0x10, 0x11, 0x31, 0x18] {
        add(hr[i]);
    }
    let w = g.wram();
    // 0x1695 / 0xC19: the deck chosen for Aaron, before and after the duel is set up
    for i in [0xACA, 0xACB, 0xACC, 0xD10, 0xD19, 0x2BB, 0x2EF, 0xBDF, 0x1695, 0xC19, 0xE47, 0x1421, 0xCF2] {
        add(w[i]);
    }
    h
}

/// The saved settings (text speed, animations, skip), or zeros if SETT is off.
fn settings(g: &Gb) -> [u8; 4] {
    if SETT.load(std::sync::atomic::Ordering::Relaxed) {
        g.area(3)[6..10].try_into().unwrap()
    } else {
        [0; 4]
    }
}

/// Is the game's timer interrupt handler at work (01E6-021B, or something called from there)? The place it has reached depends on
/// the timer's position, so states that differ in nothing else look different then.
pub fn in_timer(g: &Gb) -> bool {
    let r = g.regs();
    let (pc, sp) = (r[0] as u16, r[1] as u16);
    (0x0050..0x0053).contains(&pc) || (0x01E6..=0x021B).contains(&pc) || (0xC000..0xDFE0).contains(&sp)
        && (0..12).any(|i| (0x01E7..=0x021B).contains(&u16::from_le_bytes([g.rd(sp + 2 * i), g.rd(sp + 2 * i + 1)])))
}

/// Like sig, but without the buttons held (FF8F to FF91) and FF98.
pub fn sig_still(g: &Gb) -> u64 {
    let mut h = 0u64;
    let mut add = |c: u8| h = (h.rotate_left(5) ^ c as u64).wrapping_mul(0x517cc1b727220a95);
    let r = g.regs();
    for x in [r[0] as u16, r[1] as u16] {
        add(x as u8);
        add((x >> 8) as u8);
    }
    let sp = r[1] as u16;
    for i in 0..40u16 {
        if (0xD000..0xDFFE).contains(&sp.wrapping_add(i)) {
            add(g.rd(sp + i));
        }
    }
    let hr = g.area(5);
    for i in [0x31] {
        add(hr[i]);
    }
    let w = g.wram();
    // 0x1695 / 0xC19: the deck chosen for Aaron, before and after the duel is set up
    for i in [0xACA, 0xACB, 0xACC, 0xD10, 0xD19, 0x2BB, 0x2EF, 0xBDF, 0x1695, 0xC19, 0xE47, 0x1421, 0xCF2] {
        add(w[i]);
    }
    h
}

// ---------------------------------------------------------------------------------------------------------------------
// Race against a reference movie: a beam search that follows the reference screen by screen and keeps the inputs that
// reach each of its screens earliest.

/// Also compare both players' card data (needed once the final duel is dealt).
pub static CARDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Also compare the deck being edited, card by card.
pub static EDIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the player can see and where they stand: visible tiles, map position, menu cursor.
pub fn screen(g: &Gb) -> u64 {
    let v = g.area(0);
    let w = g.wram();
    let hr = g.area(5);
    let lcdc = g.rd(0xFF40);
    let map = if lcdc & 8 != 0 { 0x1C00 } else { 0x1800 };
    let (sx, sy) = (hr[0x12] as usize, hr[0x13] as usize);
    let mut h = lcdc as u64 >> 7;
    let mut add = |c: u64| h = (h.rotate_left(5) ^ c).wrapping_mul(0x517cc1b727220a95);
    for r in 0..18 {
        let row = map + 32 * ((sy / 8 + r) % 32);
        for c in 0..20 {
            add(v[row + (sx / 8 + c) % 32] as u64);
        }
    }
    for i in 0x1330..0x1336 {
        add(w[i] as u64);
    }
    add(sx as u64);
    add(sy as u64);
    add(hr[0x31] as u64);
    if EDIT.load(std::sync::atomic::Ordering::Relaxed) {
        for i in 0xF17..0xF17 + 66 {
            add(w[i] as u64);
        }
    }
    if SETT.load(std::sync::atomic::Ordering::Relaxed) {
        settings(g).into_iter().for_each(|c| add(c as u64));
    }
    if CARDS.load(std::sync::atomic::Ordering::Relaxed) {
        for i in (0x200..0x2BC).chain(0x300..0x3BC) {
            add(w[i] as u64);
        }
    }
    h
}

#[derive(Clone)]
pub struct Racer {
    pub st: Vec<u8>,
    pub path: Vec<u16>,
    /// how far along the reference this state is, and the frame at which it got there
    pub prog: usize,
    pub since: usize,
}

struct Send0(Gb);
unsafe impl Send for Send0 {}

/// Runs f on every item, on persistent emulators.
fn spread<T: Sync, R: Send>(gbs: &mut [Send0], items: &[T], f: impl Fn(&mut Gb, &T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    if gbs.len() == 1 {
        let g = &mut gbs[0].0;
        return items.iter().map(|x| f(g, x)).collect();
    }
    let next = AtomicUsize::new(0);
    let mut out: Vec<(usize, R)> = std::thread::scope(|s| {
        let n = (items.len() + 3) / 4;
        let hs: Vec<_> = gbs.iter_mut().take(n).map(|g| {
            let (next, f) = (&next, &f);
            s.spawn(move || {
                let g = g;
                let mut o = vec![];
                loop {
                    let i = next.fetch_add(4, Ordering::Relaxed);
                    if i >= items.len() {
                        return o;
                    }
                    for j in i..(i + 4).min(items.len()) {
                        o.push((j, f(&mut g.0, &items[j])));
                    }
                }
            })
        }).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}

/// What a race needs to know about the reference movie.
pub struct Reference {
    at: std::collections::HashMap<u64, Vec<usize>>,
    calls: Vec<u8>,
    switch: Vec<bool>,
}

pub fn reference(env: &Env, refm: &[u16], from: usize, to: usize) -> Reference {
    // screens and random counts of the reference
    let mut at: std::collections::HashMap<u64, Vec<usize>> = Default::default();
    let mut calls = vec![0u8; to + 1];
    // frames of the reference in which the picture is about to be switched off
    let mut switch = vec![false; to + 12];
    let phase = PHASE.load(std::sync::atomic::Ordering::Relaxed);
    {
        let g = &mut env.gb(0);
        let mut last = 0;
        let mut was = false;
        for (i, &k) in refm[..to].iter().enumerate() {
            g.step(k);
            calls[i + 1] = g.wram()[0xACC];
            if i + 1 >= from {
                at.entry(screen(g)).or_default().push(i + 1);
                if phase {
                    let t = until_timer(g);
                    let off = (last + 2 * 139264 - 1184 - t) % 139264 > 64;
                    // only the frames before the picture goes off matter
                    if off && !was {
                        (i.saturating_sub(6)..=i).for_each(|j| switch[j] = true);
                    }
                    if off {
                        switch[i + 1] = true;
                    }
                    was = off;
                    last = t;
                }
            }
        }
    }
    Reference { at, calls, switch }
}

/// One tried input: where it leads and how good that is.
struct Try {
    prog: usize,
    since: usize,
    key: u64,
    settings: [u8; 4],
    from: usize,
    keys: u16,
    /// random calls more than the reference had at the same point
    more: i32,
    /// frames without a random call saved against the reference
    lead: i64,
    /// position of the timer against the picture
    slot: u32,
}

#[derive(Clone)]
pub struct RaceOpt {
    /// random order of equally good states; change it to explore others
    pub salt: u64,
    pub threads: usize,
    pub width: usize,
    /// states whose lead is this much smaller than the best are dropped
    pub slack: i64,
    /// states kept with the same lead and the same timer position
    pub per_slot: usize,
    /// random calls in surplus that can still be made up for later
    pub surplus: i32,
    pub log: usize,
    /// up to this frame of the reference, try harmless extra buttons just before the picture goes off and in the first frame (needs PHASE)
    pub jitter: usize,
    /// ... all of them, not just a few
    pub full: bool,
    /// go on for this many frames after the first arrival
    pub extra: usize,
}

impl RaceOpt {
    /// one of the ordinary keys plus a harmless one; `keys` grows on the way, so harmless ones add up
    fn few(&self, k: u16, keys: &[u16]) -> bool {
        keys.iter().any(|&b| k & b == b && [4u16, 2, 32, 64, 36, 68].contains(&(k ^ b)))
    }
}

/// `refm`: the reference movie; the race starts from `starts` (all at frame `from`, matching the reference at `from`) and
/// ends when the reference's frame `to` has been matched. The final shuffle needs a fixed number of random calls, so a
/// frame with a random call costs nothing as long as the surplus can be made up; what counts is frames without one.
///
/// This is a heuristic and can miss a faster way: a state is matched at most 4 frames further along the reference than the frames
/// since its last match; away from the reference's screens, states are merged by `sig` alone, which leaves out the map position and
/// the deck; random calls are counted against the last matched screen; and the race ends EXTRA frames after the first arrival, even
/// if that one has the wrong random count.
pub fn race(env: &Env, r: &Reference, refm: &[u16], from: usize, to: usize, mut starts: Vec<Racer>, o: &RaceOpt) -> Vec<Racer> {
    // smaller values would drop every state and look like a search that found nothing
    assert!(o.width >= 4 && o.slack >= 0 && o.per_slot > 0 && o.extra < 1000, "a race needs width 4 or more, slack 0 or more, SLOT 1 or more and EXTRA 0 to 999");
    assert!(o.jitter == 0 && !o.full || PHASE.load(std::sync::atomic::Ordering::Relaxed), "JITTER and KEYS need PHASE=1");
    assert!(o.jitter > 0 || !o.full, "KEYS needs JITTER");
    if starts.is_empty() {
        return vec![];
    }
    let mut gbs: Vec<Send0> = (0..o.threads).map(|_| Send0(env.gb(0))).collect();
    let (at, calls, switch) = (&r.at, &r.calls, &r.switch);
    let phase = PHASE.load(std::sync::atomic::Ordering::Relaxed);
    // starts that are longer than the shortest one join later
    let base = starts.iter().map(|n| n.path.len()).min().unwrap();
    let mut front: Vec<Racer> = vec![];
    let mut f = from;
    starts.iter_mut().for_each(|n| n.since = from + n.path.len() - base);
    let (now, mut later): (Vec<Racer>, Vec<Racer>) = starts.into_iter().partition(|n| n.since == from);
    front.extend(now);
    let mut won: Vec<Racer> = vec![];
    let mut left = o.extra + 1;
    // `front` can be empty for a while: the longer starts are still to come
    while !(front.is_empty() && later.is_empty()) && left > 0 {
        f += 1;
        let idx: Vec<usize> = (0..front.len()).collect();
        let fr = &front;
        let res: Vec<Vec<Try>> = spread(&mut gbs, &idx, |g, &i| {
            let n = &fr[i];
            let mut keys = vec![0u16, 1, 2];
            for j in n.prog.saturating_sub(2)..(n.prog + 8).min(refm.len()) {
                if !keys.contains(&refm[j]) {
                    keys.push(refm[j]);
                }
            }
            // harmless extra buttons change by a few cycles when the picture goes off
            if n.prog < o.jitter && switch[n.prog] {
                for k in 0..=255u16 {
                    if k & 0x30 != 0x30 && k & 0xC0 != 0xC0 && k & 0x0F != 0x0F && !keys.contains(&k) && (o.full || o.few(k, &keys)) {
                        keys.push(k);
                    }
                }
            }
            let mut out: Vec<Try> = vec![];
            for &k in &keys {
                g.load(&n.st);
                crate::gb::tls(|t| t.polls = 0);
                g.step(k);
                let read = crate::gb::tls(|t| t.polls > 0);
                let far = n.prog + (f - n.since) + 4;
                let hit = at.get(&screen(g)).and_then(|v| {
                    let j = v.partition_point(|&x| x <= n.prog);
                    v.get(j).copied().filter(|&x| x <= far)
                });
                let (prog, since) = match hit { Some(p) => (p, f), None => (n.prog, n.since) };
                let more = g.wram()[0xACC].wrapping_sub(calls[prog]) as i8 as i32;
                let t = if phase { until_timer(g) } else { 0 };
                let key = (sig(g) ^ (t as u64).wrapping_mul(0xC2B2AE3D27D4EB4F) ^ (prog as u64).wrapping_mul(0x9E3779B97F4A7C15) ^ since as u64).wrapping_mul(0xD6E8FEB86659FD93);
                // the count jumps at the shuffles; states out of step there are sorted out by the cards themselves
                let lead = prog as i64 - f as i64 + if more.abs() < 24 { more as i64 } else { 0 };
                out.push(Try { prog, since, key, settings: settings(g), from: i, keys: k, more, lead, slot: t });
                // the game did not look at the buttons: every other key gives the same
                if !read {
                    break;
                }
            }
            out
        });
        let mut v: Vec<Try> = res.into_iter().flatten().collect();
        let mut seen: HashSet<(u64, [u8; 4])> = HashSet::new();
        v.retain(|x| (x.more <= o.surplus || x.more >= 24) && seen.insert((x.key, x.settings)));
        if v.is_empty() && later.is_empty() {
            if o.log > 0 {
                println!("nothing left at race frame {f}");
            }
            break;
        }
        let best = v.iter().map(|x| x.lead).max().unwrap_or(0);
        // states with the same lead come in random order
        let salt = o.salt;
        v.sort_by_key(|x| (-x.lead, (x.key ^ salt).wrapping_mul(0x9E3779B97F4A7C15)));
        let mut keep: Vec<&Try> = vec![];
        let mut count: std::collections::HashMap<i64, usize> = Default::default();
        let mut per: std::collections::HashMap<(i64, i32, usize), usize> = Default::default();
        let mut slots: std::collections::HashMap<(i64, i32, usize, u32), usize> = Default::default();
        for x in &v {
            let c = count.entry(x.lead).or_insert(0);
            let d = per.entry((x.lead, x.more, x.prog)).or_insert(0);
            let e = slots.entry((x.lead, x.more, x.prog, x.slot)).or_insert(0);
            if x.lead + o.slack >= best && *c < o.width / 2 && *d < o.width / 4 && *e < o.per_slot {
                *c += 1;
                *d += 1;
                *e += 1;
                keep.push(x);
                if keep.len() == o.width {
                    break;
                }
            }
        }
        let fr = &front;
        let nodes: Vec<Racer> = spread(&mut gbs, &keep, |g, x| {
            g.load(&fr[x.from].st);
            g.step(x.keys);
            let mut path = fr[x.from].path.clone();
            path.push(x.keys);
            Racer { st: g.save(), path, prog: x.prog, since: x.since }
        });
        if o.log > 0 && f % o.log == 0 && !keep.is_empty() {
            let mut m: std::collections::BTreeMap<(i64, i32), (usize, HashSet<u32>)> = Default::default();
            keep.iter().for_each(|x| {
                let e = m.entry((-x.lead, x.more)).or_default();
                e.0 += 1;
                e.1.insert(x.slot);
            });
            println!("race frame {f}: record frame {}, lead {best:+}, {} states: {}", keep[0].prog, keep.len(),
                m.iter().take(8).map(|(k, n)| format!("{:+}/{:+}x{}({})", -k.0, k.1, n.0, n.1.len())).collect::<Vec<_>>().join(" "));
        }
        front = nodes;
        let (now, rest): (Vec<Racer>, Vec<Racer>) = later.drain(..).partition(|n| n.since == f);
        front.extend(now);
        later = rest;
        let top = front.iter().map(|n| n.prog).max().unwrap_or(0);
        if top >= to || left <= o.extra {
            left -= 1;
            let (w, r): (Vec<Racer>, Vec<Racer>) = front.drain(..).partition(|n| n.prog >= to);
            won.extend(w);
            front = r;
        }
        if top + 200 < f && later.is_empty() {
            if o.log > 0 {
                println!("lost the way at race frame {f}, record frame {top}");
            }
            break;
        }
    }
    won
}
