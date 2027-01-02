//! The club's video on its three big screens and eleven stairs.
//!
//! Each of them is a 1 cm holder (`light_spo`) whose visible surface is a child mesh light. `bind` makes the calls
//! that the game makes for its own screens, in the same order. Without the mission's show the surfaces are authored
//! dark, so `keep_lit` and `before_draw` light them; while the show runs it colours them itself (`hand_over`).
//!
//! All of it runs inside the game's own function that the plugin hooks (`watch`), except `before_draw`, which is
//! called from render jobs and must not lock or allocate.
use super::{State, now_ms, read_u8, show};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The render target that `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY` is called with for these holders.
const TARGET: u32 = 0x0C98_E4B0;
const HOLDERS: [u64; 2] = [0xFE29_8E86_D514_74D6, 0xDE6F_E246_9541_CEA1]; // light_spo, light_spo_int
const SCREEN_01: u64 = 0x2EFD_9635_E671_F0E3;

// Functions of game build 1.0.2.1.
const RESOLVE_PIN: usize = 0x03c2_1b20;
const LIGHTS_DATA: usize = 0x0516_2130;
const ATTACH_MOVIE: usize = 0x0181_8b00;
const MOVIE_TEXTURE: usize = 0x00dc_57f0;
const LIGHT_CHILD: usize = 0x0553_a880;
const REGISTER_MODEL: usize = 0x0261_7f00;
const UPDATE_MOVIE: usize = 0x01a0_1820;
const PASS_TO_CHILD: usize = 0x012c_e920;
const NEW_SLOT: usize = 0x0198_6c90;
const SET_ENTITY_SLOT: usize = 0x01e1_2d50;
const SET_SLOT_MOVIE: usize = 0x0261_7ab0;
const TARGET_STATE: usize = 0x0548_68d0;
const UNPAUSE: usize = 0x03a1_b690;
const FIND_MOVIE: usize = 0x0005_1b60;
const PLAY: usize = 0x0174_3c70;
const IS_PAUSED: usize = 0x03a1_b6f0;
const MARK_VISIBLE: usize = 0x0546_16c0;
const ENABLE_LIGHTS: usize = 0x054f_4350;
/// `(entity, hide, with children)`.
const SET_HIDDEN: usize = 0x0140_0930;
/// The game has this many render target slots.
const SLOTS: std::ops::Range<i32> = 0..40;
const NONE: u64 = u32::MAX as u64;

/// The club staircases are authored with the VU-meter mesh, which plays the video on one half only (its other half
/// has a static material). Same place and size, whole-staircase video mesh instead.
static STAIRS_FULL: [(u64, u64); 8] = [
    (0xD87B_1FF3_CE31_AB8B, 0xFCDB_640C_ED44_6B73), // 01 left
    (0xCBF3_2648_6576_4361, 0xF13D_C0D0_0268_F43F), // 01 right
    (0xC76F_1ACB_E663_6DFA, 0x973D_FB8F_CA88_F06F), // 02 left
    (0xF806_55D7_E1E5_25AE, 0x7119_99B9_7562_440E), // 02 right
    (0x1236_9EA5_2C7A_E8CC, 0x6906_EF77_EDD2_8409), // 03 left
    (0xA53E_4048_9E17_FBD4, 0xDB89_6E5E_EA23_386E), // 03 right
    (0xA515_688C_330C_EB25, 0xDD11_E158_CEE8_FE8C), // 04 left
    (0x3606_F133_9232_D093, 0xB02F_E5A1_A4CE_E528), // 04 right
];

// A mesh light: its emitters (0x50 bytes each), which the game rewrites, and the light attributes they come from.
const EMITTER: usize = 0x50;
const EM_INTENSITY: usize = 0x0c;
const EM_COLOR: usize = 0x1c;
const EM_FLAGS: usize = 0x44;
/// `flags & HIDE_MASK == HIDDEN` makes the game skip the emitter.
const HIDE_MASK: u8 = 0x18;
const HIDDEN: u8 = 0x08;
const ENABLED: u8 = 0x02;
const ATTR_INTENSITY: usize = 0x2c;
const ATTR_COLOR: usize = 0x3c;
const ATTR_FLAGS: usize = 0xf0;
/// Set on the stairs: a plain glowing surface, no light record.
const EMISSIVE_ONLY: u32 = 0x200;
const WHITE: u32 = 0xffff_ffff;

