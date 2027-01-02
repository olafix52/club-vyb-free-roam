//! The party lights of the Headliners mission in free roam, with the mission's DJ for sound and pad haptics.
//! The performance before the party (scenes F1B97A3B and F000E3D9) is left out on purpose.
//!
//! The game keeps the show in "anim scenes". This module makes the same calls as the mission's script, in the
//! same order, and must run on the script thread: `tick` is only called through `SHOW_CMD`.
use super::{Host, State, now_ms, read_u8};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

const DJ: u32 = 0xE536_A561; // ig35_dj_booth: the DJ's set and haptics
/// The DJ scene's variable for the set, and the sets that play on (a third value, 256874AA, ends at once).
const DJ_SET: u32 = 0x3080_9168;
const SETS: [(u32, &str); 2] = [(0xF79A_210E, "Main Club Set"), (0x44B5_BB44, "Party Mix")];
const PARTY_LIGHTS: u32 = 0xA456_12A8;
const PARTY_LIGHTS_2: u32 = 0x691F_2D97;
const PARTY_LIGHTS_3: u32 = 0x4797_97B5;
const MUSIC_START: u32 = 0xD5B2_6CC2;
const MUSIC_STOP: u32 = 0x7AC5_B682;

const LOAD_MS: u64 = 15_000;
const REST_MS: u64 = 3_000;

const START: Code = Code(0x019a_b8d0, &[0x56, 0x48, 0x83, 0xec, 0x40]);
const VAR: Code = Code(0x01db_c6b0, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x38]);
const FLAG: Code = Code(0x04c0_03d0, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x38]);
const PLAY: Code = Code(0x04bf_e420, &[0x56, 0x48, 0x83, 0xec, 0x40]);
const END: Code = Code(0x04bf_e4e0, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x48]);
const END_2: Code = Code(0x04bf_e070, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x48]);
const LOADED: Code = Code(0x04bf_d720, &[0x56, 0x48, 0x83, 0xec, 0x40]);
const PLAYING: Code = Code(0x04bf_e690, &[0x56, 0x48, 0x83, 0xec, 0x40]);
const MUSIC: Code = Code(0x04bf_b840, &[0x56, 0x48, 0x83, 0xec, 0x30, 0x89, 0xce]);
const ACTIVE_AUDIO: Code = Code(0x0486_2400, &[0x89, 0x0d, 0x16, 0x19, 0x29, 0x06, 0xc3]);
/// `(object) -> slot` and `(slot)`: the game's table of script objects in use. A scene ends 2 s after its
/// object is collected, so the object is kept there.
const HOLD: Code = Code(0x0517_1ec0, &[0x65, 0x48, 0x8b, 0x04, 0x25, 0x58, 0, 0, 0, 0x48, 0x89, 0xca]);
const RELEASE: Code = Code(0x0517_1ef0, &[0x65, 0x48, 0x8b, 0x04, 0x25, 0x58, 0, 0, 0, 0x89, 0xca]);
const HOLD_TABLES: usize = 0x0abc_3b80;
const HOLD_TABLE_SIZE: usize = 0x30;
const CREATE: usize = 0x04c0_d090;
/// Other mods hook `CREATE`, so its first bytes can be a jump: these are the ones after them.
const CREATE_TAIL: Code = Code(CREATE + 10, &[0x48, 0x81, 0xec, 0x80, 0, 0, 0, 0x44, 0x89, 0xcf, 0x4d, 0x89, 0xc6]);
const CREATE_FLAGS: u64 = 0x2_0000_0220;

/// For starting a set somewhere else than at its beginning. Without them it starts there, so they are not in `ALL_CODE`.
/// `(out, id)`: what the game's own functions use instead of the id; its second word is for `VALID`.
const HANDLE: Code = Code(0x011e_2f10, &[0x56, 0x48, 0x83, 0xec, 0x20, 0x49, 0x89, 0xd0]);
const VALID: Code = Code(0x04da_3550, &[0xe9]);
/// `(handle, seconds as f32, 0)`
const SET_TIME: Code =
    Code(0x0024_a770, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x30]);
