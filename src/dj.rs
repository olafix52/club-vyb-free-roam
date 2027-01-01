//! The DJ at his desk, made by the plugin itself.
//!
//! The game makes a person for a script in a task of its own, and wants the number that the task's type has in the
//! program of the calling script. So the task is started, watched and ended from a script of the game that knows this
//! type (`observe`); everything else happens in the plugin's tick. Should that fail, the desk
//! stays empty until the next start of the game (`gave_up`).
//!
//! How tasks are found, held and read was learnt from VISE (github.com/letilav0/VISE, MIT licence) and checked
//! against the code of game 1.0.2.1.
use super::State;
use super::abi::Host;
use super::drive::{Natives, due, joaat, natives};
use super::room::xyz;
use super::show::Code;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const MODEL: u64 = 0x6C08_84DA_F00C_83F0; // cs_tal_dj_sj
const DESK: [f32; 3] = [2022.26, 1169.62, 1.87];
/// The middle of somebody who stands there.
const STANDS: [f32; 3] = [2022.26, 1169.62, 2.87];
const DICT: u32 = joaat("ambient@scenarios@prop@djbooth@hiphop@male_a@average@base");
const CLIP: u32 = joaat("base");
const RATE: f32 = 0.93;
const BLEND: f32 = 0.3;

/// Distances from the middle of the club, m.
const COME: f32 = 60.0;
const GO: f32 = 95.0;
/// Of the 600 places for people.
const MIN_FREE: u32 = 5;
const LOOK_MS: u64 = 250;
const CHECK_MS: u64 = 1_500;
const LOAD_MS: u64 = 15_000;
/// The room goes first, but not for ever.
const ROOM_MS: u64 = 25_000;
/// Time to find a script that knows the task, and for the task itself.
const SEEK_MS: u64 = 12_000;
const TASK_MS: u64 = 20_000;
const AGAIN_MS: u64 = 8_000;
const TRIES: u32 = 2;
/// Times that he may vanish on one visit.
const LOSSES: u32 = 3;

/// Keeps a task from being cleaned up, and lets it go; both are checked up to their first use of the thread's data,
/// which loaders rewrite.
const PIN: Code = Code(
    0x0381_a110,
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x38, 0x48, 0x89, 0xd7],
);
const UNPIN: Code = Code(
    0x0205_d410,
    &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x83, 0x39, 0, 0x48, 0x89, 0xce],
);
/// The game's index among the thread's data blocks; in the block its heap and the running script.
const TLS_INDEX: usize = 0x06e0_8b2c;
const BLOCK_HEAP: usize = 0x1470;
const BLOCK_THREAD: usize = 0x1478;
/// The type of the task that makes a person.
const PED_TASK: u64 = 0x50C4_00F3_3D4A_0D55;
const RECORD: usize = 136;
const RECORDS_AT_ONCE: usize = 1024;
const MOST_RECORDS: u32 = 200_000;

natives! {
    DjNatives,
    make: "PED::_CREATE_PED_OUTFIT_VARIANT",
    free_places: "PED::_GET_NUM_FREE_SLOTS_IN_PED_POOL",
    closest: "PED::GET_CLOSEST_PED",
    model_of: "ENTITY::GET_ENTITY_MODEL",
    model_ask: "STREAMING::REQUEST_MODEL",
    model_loaded: "STREAMING::HAS_MODEL_LOADED",
    model_drop: "STREAMING::SET_MODEL_AS_NO_LONGER_NEEDED",
    dict_ask: "STREAMING::REQUEST_ANIM_DICT",
    dict_loaded: "STREAMING::HAS_ANIM_DICT_LOADED",
    dict_drop: "STREAMING::REMOVE_ANIM_DICT",
    exists: "ENTITY::DOES_ENTITY_EXIST",
    visible: "ENTITY::SET_ENTITY_VISIBLE",
    alpha: "ENTITY::SET_ENTITY_ALPHA",
    unmoved: "PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS",
    play: "TASK::PLAY_ENTITY_SCRIPTED_ANIM",
    playing: "ENTITY::IS_ENTITY_PLAYING_ANIM",
    own: "ENTITY::SET_ENTITY_AS_MISSION_ENTITY",
    delete: "PED::DELETE_PED",
}

type Handle = [u64; 2];