/// A mesh light to be lit right before it is drawn: the game puts the authored black back between the tick and the
/// drawing, so a write from the tick never reaches the screen.
struct Drawn {
    child: AtomicU64,
    guid: AtomicU64,
    /// Last `keep_lit`, 0 = not in use.
    seen_ms: AtomicU64,
}
const DRAWN_MS: u64 = 3_000;
static DRAWN: [Drawn; 64] =
    [const { Drawn { child: AtomicU64::new(0), guid: AtomicU64::new(0), seen_ms: AtomicU64::new(0) } }; 64];

/// What an emitter was before it was lit.
#[derive(Clone, Copy)]
struct Before {
    hidden: bool,
    color: u32,
    intensity: u32,
    /// Flags and colour written over it.
    last: (u8, u32),
}

impl Before {
    fn back(&self, flags: u8) -> (u8, u32, u32) {
        (if self.hidden { flags | HIDDEN } else { flags }, self.color, self.intensity)
    }

    /// What to put back when the show takes over: nothing once the game has written its own values since.
    fn hand_over(&self, flags: u8, color: u32) -> Option<(u8, u32, u32)> {
        ((flags, color) == self.last).then(|| self.back(flags))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Only remember which surfaces are off, before the game switches all of them on.
    Note,
    /// Make the surfaces visible (remembers the original values).
    Light,
    /// Put the original values back.
    Restore,
    /// The mission's show colours the emitters: undo what is still ours, then leave them alone.
    HandOver,
}

#[derive(Default)]
struct Screens {
    /// Pin -> movie that it shows.
    bound: HashMap<i32, i32>,
    /// Pin -> render target slot, used again so that the game's 40 never run out.
    slots: HashMap<i32, i32>,
    /// (holder, mesh, emitter) -> before.
    emitters: HashMap<(u32, u32, u32), Before>,
    /// Emitters that were off. They stay on while the show has them, so `Before` cannot hold this.
    switched_on: HashSet<(u32, u32, u32)>,
    /// Light attribute that was black -> that colour.
    attributes: HashMap<usize, u32>,
    /// The pin whose looks keep the movie running: the first one, or the first big screen once it is there.
    movie_pin: Option<(i32, bool)>,
    logged: HashSet<String>,
}
static SCREENS: Mutex<Option<Screens>> = Mutex::new(None);
/// The game may call the hooked function again from within our calls.
static BUSY: AtomicBool = AtomicBool::new(false);

fn call(st: &State, rva: usize, args: &[u64]) -> Option<u64> {
    let (mut ret, mut signal) = (0u64, 0u32);
    let ok = unsafe { (st.call_win64?)(st.host.base + rva, args.as_ptr(), args.len(), &mut ret, &mut signal) };
    (ok && signal == 0).then_some(ret)
}

/// The same, with 0 as failure.
fn pointer(st: &State, rva: usize, args: &[u64]) -> usize {
    call(st, rva, args).unwrap_or(0) as usize
}

fn u32_at(st: &State, at: usize) -> u32 {
    st.host.read_u32(at).unwrap_or(0)
}

fn model(st: &State, entity: usize) -> u64 {
    let info = if entity == 0 { 0 } else { st.host.read_u64(entity + 0x20).unwrap_or(0) as usize };
    if info == 0 { 0 } else { st.host.read_u64(info + 0x60).unwrap_or(0) }
}

impl Screens {
    fn log_once(&mut self, st: &State, line: String) {
        if self.logged.len() < 512 && self.logged.insert(line.clone()) {
            st.host.log(&line);
        }
    }

