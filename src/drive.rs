//! What the plugin does by itself from PengVIn's tick (the script thread): it watches where the player is, starts
//! and ends the show, and keeps the room, the guests, the rules, the map icon and the doors, as the menu wants them.
//!
//! The show is reached through the game's own native (`SHOW_CMD`), not directly: inside a native the game holds
//! its script lock, which a tick does not.
use super::{
    MAP_PIN, SHOW_CMD, STATE, State,
    crowd::{Around, Crowd},
    dj::Dj,
    doors::Doors,
    menu::{self, Switch, Trip},
    now_ms,
    room::{Room, Wish},
    rules::{Icon, Rules},
    show::{self, Reply},
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

type Limits = [[f32; 2]; 3];
/// x, y, z limits. The show loads near the building, starts inside it and ends a few steps outside, so that
/// someone in the doorway does not switch it on and off.
const NEAR: Limits = [[1890.0, 2090.0], [1072.0, 1252.0], [-10.0, 30.0]];
const FAR: Limits = [[1880.0, 2100.0], [1062.0, 1262.0], [-15.0, 35.0]];
const AROUND: Limits = [[1934.0, 2046.0], [1116.0, 1208.0], [-2.0, 15.0]];
const CLUB: Limits = [[1940.0, 2040.0], [1122.0, 1202.0], [0.0, 13.0]];
/// The building with its doorstep.
const BUILDING: Limits = [[1938.0, 2040.0], [1122.0, 1202.0], [-1.0, 18.0]];
const MISSION: u32 = joaat("clublaunchparty");
/// Doors are looked after within this range of the middle of the club.
const CENTRE: [f32; 3] = [1985.0, 1164.0, 4.5];
const DOORS_RANGE: f32 = 95.0;
const DOORS_MS: u64 = 750;
const ICON_MS: u64 = 3_000;
const POLL_MS: u64 = 250;
/// Polls in a row that the player has to be in, or away.
const POLLS_IN: u32 = 4;
const POLLS_OUT: u32 = 4;

pub const fn joaat(s: &str) -> u32 {
    let (b, mut h, mut i) = (s.as_bytes(), 0u32, 0);
    while i < b.len() {
        h = h.wrapping_add(b[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

macro_rules! natives {
    ($table:ident, $($field:ident: $name:literal,)*) => {
        /// Functions of the game, by their numbers.
        #[derive(Clone, Copy)]
        pub struct $table {
            $(pub $field: u64,)*
        }

        impl $table {
            /// The name of the first one that the game lacks, if any.
            pub fn find(natives: pengvin_mod::hooks::Natives) -> Result<Self, &'static str> {
                let find = |name: &'static str| natives.resolve(name).ok_or(name);
                Ok(Self { $($field: find($name)?,)* })
            }

            /// The game has all of them. Only sure once the game runs, not while the plugin loads.
            #[allow(dead_code)]
            pub fn there(&self, natives: pengvin_mod::hooks::Natives) -> bool {
                [$(self.$field,)*].iter().all(|h| natives.exists(*h))
            }
        }
    };
}
pub(super) use natives;

natives! {
    Table,
    player: "PLAYER::PLAYER_PED_ID",
    coords: "ENTITY::GET_ENTITY_COORDS",
    script_loaded: "SCRIPT::HAS_SCRIPT_WITH_NAME_HASH_LOADED",
    show: "GRAPHICS::_UPDATE_BINK_MOVIE_ON_MAP_ENTITY",
    block_button: "PAD::DISABLE_CONTROL_ACTION",
    limit_speed: "PED::SET_PED_MAX_MOVE_BLEND_RATIO",
    free_speed: "PED::_CLEAR_PED_MAX_MOVE_BLEND_RATIO",
    armed: "WEAPON::IS_PED_ARMED",
    hold_weapon: "WEAPON::SET_CURRENT_PED_WEAPON",
    icon_add: "MAP::BLIP_ADD_FOR_COORDS",
    icon_logo: "MAP::SET_BLIP_SPRITE",
    icon_name: "MAP::_BLIP_SET_TEXT_BY_HASH",
    icon_at: "MAP::GET_BLIP_COORDS",
    door_loaded: "OBJECT::DOOR_SYSTEM_GET_IS_PHYSICS_LOADED",
    door_flags: "OBJECT::_REQUEST_SET_DOOR_FLAGS",
    door_access: "OBJECT::_SET_DOOR_ACCESS_TYPE",
    door_group: "OBJECT::_SET_DOOR_ACCESS_GROUP",
    door_lock_state: "OBJECT::_SET_DOOR_LOCK_STATE",
    door_distance: "OBJECT::_SET_DOOR_AUTOMATIC_DISTANCE",
    door_ratio: "OBJECT::_SET_DOOR_OPEN_RATIO",
    interior_at: "INTERIOR::GET_INTERIOR_AT_COORDS",
    interior_valid: "INTERIOR::IS_VALID_INTERIOR",
    interior_ready: "INTERIOR::IS_INTERIOR_READY",
    interior_pin: "INTERIOR::PIN_INTERIOR_IN_MEMORY",
    interior_active: "INTERIOR::SET_INTERIOR_ACTIVE",
    interior_disable: "INTERIOR::DISABLE_INTERIOR",
    set_valid: "INTERIOR::_IS_INTERIOR_ENTITY_SET_VALID",
    set_on: "INTERIOR::ACTIVATE_INTERIOR_ENTITY_SET",
    set_off: "INTERIOR::DEACTIVATE_INTERIOR_ENTITY_SET",
    pin_closest: "ENTITY::PIN_CLOSEST_MAP_ENTITY",
    pinned: "ENTITY::IS_MAP_ENTITY_PINNED",
    unpin: "ENTITY::_UNPIN_MAP_ENTITY",
    movie_open: "GRAPHICS::_SET_BINK_MOVIE_FROM_HASH",
    movie_volume: "GRAPHICS::SET_BINK_MOVIE_VOLUME",
    movie_play: "GRAPHICS::PLAY_BINK_MOVIE",
    movie_seek: "GRAPHICS::SET_BINK_MOVIE_TIME",
    movie_stop: "GRAPHICS::STOP_BINK_MOVIE",
    movie_release: "GRAPHICS::RELEASE_BINK_MOVIE",
    light_group: "GRAPHICS::_SET_LIGHTS_GROUP_STATE",
    fog_ask: "STREAMING::REQUEST_NAMED_PTFX_ASSET",
    fog_loaded: "STREAMING::HAS_NAMED_PTFX_ASSET_LOADED",
    fog_drop: "STREAMING::REMOVE_NAMED_PTFX_ASSET",
    fog_use: "GRAPHICS::USE_PARTICLE_FX_ASSET",
    fog_start: "GRAPHICS::_START_PTFX_LOOPED_AT_COORD",
    fog_stop: "GRAPHICS::STOP_PARTICLE_FX_LOOPED",
    fog_there: "GRAPHICS::DOES_PARTICLE_FX_LOOPED_EXIST",
    fog_alpha: "GRAPHICS::SET_PARTICLE_FX_LOOPED_ALPHA",
    fog_colour: "GRAPHICS::SET_PARTICLE_FX_LOOPED_COLOUR",
    group_there: "TASK::_DOES_SCENARIO_GROUP_EXIST_HASH",
    group_on: "TASK::_SET_SCENARIO_GROUP_ENABLED_HASH",
    point_find: "TASK::FIND_SCENARIO_OF_TYPE_HASH",
    point_make: "TASK::CREATE_SCENARIO_POINT_HASH",
    point_there: "TASK::DOES_SCENARIO_POINT_EXIST",
    point_delete: "TASK::_DELETE_SCENARIO_POINT",
    point_active: "TASK::_SET_SCENARIO_POINT_ACTIVE",
    point_spawns: "TASK::_SET_SCENARIO_POINT_PED_SPAWNING",
    point_guest: "TASK::_GET_PED_USING_SCENARIO_POINT",
    people_refresh: "POPULATION::_FORCE_POPULATION_REFRESH_AT_COORDS",
    people_fill: "PED::INSTANTLY_FILL_PED_POPULATION",
    state_ask: "MISC::_ADD_MAP_STATE_REQUEST",
    state_drop: "MISC::_REMOVE_MAP_STATE_REQUEST",
    state_now: "MISC::_FORCE_MAP_STATE_CHANGES_THIS_FRAME",
    load_ground: "STREAMING::REQUEST_COLLISION_AT_COORD",
    move_to: "ENTITY::SET_ENTITY_COORDS_NO_OFFSET",
    turn_to: "ENTITY::SET_ENTITY_HEADING",
}

/// The game functions in use, and how to call them.
pub struct Natives {
    natives: pengvin_mod::hooks::Natives,
    table: Table,
}

impl std::ops::Deref for Natives {
    type Target = Table;
    fn deref(&self) -> &Table {
        &self.table
    }
}

/// For the scripts of the game, outside the tick.
pub fn natives_in_use() -> Option<&'static Natives> {
    NATIVES.get()
}

impl Natives {
    /// To look up another table of functions, one that the plugin can do without.
    pub fn api(&self) -> pengvin_mod::hooks::Natives {
        self.natives
    }

    /// On the script thread only.
    pub fn call(&self, native: u64, args: &[u64]) -> Option<[u64; 4]> {
        unsafe { self.natives.call(native, args) }
    }

    /// The answer's first 32 bits, 0 when the call failed.
    pub fn int(&self, native: u64, args: &[u64]) -> u32 {
        self.call(native, args).map_or(0, |r| r[0] as u32)
    }

    pub fn yes(&self, native: u64, args: &[u64]) -> bool {
        self.call(native, args).is_some_and(|r| r[0] & 0xff != 0)
    }
}

static NATIVES: OnceLock<Natives> = OnceLock::new();
/// The show's last `Reply`.
static REPLY: AtomicU32 = AtomicU32::new(Reply::Off as u32);

/// Finds the game's functions; without all of them nothing here runs.
pub fn init(st: &State, natives: pengvin_mod::hooks::Natives) -> bool {
    match Table::find(natives) {
        Ok(table) => NATIVES.set(Natives { natives, table }).is_ok(),
        Err(name) => {
            st.host.log(&format!("[VYB-DRIVE] the game lacks {name}: the plugin does nothing"));
            false
        }
    }
}

/// Whether the show is to run, from one look at the player after another.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Watch {
    on: bool,
    steady: u32,
}

impl Watch {
    /// `at`: the player, None when the show may not run (switched off, no player, in the mission).
    fn look(self, at: Option<[f32; 3]>, inner: Limits, outer: Limits) -> Self {
        let place = if self.on { outer } else { inner };
        let here = at.is_some_and(|p| within(p, place));
        let steady = if here == self.on { 0 } else { self.steady + 1 };
        if steady >= if self.on { POLLS_OUT } else { POLLS_IN } {
            return Self { on: here, steady: 0 };
        }
        Self { on: self.on, steady }
    }
}

/// Everything that is kept from frame to frame.
struct Club {
    near_by: Watch,
    watch: Watch,
    rules: Rules,
    icon: Icon,
    doors: Doors,
    room: Room,
    crowd: Crowd,
    dj: Dj,
    trip: Trip,
    force: bool,
    near: bool,
    show_at: u64,
    doors_at: u64,
    icon_at: u64,
}

static CLUB_STATE: Mutex<Club> = Mutex::new(Club {
    near_by: Watch { on: false, steady: 0 },
    watch: Watch { on: false, steady: 0 },
    rules: Rules::new(),
    icon: Icon::new(),
    doors: Doors::new(),
    room: Room::new(),
    crowd: Crowd::new(),
    dj: Dj::new(),
    trip: Trip::new(),
    force: false,
    near: false,
    show_at: 0,
    doors_at: 0,
    icon_at: 0,
});

fn within(p: [f32; 3], limits: Limits) -> bool {
    p.iter().zip(limits).all(|(v, [lo, hi])| *v > lo && *v < hi)
}

fn from_centre(p: [f32; 3]) -> f32 {
    p.iter().zip(CENTRE).map(|(a, b)| (a - b) * (a - b)).sum::<f32>().sqrt()
}

/// True once every `every` ms.
pub fn due(now: u64, last: &mut u64, every: u64) -> bool {
    let due = now.saturating_sub(*last) >= every;
    if due {
        *last = now;
    }
    due
}

fn frame(st: &State, n: &Natives, has_player: bool) {
    let Ok(mut guard) = CLUB_STATE.lock() else { return };
    let club = &mut *guard;
    let now = now_ms(st);
    let ped = if has_player { n.call(n.player, &[]) } else { None };
    let ped = ped.map(|r| [r[0], r[1]]).filter(|p| *p != [0, 0]);
    let at = ped
        .and_then(|p| n.call(n.coords, &[p[0], p[1], 1]))
        .map(|r| [r[0], r[0] >> 32, r[1]].map(|v| f32::from_bits(v as u32)));
    let mission = n.yes(n.script_loaded, &[MISSION as u64]);
    let free = at.filter(|_| !mission);

    if let Some(ped) = ped {
        club.rules.keep(st, n, ped, free.is_some_and(|p| within(p, CLUB)));
        if due(now, &mut club.icon_at, ICON_MS) {
            club.icon.look(st, n);
        }
    }

    if let (Some(ped), Some(at)) = (ped, at)
        && club.trip.look(st, n, now, ped, at, CENTRE)
    {
        club.force = true;
        club.room.redress();
    }

    // without a player (loading) the room stays as it is
    if at.is_some() {
        let wish =
            Wish { props: menu::on(Switch::Props), screens: menu::on(Switch::Screens), smoke: menu::on(Switch::Smoke) };
        let inside = free.is_some_and(|p| within(p, BUILDING));
        club.room.keep(st, n, now, free.map(from_centre), inside, wish);
    }
    let ready = club.room.ready();
    let guests = menu::on(Switch::Crowd);
    if let Some(at) = at {
        club.dj.keep(st, n, now, guests && !mission, from_centre(at), ready);
    }
    if let Some(at) = at {
        let around = Around {
            at,
            dist: from_centre(at),
            inside: within(at, BUILDING),
            room_ready: ready,
            dj_done: club.dj.here() || club.dj.gave_up(),
            wanted: guests && !mission,
            mission: menu::on(Switch::MissionGuests),
        };
        club.crowd.keep(st, n, now, around);
    }

    if due(now, &mut club.doors_at, DOORS_MS) {
        let near = free.is_some_and(|p| from_centre(p) <= DOORS_RANGE);
        if near != club.near {
            club.near = near;
            club.doors.forget();
        }
        let force = std::mem::take(&mut club.force);
        if !force && !menu::on(Switch::Doors) {
            club.doors.forget(); // switched off: start anew when it is on again
        } else if near {
            club.doors.unlock(st, n, force);
        }
    }
    if due(now, &mut club.show_at, POLL_MS) {
        // the scenes look for the screens, so these come first
        let at = free.filter(|_| ready && menu::on(Switch::Show));
        club.near_by = club.near_by.look(at, NEAR, FAR);
        let was = club.watch.on;
        club.watch = club.watch.look(at, CLUB, AROUND);
        if club.watch.on != was {
            st.host.log(&format!("[VYB-DRIVE] show {}", if club.watch.on { "on" } else { "off" }));
        }
        show(
            st,
            n,
            match (club.watch.on, club.near_by.on) {
                (true, _) => show::PLAY_NOW,
                (_, true) => show::PREPARE,
                _ => show::OFF,
            },
        );
    }
}

fn show(st: &State, n: &Natives, want: u32) {
    if want != show::OFF || REPLY.load(Ordering::Relaxed) != Reply::Off as u32 {
        let cmd = SHOW_CMD << 24 | want;
        let args = [MAP_PIN as u32 as u64, cmd as u64, u32::MAX as u64];
        let reply = n.call(n.show, &args).map_or(0, |r| r[0] as u32 & 0xff);
        let old = REPLY.swap(if reply == 0 { Reply::Failed as u32 } else { reply }, Ordering::Relaxed);
        if reply == 0 && old != Reply::Failed as u32 {
            st.host.log("[VYB-DRIVE] the game did not take the show command");
        }
    }
}

pub fn tick(has_player: bool) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let (Some(st), Some(n)) = (STATE.get(), NATIVES.get()) {
            frame(st, n, has_player);
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    const BALCONY: Option<[f32; 3]> = Some([1999.0, 1170.0, 5.7]);
    const LOBBY: Option<[f32; 3]> = Some([1961.0, 1142.0, 4.7]);
    const DOORSTEP: Option<[f32; 3]> = Some([1938.0, 1155.0, 4.2]);
    const STREET: Option<[f32; 3]> = Some([1900.0, 1100.0, 4.0]);

    fn after(mut w: Watch, at: Option<[f32; 3]>, polls: u32) -> Watch {
        for _ in 0..polls {
            w = w.look(at, CLUB, AROUND);
        }
        w
    }

    const OFF: Watch = Watch { on: false, steady: 0 };
    const ON: Watch = Watch { on: true, steady: 0 };

    #[test]
    fn joaat_matches_the_game() {
        assert_eq!(joaat("adder"), 0xB779_A091);
    }

    #[test]
    fn starts_in_the_building_after_a_second() {
        assert!(!after(OFF, BALCONY, POLLS_IN - 1).on);
        assert!(after(OFF, BALCONY, POLLS_IN).on);
        assert!(after(OFF, LOBBY, POLLS_IN).on);
        assert!(!after(OFF, DOORSTEP, 100).on);
    }

    #[test]
    fn lasts_in_the_lobby_and_ends_outside() {
        assert!(after(ON, LOBBY, 100).on);
        assert!(after(ON, DOORSTEP, 100).on);
        assert!(after(ON, STREET, POLLS_OUT - 1).on);
        assert!(!after(ON, STREET, POLLS_OUT).on);
    }

    #[test]
    fn every_zone_lies_in_the_next() {
        for (small, big) in [(CLUB, AROUND), (AROUND, NEAR), (NEAR, FAR)] {
            assert!(small.iter().zip(big).all(|(s, b)| s[0] > b[0] && s[1] < b[1]));
        }
    }

    #[test]
    fn ends_when_switched_off_or_in_the_mission() {
        assert!(!after(ON, None, POLLS_OUT).on);
        assert!(!after(OFF, None, 100).on);
    }

    #[test]
    fn a_moment_away_does_not_end_it() {
        let w = after(after(ON, STREET, POLLS_OUT - 1), BALCONY, 1);
        assert_eq!(w, ON);
    }
}