/// What the scripts of the game are to do for the plugin.
enum Job {
    None,
    /// Find a script that knows the task. `missed`: programs that do not.
    Seek {
        since: u64,
        make: u64,
        missed: Vec<usize>,
    },
    /// The task runs, held through `holder` from the script `thread`.
    Wait {
        since: u64,
        thread: usize,
        holder: Box<[u64; 4]>,
    },
    Made(Handle),
    Failed(&'static str),
}

static JOB: Mutex<Job> = Mutex::new(Job::None);
/// There is a job for `observe`.
static BUSY: AtomicBool = AtomicBool::new(false);
/// Looks at scripts for the present job, and those where another script was the running one.
static CALLS: AtomicU32 = AtomicU32::new(0);
static OTHERS: AtomicU32 = AtomicU32::new(0);
/// The frame of the last search through a program: one a frame, as it is long.
static SEARCHED: AtomicU32 = AtomicU32::new(0);
static OBSERVER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Away,
    /// His looks and movements are loading.
    Load,
    Making,
    Here {
        ped: Handle,
        own: bool,
    },
    GaveUp,
}

pub struct Dj {
    phase: Phase,
    natives: Option<DjNatives>,
    looked_up: bool,
    since: u64,
    look_at: u64,
    check_at: u64,
    not_before: u64,
    near_since: u64,
    tries: u32,
    losses: u32,
}

/// Whether he is wanted: he comes at `COME` and goes beyond `GO`.
fn wanted(away: bool, on: bool, dist: f32) -> bool {
    on && dist <= if away { COME } else { GO }
}