/// `(id) -> f32`: seconds, and the part of the whole from 0 to 1.
const TIME: Code = Code(0x04bf_f230, &[0x56, 0x48, 0x83, 0xec, 0x40]);
const PROGRESS: Code = Code(0x04bf_f160, &[0x56, 0x48, 0x83, 0xec, 0x40]);
const TIME_CODE: [Code; 5] = [HANDLE, VALID, SET_TIME, TIME, PROGRESS];

const ALL_CODE: [Code; 13] =
    [START, VAR, FLAG, PLAY, END, END_2, LOADED, PLAYING, MUSIC, ACTIVE_AUDIO, HOLD, RELEASE, CREATE_TAIL];

#[derive(Clone, Copy)]
pub struct Code(pub usize, pub &'static [u8]);

impl Code {
    pub fn ok(self, host: &Host) -> bool {
        let base = host.base + self.0;
        self.1.iter().enumerate().all(|(i, b)| read_u8(host, base + i) == Some(*b))
    }
}

/// What the show is to do: `SHOW_CMD`'s value.
pub const OFF: u32 = 0;
/// Load everything, but show nothing yet.
pub const PREPARE: u32 = 1;
pub const PLAY_NOW: u32 = 2;

/// How the show is doing.
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u32)]
pub enum Reply {
    Off = 1,
    Loading = 2,
    Running = 3,
    Failed = 4,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Off,
    /// Created, and waiting for the player to come in.
    Loading,
    Party,
    Failed,
}

struct Scene {
    id: u64,
    slot: u64,
    slot_at: usize,
}

struct Show {
    phase: Phase,
    /// Start of the phase.
    since: u64,
    /// Since when it is to play, 0 = not yet.
    wanted: u64,
    /// The lights were seen loaded (for the log).
    loaded: bool,
    lights: Vec<Scene>,
    dj: Option<Dj>,
    /// `MUSIC_START` was sent and not yet undone.
    music: bool,
    /// DJ scenes in a row that ended early.
    dj_bad: u32,
    /// Sets started so far: every start takes the next one of `SETS`.
    sets: usize,
    /// A set was started on this visit.
    visited: bool,
}

/// The DJ plays on while the lights start over.
struct Dj {
    scene: Scene,
    created: u64,
    played: Option<u64>,
    place: Place,
}

/// Where the set is to go on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    /// Somewhere, as soon as it plays. Before that its time would move, but not the music.
    Any,
    /// It was sent to this second, which is checked once in the log.
    Sent(f32),
    Done,
}

/// The first set of a visit has this much left at least, s: one that ends early counts as broken.
const LEFT: f32 = 300.0;
/// Sets are 18 and 20 minutes long; another length than this was not read right.
const LENGTHS: std::ops::RangeInclusive<f32> = 400.0..=7_200.0;
/// How long to wait for the time of a set that plays.
const PLACE_MS: u64 = 15_000;

/// The second of a set to go on from. `chance` is from 0 to 1.
fn somewhere(length: f32, chance: f32) -> Option<f32> {
    LENGTHS.contains(&length).then(|| (length - LEFT) * chance.clamp(0.0, 1.0))
}

