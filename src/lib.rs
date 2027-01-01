//! Club VYB: a native PengVIn mod for GTA VI 1.0.2.1 that brings the club to life in free roam.
//!
//! - `drive`: where the player is, and what has to run there
//! - `show`: the party lights and the DJ's sets of the mission; `dj`: the DJ at his desk
//! - `room`: props, smoke and light groups; `screens`: the video on the screens and stairs
//! - `crowd`: the guests; `doors`, `rules`, `menu`: open doors, no running or weapons, the switches
//! - here: the hooks, among them the one that lets the map show the game's own card for the club's icon
//!
//! Reads of the game's memory are guarded, and every callback catches panics.

mod abi;
mod crowd;
mod crowd_places;
mod crowd_points;
mod dj;
mod door_ids;
mod doors;
mod drive;
mod menu;
mod room;
mod rules;
mod screens;
mod show;

use abi::{Host, RegsEx};
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

/// Image size and link timestamp of 1.0.2.1: every address in this plugin belongs to this build only.
const GAME_BUILD: (u32, u32) = (0x0B06_D000, 0x6AF7_83D4);
const VERSION: &str = env!("CARGO_PKG_VERSION");

// The hooked functions and their first bytes.
/// `(pin, render target, movie)`: `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY`.
const UPDATE_MOVIE: usize = 0x03c2_1ae0;
const UPDATE_MOVIE_CODE: [u8; 10] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x44, 0x89, 0xc7];
/// `(entity bucket, owner, &model, a4, a5)`: creates one mesh light from its model id.
const NEW_MESH_LIGHT: usize = 0x00c3_2580;
const NEW_MESH_LIGHT_CODE: [u8; 15] =
    [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x41, 0x89, 0xcf];
/// `(handler, mesh light)`: builds what is drawn of it. Runs on render jobs.
const DRAW_MESH_LIGHT: usize = 0x0517_1220;
const DRAW_MESH_LIGHT_CODE: [u8; 16] =
    [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28];

/// VYB in the game's own list of places. Its icon is switched off there, and the game deletes any blip
/// written into the list, so only the lookup "which place is this blip" is answered for our blip.
const VYB_PLACE: u32 = 0x9864_A5FC;
/// `(u32* out, u32 blip, u32* icon_index, bool)`: `*out` = place of the blip, 0 when it has none.
const BLIP_PLACE: usize = 0x02f6_a7c0;
const BLIP_PLACE_CODE: [u8; 16] =
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x48];
/// The game's hash table of places: group count (u32, power of two), then the groups (pointer).
/// Group = 16 control bytes + 16 slots of { u32 hash, 4 bytes, place }.
const PLACES: usize = 0x09e2_5070;
const PLACE_GROUP: usize = 0xd10;
const PLACE_SLOT: usize = 0xd0;

/// Same search as the game's own (RVA 0x2F04FE0), but read only. Do NOT call that function from the
/// blip hook: with that call the club's pillars never got pinned on a fresh start (0 of 4, without it 4 of 4).
fn find_place(host: &Host, hash: u32) -> Option<usize> {
    let groups = host.read_u32(host.base + PLACES)?;
    let table = host.read_u64(host.base + PLACES + 8)? as usize;
    if !groups.is_power_of_two() || table == 0 {
        return None;
    }
    let mut group = (hash >> 7) & (groups - 1);
    for _ in 0..groups.min(64) {
        let at = table + group as usize * PLACE_GROUP;
        let mut control = [0u8; 16];
        if !host.read(at, &mut control) {
            return None;
        }
        for (i, c) in control.iter().enumerate() {
            let slot = at + 16 + i * PLACE_SLOT;
            if u32::from(*c) == hash & 0x7f && host.read_u32(slot) == Some(hash) {
                return Some(slot + 8);
            }
        }
        if control.contains(&0x80) {
            return None;
        }
        group = (group + 1) & (groups - 1);
    }
    None
}
/// The plugin's map blip that stands for the club, 0 = none.
static MAP_BLIP: AtomicU32 = AtomicU32::new(0);
thread_local! {
    static BLIP_PLACE_OUT: Cell<usize> = const { Cell::new(0) };
}

unsafe extern "C" fn before_blip_place(_user: usize, regs_ptr: *mut RegsEx) {
    if regs_ptr.is_null() {
        return;
    }
    let (out, blip) = unsafe { ((*regs_ptr).rcx as usize, (*regs_ptr).rdx as u32) };
    run_guarded(|_| {
        let ours = blip != 0 && blip == MAP_BLIP.load(Ordering::Relaxed);
        BLIP_PLACE_OUT.set(if ours { out } else { 0 });
    });
}