impl Dj {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Away,
            natives: None,
            looked_up: false,
            since: 0,
            look_at: 0,
            check_at: 0,
            not_before: 0,
            near_since: 0,
            tries: 0,
            losses: 0,
        }
    }

    /// He stands at his desk.
    pub fn here(&self) -> bool {
        matches!(self.phase, Phase::Here { .. })
    }

    /// The plugin cannot make him.
    pub fn gave_up(&self) -> bool {
        self.phase == Phase::GaveUp
    }

    fn give_up(&mut self, st: &State, why: &str) {
        st.host.log(&format!("[VYB-DJ] no DJ this time: {why}"));
        self.phase = Phase::GaveUp;
    }

    /// Every frame with a player; `on`: he is wanted and the mission is not running. He waits for the room, as
    /// the game makes nobody while it loads.
    pub fn keep(&mut self, st: &State, n: &Natives, now: u64, on: bool, dist: f32, room_ready: bool) {
        if self.gave_up() || !due(now, &mut self.look_at, LOOK_MS) {
            return;
        }
        if !self.looked_up {
            self.looked_up = true;
            match DjNatives::find(n.api()) {
                Ok(d) if !d.there(n.api()) => return self.give_up(st, "the game lacks a function"),
                Ok(d) if PIN.ok(&st.host) && UNPIN.ok(&st.host) && OBSERVER.load(Ordering::Relaxed) != 0 => {
                    self.natives = Some(d)
                }
                Ok(_) => return self.give_up(st, "this game or PengVIn is another one"),
                Err(name) => return self.give_up(st, name),
            }
        }
        let Some(d) = self.natives else { return };
        let want = wanted(self.phase == Phase::Away, on, dist);
        match self.phase {
            Phase::GaveUp => {}
            Phase::Away => {
                if dist > GO {
                    self.losses = 0;
                }
                if !want {
                    self.near_since = now;
                }
                let room = room_ready || now.saturating_sub(self.near_since) > ROOM_MS;
                if want && room && now >= self.not_before {
                    self.phase = Phase::Load;
                    self.since = now;
                }
            }
            Phase::Load => self.load(st, n, d, now, want),
            Phase::Making => self.making(st, n, d, now, want),
            Phase::Here { ped, own } => self.watch(st, n, d, now, want, ped, own),
        }
    }

    fn leave(&mut self, n: &Natives, d: DjNatives) {
        n.call(d.model_drop, &[MODEL]);
        n.call(d.dict_drop, &[DICT as u64]);
        self.phase = Phase::Away;
    }

    fn failed(&mut self, st: &State, n: &Natives, d: DjNatives, now: u64, why: &str) {
        self.tries += 1;
        st.host.log(&format!("[VYB-DJ] he did not come (try {}): {why}", self.tries));
        self.leave(n, d);
        self.not_before = now + AGAIN_MS;
        if self.tries >= TRIES {
            self.give_up(st, why);
        }
    }

    fn load(&mut self, st: &State, n: &Natives, d: DjNatives, now: u64, want: bool) {
        if !want {
            return self.leave(n, d);
        }
        n.call(d.model_ask, &[MODEL]);
        n.call(d.dict_ask, &[DICT as u64]);
        if !n.yes(d.model_loaded, &[MODEL]) || !n.yes(d.dict_loaded, &[DICT as u64]) {
            if now.saturating_sub(self.since) > LOAD_MS {
                self.failed(st, n, d, now, "his looks or movements did not load");
            }
            return;
        }
        if let Some(ped) = at_desk(n, d) {
            st.host.log("[VYB-DJ] he is there already");
            return self.arrived(st, n, d, ped, false);
        }
        if n.int(d.free_places, &[]) < MIN_FREE {
            if now.saturating_sub(self.since) > LOAD_MS {
                self.failed(st, n, d, now, "no free place for a person");
            }
            return;
        }
        if let Ok(mut job) = JOB.lock() {
            *job = Job::Seek { since: now, make: d.make, missed: Vec::new() };
            CALLS.store(0, Ordering::Relaxed);
            OTHERS.store(0, Ordering::Relaxed);
            BUSY.store(true, Ordering::Release);
            self.phase = Phase::Making;
            self.since = now;
        }
    }

    fn making(&mut self, st: &State, n: &Natives, d: DjNatives, now: u64, want: bool) {
        let Ok(mut job) = JOB.try_lock() else { return };
        let spent = |since: u64| now.saturating_sub(since);
        let done = match &*job {
            Job::None => Err("the job was lost"),
            Job::Seek { .. } if !want => {
                BUSY.store(false, Ordering::Release);
                *job = Job::None;
                return self.leave(n, d);
            }
            Job::Seek { since, .. } if spent(*since) > SEEK_MS => Err("no script of the game knows the task"),
            Job::Wait { since, .. } if spent(*since) > TASK_MS => Err("the task did not end"),
            Job::Seek { .. } | Job::Wait { .. } => return,
            Job::Made(ped) => Ok(*ped),
            Job::Failed(why) => Err(*why),
        };
        BUSY.store(false, Ordering::Release);
        match std::mem::replace(&mut *job, Job::None) {
            Job::Wait { holder, .. } => {
                Box::leak(holder); // the task may still run
            }
            Job::Seek { missed, .. } => {
                let [calls, others] = [&CALLS, &OTHERS].map(|c| c.load(Ordering::Relaxed));
                st.host
                    .log(&format!("[VYB-DJ] {} programs in {calls} looks, {others} at another script", missed.len()));
            }
            _ => {}
        }
        drop(job);
        match done {
            Ok(ped) if want => self.arrived(st, n, d, ped, true),
            Ok(ped) => {
                remove(n, d, ped);
                self.leave(n, d);
            }
            // nothing proves that a DJ found now is the plugin's, so he is never removed; the next visit uses him again
            Err(why) => match at_desk(n, d) {
                Some(ped) => self.arrived(st, n, d, ped, false),
                None => self.failed(st, n, d, now, why),
            },
        }
    }

    fn arrived(&mut self, st: &State, n: &Natives, d: DjNatives, ped: Handle, own: bool) {
        let [a, b] = ped;
        n.call(d.visible, &[a, b, 1]);
        n.call(d.alpha, &[a, b, 255, 0]);
        n.call(d.unmoved, &[a, b, 0]);
        play(n, d, ped);
        self.tries = 0;
        self.check_at = 0;
        self.phase = Phase::Here { ped, own };
        st.host.log(&format!("[VYB-DJ] at his desk ({})", if own { "made by the plugin" } else { "found there" }));
    }

    #[allow(clippy::too_many_arguments)]
    fn watch(&mut self, st: &State, n: &Natives, d: DjNatives, now: u64, want: bool, ped: Handle, own: bool) {
        if !want {
            if own && n.yes(d.exists, &ped) {
                remove(n, d, ped);
            }
            st.host.log(&format!("[VYB-DJ] gone: {}", !n.yes(d.exists, &ped)));
            return self.leave(n, d);
        }
        if !due(now, &mut self.check_at, CHECK_MS) {
            return;
        }
        if !n.yes(d.exists, &ped) {
            self.losses += 1;
            st.host.log(&format!("[VYB-DJ] he vanished ({})", self.losses));
            self.leave(n, d);
            if self.losses >= LOSSES {
                self.give_up(st, "he keeps vanishing");
            }
        } else if !n.yes(d.playing, &[ped[0], ped[1], DICT as u64, CLIP as u64, 3]) {
            play(n, d, ped);
        }
    }
}