    /// One call for a holder: shows movie `handle` on it, or none with a negative `handle`.
    fn look(&mut self, st: &State, pin: i32, handle: i32) {
        let bound = self.bound.get(&pin).copied();
        let change = if handle >= 0 { bound != Some(handle) } else { bound.is_some() };
        if !change && handle < 0 {
            return;
        }
        let holder = pointer(st, RESOLVE_PIN, &[pin as u32 as u64]);
        if change {
            if handle < 0 {
                self.bound.remove(&pin);
            }
            if holder == 0 {
                return self.log_once(st, format!("[VYB-SCREEN] pin={pin} is not loaded"));
            }
            if !HOLDERS.contains(&model(st, holder)) {
                return self.log_once(st, format!("[VYB-SCREEN] pin={pin} is no screen: {:016X}", model(st, holder)));
            }
            if handle < 0 {
                self.unbind(st, pin, holder);
            } else {
                self.bind(st, pin, holder, handle);
            }
            return;
        }
        if self.movie_pin.is_some_and(|(p, _)| p == pin) {
            keep_playing(st, handle);
        }
        if holder != 0 {
            let mode = if show::lights_on() { Mode::HandOver } else { Mode::Light };
            self.emitters(st, holder, mode);
        }
    }

    fn unbind(&mut self, st: &State, pin: i32, holder: usize) {
        self.emitters(st, holder, Mode::Restore);
        if let Some(slot) = self.slots.get(&pin).filter(|s| SLOTS.contains(s)) {
            call(st, SET_SLOT_MOVIE, &[*slot as u64, 0]);
        }
        call(st, UPDATE_MOVIE, &[holder as u64, 0, 0, 0]);
        call(st, ATTACH_MOVIE, &[NONE, holder as u64]);
    }

    /// Steps in the order of the game's own code for the mission's screens.
    fn bind(&mut self, st: &State, pin: i32, holder: usize, handle: i32) {
        let entity = holder as u64;
        let texture = movie_texture(st, handle);
        if texture == 0 {
            return self.log_once(st, format!("[VYB-SCREEN] pin={pin} waits for the movie"));
        }
        let paused = call(st, IS_PAUSED, &[texture]).is_some_and(|v| v & 0xff != 0);
        call(st, if paused { UNPAUSE } else { PLAY }, &[texture]);
        let movie = pointer(st, FIND_MOVIE, &[texture]);
        if movie != 0 {
            call(st, MARK_VISIBLE, &[movie as u64, 1]);
        }

        let slot = self.slot(st, pin, entity);
        if let Some(slot) = slot {
            call(st, SET_ENTITY_SLOT, &[entity, slot as u64, NONE]);
            call(st, SET_SLOT_MOVIE, &[slot as u64, texture]);
        }

        let guid = u32_at(st, holder + 0x9c);
        let (mut lights, mut child) = (0, 0);
        if guid != 0 {
            lights = pointer(st, LIGHTS_DATA, &[guid as u64]);
            child = pointer(st, LIGHT_CHILD, &[guid as u64, 0]);
        }
        let light_count = if lights != 0 { u32_at(st, lights + 0x2c) } else { 0 };
        if lights != 0 {
            self.emitters(st, holder, Mode::Note);
            call(st, ENABLE_LIGHTS, &[lights as u64, 1]);
        }
        let visible = |e: usize| u32_at(st, e + 0x34) & 1 != 0;
        if !visible(holder) || child != 0 && !visible(child) {
            call(st, SET_HIDDEN, &[entity, 0, 1]);
        }
        let surface = model(st, child);
        if surface != 0 {
            call(st, REGISTER_MODEL, &[surface]);
        }
        let updated = call(st, UPDATE_MOVIE, &[entity, 0, texture, 0]).is_some();
        let passed = child != 0 && call(st, PASS_TO_CHILD, &[child as u64, 0]).is_some();
        call(st, TARGET_STATE, &[entity, 0]);
        if child != 0 {
            let state = pointer(st, TARGET_STATE, &[child as u64, 0]);
            if let Some(slot) = slot
                && state != 0
                && u32_at(st, state + 0x70) >> 16 == 0xffff
            {
                call(st, SET_ENTITY_SLOT, &[child as u64, slot as u64, NONE]);
            }
        }
        if light_count > 0 {
            call(st, ATTACH_MOVIE, &[handle as u64, entity]);
        }

        let done = updated && passed && slot.is_some();
        if done {
            self.bound.insert(pin, handle);
            let big = surface == SCREEN_01;
            if big || self.movie_pin.is_none() {
                self.movie_pin = Some((pin, big));
            }
        }
        let line = format!(
            "[VYB-SCREEN] pin={pin} guid=0x{guid:08X} child=0x{child:X} child_m64=0x{surface:016X} slot={slot:?} {}",
            if done { "bound" } else { "NOT bound" }
        );
        self.log_once(st, line);
    }