unsafe extern "C" fn after_blip_place(_user: usize, _regs_ptr: *mut RegsEx) {
    run_guarded(|st| {
        let out = BLIP_PLACE_OUT.take() as *mut u32;
        if out.is_null() {
            return;
        }
        // Callers use the place without a null check, so answer only while VYB is loaded with its icon records.
        let Some(place) = find_place(&st.host, VYB_PLACE) else { return };
        if st.host.read_u32(place + 0x4c).unwrap_or(0) == 0 || st.host.read_u64(place + 0x50).unwrap_or(0) == 0 {
            return;
        }
        // SAFETY: the game has just written its answer through this pointer.
        unsafe {
            if out.read() == 0 {
                out.write(VYB_PLACE);
            }
        }
    });
}
static HOOK_GATE: AtomicU64 = AtomicU64::new(1);

struct State {
    host: Host,
    write: Option<unsafe extern "C" fn(usize, *const u8, usize) -> bool>,
    call_win64: Option<unsafe extern "C" fn(usize, *const u64, usize, *mut u64, *mut u32) -> bool>,
    start: Instant,
}

static STATE: OnceLock<State> = OnceLock::new();

fn read_u8(host: &Host, at: usize) -> Option<u8> {
    let mut b = [0u8; 1];
    host.read(at, &mut b).then_some(b[0])
}

fn run_guarded<F: FnOnce(&State)>(f: F) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(st) = STATE.get() {
            f(st);
        }
    }));
}

/// Since the plugin started, never 0.
fn now_ms(st: &State) -> u64 {
    st.start.elapsed().as_millis() as u64 + 1
}

/// `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY(MAP_PIN, command << 24 | value, -1)` is how the plugin gets into the game's
/// script lock: `MAP_PIN` resolves to nothing, so the game does nothing with it, and the hook does the work.
const MAP_PIN: i32 = 0x56_5942;
/// Keeps the show going (value = `show::OFF`, `PREPARE` or `PLAY_NOW`). The other command is `doors::DOOR_CMD`.
const SHOW_CMD: u32 = 0xdd;
thread_local! {
    /// What the native returns on this thread instead of false, 0 = leave it.
    static REPLY: Cell<u32> = const { Cell::new(0) };
    /// The staircase that the game is making on this thread, see `before_new_mesh_light`.
    static STAIRS: Cell<MeshLight> = const { Cell::new([0; 6]) };
}
/// What a mesh light is made from: the id of its mesh, and four flags at 0x25 to 0x28.
type MeshLight = [u64; 6];

unsafe extern "C" fn before_update_movie(_user: usize, regs: *mut RegsEx) {
    if regs.is_null() {
        return;
    }
    let r = unsafe { *regs };
    let (pin, value, movie) = (r.rcx as i32, r.rdx as u32, r.r8 as i32);
    run_guarded(|st| {
        REPLY.set(0);
        if pin != MAP_PIN {
            screens::watch(st, pin, value, movie);
        } else if movie == -1 {
            let reply = match value >> 24 {
                doors::DOOR_CMD => doors::answer(st, value & 0xffff),
                SHOW_CMD => show::tick(st, value & 3) as u32,
                _ => 0,
            };
            REPLY.set(reply);
        }
    });
}

unsafe extern "C" fn after_update_movie(_user: usize, regs: *mut RegsEx) {
    run_guarded(|_| {
        let reply = REPLY.take();
        if reply != 0 && !regs.is_null() {
            unsafe { (*regs).rax = reply as u64 };
        }
    });
}

/// Gives the club's staircases the mesh that plays the video on all of them. The game reads more than the id through
/// this pointer, so it gets a copy of its own data with another id.
unsafe extern "C" fn before_new_mesh_light(_user: usize, regs: *mut RegsEx) {
    if regs.is_null() {
        return;
    }
    let from = unsafe { (*regs).r8 } as usize;
    run_guarded(|st| {
        let read = |at: usize, out: &mut [u8]| st.host.read(at, out);
        if let Some(copy) = whole_stairs(&read, from) {
            STAIRS.set(copy);
            // the game uses it during this call only, and on this thread
            unsafe { (*regs).r8 = STAIRS.with(Cell::as_ptr) as u64 };
        }
    });
}