#[repr(C, align(16))]
struct Aligned<T>(T);

/// The person nearest to the desk, if it is the DJ.
fn at_desk(n: &Natives, d: DjNatives) -> Option<Handle> {
    let mut out = Aligned([0u64; 2]);
    let [xy, z] = xyz(STANDS);
    let args = [xy, z, 1.0f32.to_bits() as u64, 1, 1, &raw mut out as u64, 0, 0, 0, 0];
    let found = n.yes(d.closest, &args);
    let ped = unsafe { (&raw const out.0).read_volatile() };
    let is_he = || n.call(d.model_of, &ped).is_some_and(|r| r[0] == MODEL);
    (found && ped != [0, 0] && is_he()).then_some(ped)
}

/// Only for somebody whom a task of this plugin made.
fn remove(n: &Natives, d: DjNatives, ped: Handle) {
    n.call(d.own, &[ped[0], ped[1], 1, 1]);
    let mut number = Aligned(ped);
    n.call(d.delete, &[&raw mut number as u64]);
}

/// What `PLAY_ENTITY_SCRIPTED_ANIM` reads.
#[repr(C, align(16))]
struct Anim {
    unused: [u32; 2],
    dict: u32,
    clip: u32,
    phase: f32,
    rate: f32,
    weight: f32,
    filter: u32,
    blend_in: f32,
    blend_out: f32,
    duration: i32,
    unused_2: [u32; 3],
    flags: u64,
    more_flags: u64,
    ik_flags: u64,
    blend_in_override: f32,
    unused_3: u32,
    at: [f32; 4],
    turn: [f32; 4],
    face: u32,
    unused_4: [u32; 3],
    flag: u64,
}

const LOOP: u64 = 1;

fn anim() -> Anim {
    Anim {
        unused: [0; 2],
        dict: DICT,
        clip: CLIP,
        phase: 0.0,
        rate: RATE,
        weight: 1.0,
        filter: 0,
        blend_in: BLEND,
        blend_out: BLEND,
        duration: -1,
        unused_2: [0; 3],
        flags: LOOP,
        more_flags: 0,
        ik_flags: 0,
        blend_in_override: -1.0,
        unused_3: 0,
        at: [0.0; 4],
        turn: [0.0; 4],
        face: 0,
        unused_4: [0; 3],
        flag: 0,
    }
}

fn play(n: &Natives, d: DjNatives, ped: Handle) {
    let how = anim();
    n.call(d.play, &[ped[0], ped[1], &raw const how as u64]);
}

// ---- in the scripts of the game ----

/// Has PengVIn call `observe` for the scripts of the game.
pub fn init(api: pengvin_mod::hooks::MemoryExt) {
    if let Some(handle) = unsafe { api.register_script_observer(observe, 0) } {
        OBSERVER.store(handle, Ordering::Relaxed);
    }
}

pub fn stop() {
    BUSY.store(false, Ordering::Release);
}

/// A script of the game is about to run. True: show the next one of this frame too.
unsafe extern "C" fn observe(_user: usize, thread: usize, frame: u32) -> bool {
    if !BUSY.load(Ordering::Acquire) || thread == 0 {
        return false;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(st), Ok(mut job)) = (super::STATE.get(), JOB.try_lock()) else { return };
        if let Some(next) = work(st, thread, frame, &mut job) {
            *job = next;
        }
    }))
    .is_ok()
}

fn work(st: &State, thread: usize, frame: u32, job: &mut Job) -> Option<Job> {
    match job {
        Job::Seek { missed, make, .. } => {
            CALLS.fetch_add(1, Ordering::Relaxed);
            let n = super::drive::natives_in_use()?;
            if running_script(&st.host) != Some(thread)
                || !n.api().on_script_thread()
                || n.api().script_thread() != thread
            {
                OTHERS.fetch_add(1, Ordering::Relaxed);
                return None;
            }
            let program = program_of(&st.host, thread)?;
            if missed.contains(&program) || SEARCHED.swap(frame, Ordering::Relaxed) == frame {
                return None;
            }
            missed.push(program);
            let read = |at: usize, out: &mut [u8]| st.host.read(at, out);
            let number = find_task(&read, program)?;
            st.host.log(&format!("[VYB-DJ] script {thread:#x}, program {program:#x}: task {number}"));
            Some(start(st, n, *make, thread, number))
        }
        Job::Wait { thread: by, holder, .. } if *by == thread => {
            let task = task_state(&st.host, holder[0] as u32)?;
            let result = outcome(&task)?;
            let unpin: extern "win64" fn(*mut u64, u64) = unsafe { std::mem::transmute(st.host.base + UNPIN.0) };
            unpin(holder.as_mut_ptr(), 0);
            Some(match result {
                Ok(ped) => {
                    st.host.log(&format!("[VYB-DJ] the task is done: {:#x}, {:#x}", ped[0], ped[1]));
                    Job::Made(ped)
                }
                Err(why) => {
                    st.host.log(&format!("[VYB-DJ] the task ended with {:#x}, {:#x}", task[2], task[4]));
                    Job::Failed(why)
                }
            })
        }
        _ => None,
    }
}