    /// The pin's slot, a new one, or as a last resort one that is shared with another pin.
    fn slot(&mut self, st: &State, pin: i32, entity: u64) -> Option<i32> {
        if let Some(slot) = self.slots.get(&pin) {
            return Some(*slot);
        }
        let new = call(st, NEW_SLOT, &[entity]).map(|s| s as i32).filter(|s| SLOTS.contains(s));
        match new {
            Some(slot) => {
                self.slots.insert(pin, slot);
            }
            None => st.host.log("[VYB-SCREEN] no free slot, sharing one"),
        }
        new.or_else(|| self.slots.values().next().copied())
    }

    /// Every mesh emitter that belongs to `holder`.
    fn emitters(&mut self, st: &State, holder: usize, mode: Mode) {
        let Some(write) = st.write else { return };
        let guid = u32_at(st, holder + 0x9c);
        let lights = if guid == 0 { 0 } else { pointer(st, LIGHTS_DATA, &[guid as u64]) };
        if lights == 0 {
            return;
        }
        let count = u32_at(st, lights + 0x3c).min(64);
        let meshes = st.host.read_u64(lights + 0x40).unwrap_or(0) as usize;
        if meshes == 0 {
            return;
        }
        for mesh in 0..count {
            let child = st.host.read_u64(meshes + mesh as usize * 8).unwrap_or(0) as usize;
            if child == 0 || read_u8(&st.host, child + 0x30) != Some(0x0a) {
                continue;
            }
            let count = u32_at(st, child + 0xf4).min(256);
            let list = st.host.read_u64(child + 0xf8).unwrap_or(0) as usize;
            if count == 0 || list == 0 {
                continue;
            }
            if mode == Mode::Light {
                let child_guid = u32_at(st, child + 0x9c);
                if child_guid != 0 {
                    light_when_drawn(st, child as u64, child_guid);
                    self.attributes(st, child, false);
                }
            } else if mode != Mode::Note {
                DRAWN.iter().filter(|d| d.child.load(Ordering::Relaxed) == child as u64).for_each(|d| {
                    d.seen_ms.store(0, Ordering::Release);
                });
                self.attributes(st, child, true);
            }
            for i in 0..count {
                let at = list + i as usize * EMITTER;
                let (Some(flags), Some(color), Some(intensity)) = (
                    read_u8(&st.host, at + EM_FLAGS),
                    st.host.read_u32(at + EM_COLOR),
                    st.host.read_u32(at + EM_INTENSITY),
                ) else {
                    break;
                };
                let key = (guid, mesh, i);
                let now = (flags, color, intensity);
                if matches!(mode, Mode::Note | Mode::Light) && flags & ENABLED == 0 {
                    self.switched_on.insert(key);
                }
                let want = match mode {
                    Mode::Note => now,
                    Mode::Light => lit(now),
                    Mode::Restore => {
                        let back = self.emitters.remove(&key).map_or(now, |b| b.back(flags));
                        if self.switched_on.remove(&key) { switched_off(back) } else { back }
                    }
                    Mode::HandOver => self.emitters.remove(&key).and_then(|b| b.hand_over(flags, color)).unwrap_or(now),
                };
                if want == now {
                    continue;
                }
                if mode == Mode::Light {
                    let hidden = flags & HIDE_MASK == HIDDEN;
                    let last = (want.0, want.1);
                    self.emitters.entry(key).and_modify(|b| b.last = last).or_insert(Before {
                        hidden,
                        color,
                        intensity,
                        last,
                    });
                }
                // SAFETY: PengVIn's guarded write, to the emitter that was just read.
                unsafe {
                    write(at + EM_COLOR, want.1.to_le_bytes().as_ptr(), 4);
                    write(at + EM_INTENSITY, want.2.to_le_bytes().as_ptr(), 4);
                    write(at + EM_FLAGS, &want.0, 1);
                }
            }
        }
    }