/// For one of the club's half staircases: the same mesh light with the whole staircase as its mesh.
fn whole_stairs(read: &dyn Fn(usize, &mut [u8]) -> bool, from: usize) -> Option<MeshLight> {
    let mut id = [0u8; 8];
    if !read(from, &mut id) {
        return None;
    }
    let full = screens::full_stairs(u64::from_le_bytes(id))?;
    let mut all = [0u8; size_of::<MeshLight>()];
    if !read(from, &mut all) {
        return None;
    }
    let mut copy: MeshLight = std::array::from_fn(|i| u64::from_le_bytes(all.as_chunks::<8>().0[i]));
    copy[0] = full;
    Some(copy)
}

/// Runs on render jobs for every mesh light: must not lock or allocate.
unsafe extern "C" fn before_draw_mesh_light(_user: usize, regs: *mut RegsEx) {
    if regs.is_null() {
        return;
    }
    let child = unsafe { (*regs).rdx };
    run_guarded(|st| {
        if let Some(i) = screens::to_light(child) {
            screens::before_draw(st, child as usize, i);
        }
    });
}

struct ClubVyb;

pengvin_mod::declare_mod!(ClubVyb);

impl pengvin_mod::NativeMod for ClubVyb {
    fn init(api: pengvin_mod::Host) -> Result<Self, String> {
        let host = Host::new(api);
        if (host.image_size, host.timestamp) != GAME_BUILD {
            return Err("this is not game version 1.0.2.1, the plugin stays off".into());
        }
        let memory = *api.memory().raw();
        let state =
            State { host, write: Some(memory.write), call_win64: Some(memory.call_win64), start: Instant::now() };
        if STATE.set(state).is_err() {
            return Err("started twice".into());
        }
        let Some(st) = STATE.get() else { return Err("no state".into()) };

        type Hook = (&'static str, usize, &'static [u8], abi::HookCallback, Option<abi::HookCallback>);
        let specs: [Hook; 4] = [
            ("BlipPlace", BLIP_PLACE, &BLIP_PLACE_CODE, before_blip_place, Some(after_blip_place)),
            ("UpdateMovie", UPDATE_MOVIE, &UPDATE_MOVIE_CODE, before_update_movie, Some(after_update_movie)),
            ("NewMeshLight", NEW_MESH_LIGHT, &NEW_MESH_LIGHT_CODE, before_new_mesh_light, None),
            ("DrawMeshLight", DRAW_MESH_LIGHT, &DRAW_MESH_LIGHT_CODE, before_draw_mesh_light, None),
        ];
        let hooks = api.hooks();
        let (mut placed, mut summary) = (0, String::new());
        for (name, at, code, before, after) in specs {
            let ok = unsafe { hooks.stage_entry(host.base + at, code, Some(before), after, 0, Some(&HOOK_GATE)) };
            placed += ok as usize;
            summary += &format!(" {name}={}", if ok { "OK" } else { "SKIP" });
        }
        host.log(&format!("club-vyb-screens v{VERSION}: installed {placed}/{} hooks |{summary}", specs.len()));
        if placed == 0 {
            HOOK_GATE.store(0, Ordering::Relaxed);
            return Err("no hook could be placed".into());
        }

        menu::init(st, api.config());
        if drive::init(st, api.natives()) {
            dj::init(api.memory_ext());
        }
        Ok(Self)
    }

    fn tick(&self, _frame: u32, _dt: f64, player_ready: bool) {
        drive::tick(player_ready);
    }

    fn shutdown(&self) {
        dj::stop();
        HOOK_GATE.store(0, Ordering::Relaxed);
        run_guarded(|st| st.host.log(&format!("--- club-vyb-screens v{VERSION} shutdown ---")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_staircase_keeps_its_flags() {
        let mut light: Vec<u8> = (0..0x30).collect();
        light[..8].copy_from_slice(&0xD87B_1FF3_CE31_AB8B_u64.to_le_bytes());
        let read = |at: usize, out: &mut [u8]| {
            let part = light.get(at..at + out.len());
            part.map(|p| out.copy_from_slice(p)).is_some()
        };
        let copy: Vec<u8> = whole_stairs(&read, 0).unwrap().iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(copy[..8], 0xFCDB_640C_ED44_6B73_u64.to_le_bytes());
        assert_eq!(copy[8..], light[8..]);
        // another mesh, and data that ends too early
        assert_eq!(whole_stairs(&read, 8), None);
        let short = |at: usize, out: &mut [u8]| out.len() <= 8 && read(at, out);
        assert_eq!(whole_stairs(&short, 0), None);
    }
}