/// Starts the task and holds it at once: the game moves and clears what nobody holds.
fn start(st: &State, n: &Natives, make: u64, thread: usize, number: u32) -> Job {
    let [xy, z] = xyz(DESK);
    let turn = std::f32::consts::FRAC_PI_2.to_bits() as u64;
    let args = [MODEL, xy, z, turn, 1, 0, 1, 0, 0, 0xFF0F_0403, 1, 0, 0, number as u64];
    let task = n.call(make, &args).map_or(0, |r| r[0]);
    if task < 0x10000 {
        return Job::Failed("the game started no task");
    }
    let mut holder = Box::new([0u64; 4]);
    let pin: extern "win64" fn(*mut u64, u64) = unsafe { std::mem::transmute(st.host.base + PIN.0) };
    pin(holder.as_mut_ptr(), task);
    if holder[0] as u32 == 0 {
        return Job::Failed("the task could not be held");
    }
    Job::Wait { since: super::now_ms(st), thread, holder }
}

/// The program that a script runs: in its present call frame.
fn program_of(host: &Host, thread: usize) -> Option<usize> {
    let frame = host.read_u64(thread + 0x48).filter(|f| *f >= 0x10000)? as usize;
    host.read_u64(frame + 8).filter(|p| *p >= 0x10000).map(|p| p as usize)
}

/// The number of `PED_TASK` in a program: its modules each have a range of numbers and a list of types.
fn find_task(read: &dyn Fn(usize, &mut [u8]) -> bool, program: usize) -> Option<u32> {
    let u32_at = |at: usize| {
        let mut b = [0u8; 4];
        read(at, &mut b).then(|| u32::from_le_bytes(b))
    };
    let u64_at = |at: usize| {
        let mut b = [0u8; 8];
        read(at, &mut b).then(|| u64::from_le_bytes(b) as usize).filter(|p| *p >= 0x10000)
    };
    let count = u32_at(program + 0x144).filter(|c| (1..=64).contains(c))?;
    let ranges = u64_at(program + 0x148)?;
    let mut buffer = vec![0u8; RECORDS_AT_ONCE * RECORD];
    (0..count as usize).find_map(|i| {
        let range = ranges + i * 24;
        let (module, first, end) = (u64_at(range)?, u32_at(range + 16)?, u32_at(range + 20)?);
        let size = end.checked_sub(first).filter(|s| *s <= MOST_RECORDS)? as usize;
        let records = u64_at(module + 0x30)?;
        (0..size).step_by(RECORDS_AT_ONCE).find_map(|at| {
            let part = &mut buffer[..(size - at).min(RECORDS_AT_ONCE) * RECORD];
            if !read(records + at * RECORD, part) {
                return None;
            }
            let hit = part.as_chunks::<RECORD>().0.iter().position(|r| r[0x10..0x18] == PED_TASK.to_le_bytes())?;
            Some(first + (at + hit) as u32)
        })
    })
}

/// The game's data block of this thread.
fn block(host: &Host) -> Option<usize> {
    let index = host.read_u32(host.base + TLS_INDEX).filter(|i| *i < 128)? as usize;
    let blocks: usize;
    // as the game's own code does; this runs on a thread of the game
    unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) blocks, options(nostack, readonly, preserves_flags)) };
    host.read_u64(blocks.checked_add(index * 8)?).filter(|b| *b >= 0x10000).map(|b| b as usize)
}

fn running_script(host: &Host) -> Option<usize> {
    host.read_u64(block(host)? + BLOCK_THREAD).map(|t| t as usize)
}