    /// The big screens cast light by their attribute's colour, which is authored black: makes it white, or with
    /// `restore` black again unless the game has put its own colour there.
    fn attributes(&mut self, st: &State, child: usize, restore: bool) {
        let Some(write) = st.write else { return };
        let count = u32_at(st, child + 0xe4).min(256) as usize;
        let list = st.host.read_u64(child + 0xe8).unwrap_or(0) as usize;
        if list == 0 {
            return;
        }
        for i in 0..count {
            let at = st.host.read_u64(list + i * 8).unwrap_or(0) as usize;
            let Some(color) = (at != 0).then(|| st.host.read_u32(at + ATTR_COLOR)).flatten() else { continue };
            let want = if restore {
                self.attributes.remove(&at).filter(|_| color == WHITE).unwrap_or(color)
            } else if color & 0x00ff_ffff == 0 {
                self.attributes.insert(at, color);
                WHITE
            } else {
                color
            };
            if want != color {
                // SAFETY: as above.
                unsafe { write(at + ATTR_COLOR, want.to_le_bytes().as_ptr(), 4) };
            }
        }
    }
}

fn switched_off((flags, color, intensity): (u8, u32, u32)) -> (u8, u32, u32) {
    (flags & !ENABLED, color, intensity)
}

/// Flags, colour and intensity of an emitter that can be seen.
fn lit((flags, color, intensity): (u8, u32, u32)) -> (u8, u32, u32) {
    let shown = if flags & HIDE_MASK == HIDDEN { flags & !HIDDEN } else { flags };
    let bright = f32::from_bits(intensity);
    (
        shown | ENABLED,
        if color & 0x00ff_ffff == 0 { WHITE } else { color },
        if bright.is_finite() && bright > 0.0 { intensity } else { 1.0f32.to_bits() },
    )
}

fn movie_texture(st: &State, handle: i32) -> u64 {
    let mut texture = 0u32;
    if call(st, MOVIE_TEXTURE, &[&raw mut texture as u64, handle as u64]).is_none() {
        return 0;
    }
    // written by the game through the pointer
    u64::from(unsafe { (&raw const texture).read_volatile() })
}

/// The movie stays visible, and starts (again) when it stands still.
fn keep_playing(st: &State, handle: i32) {
    let texture = movie_texture(st, handle);
    let movie = if texture == 0 { 0 } else { pointer(st, FIND_MOVIE, &[texture]) };
    if movie == 0 {
        return;
    }
    let state = u32_at(st, movie + 0x4f8);
    let decoder = st.host.read_u64(movie + 8).unwrap_or(0) as usize;
    let running = if decoder == 0 { 0 } else { read_u8(&st.host, decoder + 0x1c7).unwrap_or(0) };
    call(st, MARK_VISIBLE, &[movie as u64, 1]);
    if state & 2 == 0 || running == 0 {
        call(st, if state & 1 != 0 { UNPAUSE } else { PLAY }, &[texture]);
    }
}

/// Puts `child` into `DRAWN`, or renews it there.
fn light_when_drawn(st: &State, child: u64, guid: u32) {
    let now = now_ms(st);
    let free = |d: &&Drawn| {
        let seen = d.seen_ms.load(Ordering::Relaxed);
        seen == 0 || now.saturating_sub(seen) > DRAWN_MS
    };
    let known = DRAWN.iter().find(|d| d.child.load(Ordering::Relaxed) == child);
    let Some(d) = known.or_else(|| DRAWN.iter().find(free)) else { return };
    if d.child.load(Ordering::Relaxed) != child {
        d.seen_ms.store(0, Ordering::Release);
        d.child.store(child, Ordering::Release);
    }
    d.guid.store(guid as u64, Ordering::Release);
    d.seen_ms.store(now, Ordering::Release);
}

/// A call of the hooked `_UPDATE_BINK_MOVIE_ON_MAP_ENTITY(pin, target, handle)`.
pub fn watch(st: &State, pin: i32, target: u32, handle: i32) {
    if target != TARGET || pin <= 0 || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    struct Free;
    impl Drop for Free {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }
    let _free = Free;
    if let Ok(mut screens) = SCREENS.lock() {
        screens.get_or_insert_default().look(st, pin, handle);
    }
}

/// The whole-staircase mesh for a staircase's VU-meter mesh.
pub fn full_stairs(mesh: u64) -> Option<u64> {
    STAIRS_FULL.iter().find(|(half, _)| *half == mesh).map(|(_, full)| *full)
}

/// Is this mesh light to be lit now? Render jobs ask it for every mesh light.
pub fn to_light(child: u64) -> Option<usize> {
    // the mission's show colours every light itself
    if child == 0 || show::lights_on() {
        return None;
    }
    DRAWN.iter().position(|d| d.child.load(Ordering::Acquire) == child && d.seen_ms.load(Ordering::Acquire) != 0)
}

/// Lights the mesh light at place `i` of `DRAWN`; the game is about to build what it draws from it.
pub fn before_draw(st: &State, child: usize, i: usize) {
    let d = &DRAWN[i];
    if now_ms(st).saturating_sub(d.seen_ms.load(Ordering::Acquire)) > DRAWN_MS
        // the game may have given the memory to another entity
        || read_u8(&st.host, child + 0x30) != Some(0x0a)
        || st.host.read_u32(child + 0x9c).map(u64::from) != Some(d.guid.load(Ordering::Acquire))
    {
        return;
    }
    let count = u32_at(st, child + 0xf4).min(256) as usize;
    let list = st.host.read_u64(child + 0xf8).unwrap_or(0) as usize;
    let attr_count = u32_at(st, child + 0xe4) as usize;
    let attrs = st.host.read_u64(child + 0xe8).unwrap_or(0) as usize;
    if list == 0 || list & 3 != 0 {
        return;
    }
    for i in 0..count {
        let at = list + i * EMITTER;
        let Some(color) = st.host.read_u32(at + EM_COLOR) else { return };
        if color & 0x00ff_ffff == 0 {
            // SAFETY: just read, aligned; the game rewrites this array itself every frame.
            unsafe { ((at + EM_COLOR) as *mut u32).write_volatile(WHITE) };
        }
        let attr = if attrs != 0 && i < attr_count { st.host.read_u64(attrs + i * 8).unwrap_or(0) as usize } else { 0 };
        if attr == 0 {
            continue;
        }
        // stairs need the authored intensity; a big screen's light record already has it, so there it is a factor
        let casts_light = st.host.read_u32(attr + ATTR_FLAGS).is_some_and(|f| f & EMISSIVE_ONLY == 0);
        let authored =
            if casts_light { Some(1.0) } else { st.host.read_u32(attr + ATTR_INTENSITY).map(f32::from_bits) };
        if let Some(i) = authored.filter(|i| i.is_finite() && *i > 0.0 && *i <= 100_000.0) {
            // SAFETY: as above.
            unsafe { ((at + EM_INTENSITY) as *mut u32).write_volatile(i.to_bits()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_back_only_what_is_still_ours() {
        let b = Before { hidden: true, color: 0xff00_0000, intensity: 7, last: (0xc2, WHITE) };
        assert_eq!(b.hand_over(0xc2, WHITE), Some((0xca, 0xff00_0000, 7)));
        assert_eq!(b.hand_over(0xc2, 0xff07_38ff), None); // coloured by the show
        assert_eq!(b.hand_over(0xca, WHITE), None); // hidden again by the game
    }

    #[test]
    fn a_dark_surface_is_lit_and_a_lit_one_stays() {
        let bright = 2000f32.to_bits();
        assert_eq!(lit((0xc8, 0xff00_0000, 0)), (0xc2, WHITE, 1f32.to_bits()));
        assert_eq!(lit((0xc2, 0xff07_38ff, bright)), (0xc2, 0xff07_38ff, bright));
    }

    #[test]
    fn an_emitter_that_was_off_is_off_again() {
        let was = (0xc8, 0xff00_0000, 7);
        let on = lit(was);
        let b = Before { hidden: true, color: was.1, intensity: was.2, last: (on.0, on.1) };
        assert_eq!(switched_off(b.back(on.0)), was);
        // the show gets it switched on
        assert_eq!(b.hand_over(on.0, on.1).map(|v| v.0 & ENABLED), Some(ENABLED));
    }

    #[test]
    fn only_half_stairs_are_replaced() {
        assert_eq!(full_stairs(0xD87B_1FF3_CE31_AB8B), Some(0xFCDB_640C_ED44_6B73));
        assert_eq!(full_stairs(SCREEN_01), None);
    }
}