/// From 0 to 1, out of the clock.
fn chance() -> f32 {
    let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    // the clock's last digits alone can be coarse
    let mixed = (clock ^ clock >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (mixed >> 40) as f32 / (1u64 << 24) as f32
}

fn minutes(seconds: f32) -> String {
    format!("{}:{:02}", seconds as u32 / 60, seconds as u32 % 60)
}

static SHOW: Mutex<Show> = Mutex::new(Show {
    phase: Phase::Off,
    since: 0,
    wanted: 0,
    loaded: false,
    lights: Vec::new(),
    dj: None,
    music: false,
    dj_bad: 0,
    sets: 0,
    visited: false,
});

/// The mission's lights are running. Read by render jobs.
static LIGHTS_ON: AtomicBool = AtomicBool::new(false);
pub fn lights_on() -> bool {
    LIGHTS_ON.load(Ordering::Acquire)
}

pub fn call(st: &State, code: Code, args: &[u64]) -> Option<u64> {
    call_at(st, st.host.base + code.0, code, args)
}

fn call_at(st: &State, at: usize, code: Code, args: &[u64]) -> Option<u64> {
    let f = st.call_win64?;
    let (mut rax, mut sig) = (0u64, 0u32);
    let ok = unsafe { f(at, args.as_ptr(), args.len(), &mut rax, &mut sig) };
    if !ok || sig != 0 {
        st.host.log(&format!("[VYB-SHOW] call {:X} failed, signal {sig}", code.0));
        return None;
    }
    Some(rax)
}

/// PengVIn's guarded call takes and returns whole numbers only. These two stand between it and the game's functions
/// with an f32, which they get and give as bits. A fault leaves them without a return, so nothing here may need a drop.
unsafe extern "win64" fn give_f32(code: usize, first: u64, bits: u64, third: u64) {
    let f: unsafe extern "win64" fn(u64, f32, u64) = unsafe { std::mem::transmute(code) };
    unsafe { f(first, f32::from_bits(bits as u32), third) }
}

unsafe extern "win64" fn get_f32(code: usize, first: u64) -> u64 {
    let f: unsafe extern "win64" fn(u64) -> f32 = unsafe { std::mem::transmute(code) };
    unsafe { f(first) }.to_bits() as u64
}

fn f32_of(st: &State, code: Code, s: &Scene) -> Option<f32> {
    let bits = call_at(st, get_f32 as *const () as usize, code, &[(st.host.base + code.0) as u64, s.id])?;
    Some(f32::from_bits(bits as u32)).filter(|v| v.is_finite())
}

/// Moves a scene to another time of it.
fn seek(st: &State, s: &Scene, seconds: f32) -> bool {
    if !TIME_CODE.iter().all(|c| c.ok(&st.host)) {
        return false;
    }
    let mut handle = [0u64; 4];
    let out = (&raw mut handle) as u64;
    let valid = call(st, HANDLE, &[out, s.id]).and_then(|_| {
        let number = unsafe { (&raw const handle[1]).read_volatile() } & 0xffff_ffff;
        call(st, VALID, &[number])
    });
    if valid.is_none_or(|v| v & 0xff == 0) {
        return false;
    }
    let args = [(st.host.base + SET_TIME.0) as u64, out, seconds.to_bits() as u64, 0];
    call_at(st, give_f32 as *const () as usize, SET_TIME, &args).is_some()
}

/// Takes a set that plays to another place, and looks once whether it got there.
fn place(st: &State, dj: &mut Dj, playing_ms: u64) {
    match dj.place {
        Place::Any if !TIME_CODE.iter().all(|c| c.ok(&st.host)) || playing_ms > PLACE_MS => {
            st.host.log("[VYB-SHOW] the set starts at its beginning");
            dj.place = Place::Done;
        }
        Place::Any if is(st, PLAYING, &dj.scene) => {
            let (Some(time), Some(part)) = (f32_of(st, TIME, &dj.scene), f32_of(st, PROGRESS, &dj.scene)) else {
                return;
            };
            if let Some(to) = somewhere(time / part, chance()) {
                let done = seek(st, &dj.scene, to);
                let word = if done { "goes on" } else { "does not go on" };
                st.host.log(&format!("[VYB-SHOW] the set {word} from {} of {}", minutes(to), minutes(time / part)));
                dj.place = if done { Place::Sent(to) } else { Place::Done };
            }
        }
        Place::Sent(to) if playing_ms >= 30_000 => {
            let time = f32_of(st, TIME, &dj.scene).unwrap_or(0.0);
            st.host.log(&format!(
                "[VYB-SHOW] 30 s after its start the set is at {} (from {})",
                minutes(time),
                minutes(to)
            ));
            dj.place = Place::Done;
        }
        _ => {}
    }
}

fn create(st: &State, hash: u32) -> Option<Scene> {
    let mut out = 0u64;
    let args = [&raw mut out as u64, hash as u64, CREATE_FLAGS, 0, 0, 1];
    call(st, Code(CREATE, &[]), &args)?;
    let object = unsafe { (&raw const out).read_volatile() };
    if object == 0 {
        st.host.log(&format!("[VYB-SHOW] the game did not create scene {hash:08X}"));
        return None;
    }
    let slot = call(st, HOLD, &[object])? & 0xffff_ffff;
    let slot_at = (0..8).find_map(|i| {
        let table = st.host.read_u64(st.host.base + HOLD_TABLES + i * HOLD_TABLE_SIZE + 8)? as usize;
        let at = table.checked_add(slot as usize * 8).filter(|_| table != 0)?;
        (st.host.read_u64(at) == Some(object)).then_some(at)
    });
    let id = st.host.read_u64(object as usize + 0x10).unwrap_or(0);
    let (Some(slot_at), true) = (slot_at, id != 0) else {
        call(st, RELEASE, &[slot]);
        st.host.log(&format!("[VYB-SHOW] scene {hash:08X} has no number or slot"));
        return None;
    };
    Some(Scene { id, slot, slot_at })
}

/// Ends a scene. After a loaded save the table can belong to other objects: release only what is still ours.
fn drop_scene(st: &State, s: Scene) {
    call(st, END, &[s.id, 1, 0, 0]);
    call(st, END_2, &[s.id, 1, 1, 1]);
    release(st, s);
}

fn release(st: &State, s: Scene) {
    let object = st.host.read_u64(s.slot_at).unwrap_or(0) as usize;
    if object != 0 && st.host.read_u64(object + 0x10) == Some(s.id) {
        call(st, RELEASE, &[s.slot]);
    }
}

fn is(st: &State, code: Code, s: &Scene) -> bool {
    call(st, code, &[s.id]).is_some_and(|v| v & 0xff != 0)
}

fn var(st: &State, s: &Scene, name: u32, value: u32) {
    call(st, VAR, &[s.id, name as u64, value as u64, 0]);
}

fn load_dj(st: &State) -> Option<Scene> {
    let s = create(st, DJ)?;
    var(st, &s, DJ_SET, 0x44B5_BB44);
    var(st, &s, 0x4575_4E6A, 0x794A_372F);
    call(st, ACTIVE_AUDIO, &[DJ as u64]);
    call(st, START, &[s.id]);
    Some(s)
}

/// Loads the DJ, starts the set once the lights run, and starts another when it ends. False = it does not work.
fn keep_dj(st: &State, show: &mut Show, now: u64) -> bool {
    let running = show.phase == Phase::Party;
    let Some(dj) = &mut show.dj else {
        show.dj = load_dj(st).map(|scene| Dj { scene, created: now, played: None, place: Place::Done });
        return show.dj.is_some();
    };
    match dj.played {
        None if running
            && (now.saturating_sub(show.wanted.max(dj.created)) >= LOAD_MS || is(st, LOADED, &dj.scene)) =>
        {
            let (set, name) = SETS[show.sets % SETS.len()];
            show.sets += 1;
            st.host.log(&format!("[VYB-SHOW] DJ set: {name}"));
            var(st, &dj.scene, DJ_SET, set);
            call(st, PLAY, &[dj.scene.id]);
            dj.played = Some(now);
            // the next sets of a visit follow on, so they start at their beginning
            if !std::mem::replace(&mut show.visited, true) {
                dj.place = Place::Any;
            }
        }
        Some(at) if now - at >= 20_000 && !is(st, PLAYING, &dj.scene) => {
            show.dj_bad = if now - at < 60_000 { show.dj_bad + 1 } else { 0 };
            st.host.log(&format!("[VYB-SHOW] the DJ's set ended after {} s", (now - at) / 1000));
            if let Some(dj) = show.dj.take() {
                drop_scene(st, dj.scene);
            }
        }
        Some(at) => place(st, dj, now - at),
        _ => {}
    }
    show.dj_bad < 2
}

fn load_party(st: &State, into: &mut Vec<Scene>) -> Option<()> {
    let s = create(st, PARTY_LIGHTS)?;
    var(st, &s, 0x70B0_B622, 0x3370_8F29);
    for (name, on) in [(0xA356_F44Bu32, 1), (0x5EC5_F601, 1), (0x8610_BC25, 0)] {
        call(st, FLAG, &[s.id, name as u64, on, on]);
    }
    call(st, START, &[s.id]);
    var(st, &s, 0x70B0_B622, 0x131C_6F4E);
    into.push(s);
    let s = create(st, PARTY_LIGHTS_2)?;
    var(st, &s, 0x70B0_B622, 0xBC6E_7E53);
    call(st, START, &[s.id]);
    into.push(s);
    let s = create(st, PARTY_LIGHTS_3)?;
    call(st, START, &[s.id]);
    into.push(s);
    Some(())
}

/// What to do in a phase. Kept apart from the game so that it can be tested.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Stay,
    Load,
    Play,
    Restart,
    Fail,
}