/// The first 64 bytes of a held task, which may have moved.
fn task_state(host: &Host, held: u32) -> Option<[u64; 8]> {
    if held & 0x8000_000f != 0x8000_0002 {
        return None;
    }
    let heap = host.read_u64(block(host)? + BLOCK_HEAP)? as usize;
    let slots = host.read_u64(heap + 0x1610)? as usize;
    let size = host.read_u32(heap + 0x161c).filter(|s| (8..=4096).contains(s))? as usize;
    let slot = host.read_u64(slots + (held >> 4 & 0xff_ffff) as usize * size)?;
    let task = (slot & 0x00ff_ffff_ffff_ffff) as usize;
    let mut b = [0u8; 64];
    if slot >> 56 == 0 || task < 0x10000 || !host.read(task, &mut b) {
        return None;
    }
    Some(std::array::from_fn(|i| u64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap())))
}

/// None while the task runs.
fn outcome(task: &[u64; 8]) -> Option<Result<Handle, &'static str>> {
    let ped = [task[5], task[6]];
    match task[2] >> 16 & 0xff {
        0..5 => None,
        5 if task[4] == 0 && ped != [0, 0] => Some(Ok(ped)),
        _ => Some(Err("the game refused him")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn comes_near_and_goes_far() {
        assert!(!wanted(true, true, 61.0));
        assert!(wanted(true, true, 60.0));
        assert!(wanted(false, true, 95.0));
        assert!(!wanted(false, true, 96.0));
        assert!(!wanted(false, false, 1.0));
    }

    #[test]
    fn the_animation_is_laid_out_as_the_game_reads_it() {
        assert_eq!(size_of::<Anim>(), 0x90);
        assert_eq!((offset_of!(Anim, dict), offset_of!(Anim, rate)), (0x08, 0x14));
        assert_eq!((offset_of!(Anim, blend_in), offset_of!(Anim, duration)), (0x20, 0x28));
        assert_eq!((offset_of!(Anim, flags), offset_of!(Anim, more_flags)), (0x38, 0x40));
        assert_eq!((offset_of!(Anim, ik_flags), offset_of!(Anim, blend_in_override)), (0x48, 0x50));
        assert_eq!((offset_of!(Anim, at), offset_of!(Anim, turn)), (0x58, 0x68));
        assert_eq!((offset_of!(Anim, face), offset_of!(Anim, flag)), (0x78, 0x88));
    }

    #[test]
    fn a_task_ends_with_a_person_or_a_refusal() {
        let task = |status: u64, error, a| [0, 0, status << 16, 0, error, a, 7, 0];
        assert!(outcome(&task(4, 0, 9)).is_none());
        assert_eq!(outcome(&task(5, 0, 9)), Some(Ok([9, 7])));
        assert!(outcome(&task(5, 1, 9)).unwrap().is_err());
        assert!(outcome(&task(6, 0, 9)).unwrap().is_err());
        assert!(outcome(&[0, 0, 5 << 16, 0, 0, 0, 0, 0]).unwrap().is_err());
    }

    /// A program with two modules at 0x10000; the second has the type at place `hit` of 1500.
    fn memory(hit: Option<usize>) -> Vec<u8> {
        let mut m = vec![0u8; 0x1000 + 1500 * RECORD];
        let mut put = |at: usize, v: &[u8]| m[at..at + v.len()].copy_from_slice(v);
        put(0x144, &2u32.to_le_bytes());
        put(0x148, &0x10200u64.to_le_bytes());
        for (i, (first, end)) in [(0u32, 3u32), (100, 1600)].into_iter().enumerate() {
            put(0x200 + i * 24, &(0x10300 + i as u64 * 0x100).to_le_bytes());
            put(0x210 + i * 24, &first.to_le_bytes());
            put(0x214 + i * 24, &end.to_le_bytes());
            put(0x330 + i * 0x100, &(0x10800 + i as u64 * 0x800).to_le_bytes());
        }
        if let Some(hit) = hit {
            put(0x1000 + hit * RECORD + 0x10, &PED_TASK.to_le_bytes());
        }
        m
    }

    #[test]
    fn finds_the_task_in_a_later_module_and_part() {
        for (hit, number) in [(Some(0), Some(100)), (Some(1400), Some(1500)), (None, None)] {
            let m = memory(hit);
            let read = |at: usize, out: &mut [u8]| {
                let Some(from) = at.checked_sub(0x10000) else { return false };
                m.get(from..from + out.len()).map(|b| out.copy_from_slice(b)).is_some()
            };
            assert_eq!(find_task(&read, 0x10000), number);
        }
    }

    #[test]
    fn a_program_that_cannot_be_read_has_no_task() {
        assert_eq!(find_task(&|_, _| false, 0x10000), None);
    }
}