/// `in_phase`: ms in this phase; `wanted`: ms since it is to play, None = only prepare.
fn step(phase: Phase, in_phase: u64, wanted: Option<u64>, loaded: bool, playing: bool) -> Step {
    match phase {
        // the old scenes need a moment to end
        Phase::Off if in_phase >= REST_MS => Step::Load,
        Phase::Loading if wanted.is_some_and(|w| loaded || w.min(in_phase) >= LOAD_MS) => Step::Play,
        Phase::Party if in_phase >= 20_000 && !playing => {
            if in_phase < 60_000 {
                Step::Fail
            } else {
                Step::Restart
            }
        }
        _ => Step::Stay,
    }
}

/// Ends the lights; the DJ stays.
fn clear_lights(st: &State, show: &mut Show) {
    for s in show.lights.drain(..) {
        drop_scene(st, s);
    }
}

fn clear(st: &State, show: &mut Show) {
    clear_lights(st, show);
    if let Some(dj) = show.dj.take() {
        drop_scene(st, dj.scene);
    }
    if std::mem::take(&mut show.music) {
        call(st, MUSIC, &[MUSIC_STOP as u64]);
    }
    show.dj_bad = 0;
    show.visited = false;
}

/// Called a few times a second; `want` = `OFF`, `PREPARE` or `PLAY_NOW`.
pub fn tick(st: &State, want: u32) -> Reply {
    let Ok(mut guard) = SHOW.lock() else { return Reply::Failed };
    let show = &mut *guard;
    let now = now_ms(st);
    let before = show.phase;
    let left = want < PLAY_NOW && show.wanted != 0;
    show.wanted = match (want >= PLAY_NOW, show.wanted) {
        (true, 0) => now,
        (true, since) => since,
        _ => 0,
    };
    if want == OFF || left {
        clear(st, show);
        show.phase = Phase::Off;
    } else {
        let loaded = show.phase == Phase::Loading && show.lights.iter().all(|s| is(st, LOADED, s));
        let playing = show.phase == Phase::Party && show.lights.iter().all(|s| is(st, PLAYING, s));
        if loaded && !show.loaded {
            st.host.log(&format!("[VYB-SHOW] loaded after {} ms", now.saturating_sub(show.since)));
        }
        show.loaded = loaded;
        let wanted = (show.wanted != 0).then(|| now.saturating_sub(show.wanted));
        show.phase = match step(show.phase, now.saturating_sub(show.since), wanted, loaded, playing) {
            Step::Stay => show.phase,
            Step::Load if !ALL_CODE.iter().all(|c| c.ok(&st.host)) => {
                st.host.log("[VYB-SHOW] this game version is not known: no mission show");
                Phase::Failed
            }
            Step::Load => match load_party(st, &mut show.lights) {
                Some(()) => Phase::Loading,
                None => Phase::Failed,
            },
            Step::Play => {
                for s in &show.lights {
                    call(st, PLAY, &[s.id]);
                }
                call(st, MUSIC, &[MUSIC_START as u64]);
                show.music = true;
                Phase::Party
            }
            Step::Restart => {
                clear_lights(st, show);
                Phase::Off
            }
            Step::Fail => Phase::Failed,
        };
        if !matches!(show.phase, Phase::Off | Phase::Failed) && !keep_dj(st, show, now) {
            show.phase = Phase::Failed;
        }
        if show.phase == Phase::Failed && before != Phase::Failed {
            clear(st, show);
        }
    }
    LIGHTS_ON.store(show.phase == Phase::Party, Ordering::Release);
    if show.phase != before {
        st.host.log(&format!("[VYB-SHOW] {before:?} -> {:?} after {} ms", show.phase, now.saturating_sub(show.since)));
        show.since = now;
    }
    // the lights start over while the DJ goes on
    let going = show.dj.as_ref().is_some_and(|d| d.played.is_some());
    match show.phase {
        Phase::Failed => Reply::Failed,
        Phase::Off | Phase::Loading if going => Reply::Running,
        Phase::Off => Reply::Off,
        Phase::Loading => Reply::Loading,
        _ => Reply::Running,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the show with a game that loads in `load` ms and whose lights stop after `end` ms. The player is
    /// near from the start and comes in after `enter` ms.
    fn run(load: u64, end: u64, enter: u64, total: u64) -> Vec<(u64, Phase)> {
        let (mut phase, mut since, mut log) = (Phase::Off, 0, Vec::new());
        for now in (0..total).step_by(250) {
            let t = now - since;
            let wanted = now.checked_sub(enter);
            let new = match step(phase, t, wanted, t >= load, phase == Phase::Party && t < end) {
                Step::Stay => continue,
                Step::Load => Phase::Loading,
                Step::Play => Phase::Party,
                Step::Restart => Phase::Off,
                Step::Fail => Phase::Failed,
            };
            log.push((now, new));
            (phase, since) = (new, now);
        }
        log
    }

    #[test]
    fn goes_straight_to_the_party_and_stays() {
        let phases: Vec<_> = run(5_000, u64::MAX, 0, 400_000).iter().map(|x| x.1).collect();
        assert_eq!(phases, [Phase::Loading, Phase::Party]);
    }

    #[test]
    fn prepared_it_plays_at_once_and_not_before() {
        assert_eq!(run(5_000, u64::MAX, 60_000, 100_000).last(), Some(&(60_000, Phase::Party)));
        assert_eq!(run(5_000, u64::MAX, u64::MAX, 100_000).last().unwrap().1, Phase::Loading);
    }

    #[test]
    fn slow_loading_does_not_hang() {
        assert_eq!(run(u64::MAX, u64::MAX, 60_000, 100_000).last(), Some(&(75_000, Phase::Party)));
    }

    #[test]
    fn starts_again_when_the_lights_end() {
        let l = run(5_000, 90_000, 0, 300_000);
        assert!(l.iter().filter(|x| x.1 == Phase::Party).count() >= 2, "{l:?}");
        assert!(l.iter().all(|x| x.1 != Phase::Failed));
    }

    #[test]
    fn lights_that_never_play_give_up() {
        assert_eq!(run(5_000, 0, 0, 400_000).last().unwrap().1, Phase::Failed);
    }

    #[test]
    fn a_set_goes_on_from_anywhere_but_its_end() {
        assert_eq!(somewhere(1200.0, 0.0), Some(0.0));
        assert_eq!(somewhere(1200.0, 0.5), Some(450.0));
        assert_eq!(somewhere(1200.0, 1.0), Some(900.0));
        // not known yet, or not read right
        for length in [0.0, -1.0, 60.0, 1e9, f32::NAN, f32::INFINITY] {
            assert_eq!(somewhere(length, 0.5), None, "{length}");
        }
        assert!((0..1000).map(|_| chance()).all(|c| (0.0..1.0).contains(&c)));
        assert_eq!(minutes(605.9), "10:05");
    }

    #[test]
    fn fractions_pass_through_the_guarded_call() {
        unsafe extern "win64" fn store(to: u64, v: f32, third: u64) {
            unsafe { (to as *mut f32).write(v + third as f32) };
        }
        unsafe extern "win64" fn load(from: u64) -> f32 {
            unsafe { (from as *const f32).read() }
        }
        let mut v = 0f32;
        let at = (&raw mut v) as u64;
        unsafe { give_f32(store as *const () as usize, at, 300.25f32.to_bits() as u64, 2) };
        assert_eq!(unsafe { get_f32(load as *const () as usize, at) }, 302.25f32.to_bits() as u64);
    }

    #[test]
    fn lights_get_time_to_start() {
        assert_eq!(step(Phase::Party, 5_000, Some(0), false, false), Step::Stay);
    }
}
