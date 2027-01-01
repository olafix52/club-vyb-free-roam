//! The room itself: the party props of both interiors, the video on the screens and stairs, the light groups as the
//! mission's show expects them, and the two smoke machines.
use super::State;
use super::drive::{Natives, due, joaat};

/// Distances from the middle of the club, m.
const PROPS: f32 = 95.0;
/// The screens are pinned from here, so that the show is loaded in time.
const ROOM: f32 = 92.0;
const ROOM_END: f32 = 100.0;
const VIDEO: f32 = 75.0;
const VIDEO_END: f32 = 90.0;
const SMOKE: f32 = 65.0;
const SMOKE_END: f32 = 75.0;

const LOOK_MS: u64 = 250;
const BIND_MS: u64 = 500;
const PROPS_MS: u64 = 750;

struct Interior {
    name: &'static str,
    at: [f32; 3],
    /// Entity sets of the party: bar props, DJ booth, champagne table, bottle service, lounge, stanchions; for the
    /// foyer its lounge and the easel.
    party: &'static [u32],
    /// Sets that are in the way: wet floor sign, stepladder, rope.
    off: &'static [u32],
}

const INTERIORS: [Interior; 2] = [
    Interior {
        name: "hall",
        at: [2009.82, 1167.94, 2.5],
        party: &[0x967F_DDAB, 0xF203_D909, 0x75B5_2FBC, 0x6835_02BD, 0xECE2_D21A, 0x3390_B5CE],
        off: &[0x2FAC_059E, 0x4A84_55CF, 0xD944_6287],
    },
    Interior { name: "foyer", at: [1956.73, 1152.35, 5.0], party: &[0xB3FE_A5D2, 0xA458_ACFB], off: &[] },
];

/// `light_spo`, the holders of the video: 3 giant screens, then the 11 stairs.
const SCREEN_MODEL: u64 = 0xFE29_8E86_D514_74D6;
const SCREEN_TARGET: u32 = 0x0C98_E4B0;
const SCREENS: [[f32; 3]; 14] = [
    [2032.161, 1169.615, 8.547],
    [2024.000, 1169.605, 4.779],
    [1999.055, 1169.615, 3.163],
    [2003.726, 1160.303, 1.111],
    [2003.718, 1178.939, 1.111],
    [2023.828, 1174.337, 1.111],
    [2023.836, 1164.873, 1.111],
    [1998.424, 1175.738, 1.111],
    [1998.425, 1164.118, 1.111],
    [2003.261, 1165.608, 1.111],
    [2003.254, 1173.635, 1.111],
    [2013.944, 1180.951, 4.176],
    [2013.919, 1158.283, 4.176],
    [2025.656, 1169.667, 1.108],
];
const PIN_TRIES: u32 = 4;
const PIN_WAIT_MS: u64 = 2_500;
/// Inside for this long with screens still missing, the show starts without them.
const PATIENCE_MS: u64 = 20_000;

/// The club's own video: full and bare name, and its length (300 frames at 30 a second).
const MOVIES: [u32; 2] = [joaat("design_content_exclusive/SB01_CLB_1_GEN_MAIN_BW"), joaat("sb01_clb_1_gen_main_bw")];
const MOVIE_MS: u64 = 10_000;
const MOVIE_TRIES: u32 = 2;
const MOVIE_WAIT_MS: u64 = 5_000;

/// Light groups: controller and state, both by their ids. Main room default, light show off, general day.
const LIGHT_GROUPS: [[u32; 2]; 3] =
    [[0x08CF_3FCC, 0x8992_4217], [0x30E7_5084, 0xA1C6_26F2], [0xA307_18DD, 0x82CC_2B78]];

const FOG_ASSET: u32 = joaat("scr_story0_club_lp");
const FOG: u32 = joaat("scr_fog_machine_dir");
/// The mouth of the black barrel of each machine, and its turn. The effect blows along its own z axis and takes
/// radians; the tilt is that of the barrel, 43 degrees from upright towards the dance floor.
const MACHINES: [([f32; 3], f32); 2] =
    [([2020.62, 1166.26, 3.67], -0.261_799_4), ([2020.62, 1172.96, 3.67], 0.261_799_4)];
const TILT: f32 = -0.75;
const FOG_SIZE: f32 = 1.1;
const FOG_COLOUR: [f32; 3] = [1.0, 0.05, 0.5];

fn bits(v: f32) -> u64 {
    v.to_bits() as u64
}

/// A place or a turn as the game takes it: two words.
pub fn xyz([x, y, z]: [f32; 3]) -> [u64; 2] {
    [bits(x) | bits(y) << 32, bits(z)]
}

#[derive(Clone, Copy)]
struct Screen {
    pin: u32,
    ready: bool,
}

/// What the menu wants.
#[derive(Clone, Copy)]
pub struct Wish {
    pub props: bool,
    pub screens: bool,
    pub smoke: bool,
}

pub struct Room {
    interiors: [u32; 2],
    dressed: [Option<bool>; 2],
    screens: [Option<Screen>; SCREENS.len()],
    pin_tries: u32,
    pin_at: u64,
    pinned: bool,
    inside_since: Option<u64>,
    ready: bool,
    movie: Option<u32>,
    movie_start: u64,
    movie_fails: u32,
    movie_at: u64,
    bind_at: u64,
    fog_asked: bool,
    fog: [u32; 2],
    fog_at: u64,
    look_at: u64,
    props_at: u64,
}

/// The effect is wanted from `near` on and ends beyond `far`.
fn in_range(dist: Option<f32>, on: bool, near: f32, far: f32) -> bool {
    dist.is_some_and(|d| d <= if on { far } else { near })
}

impl Room {
    pub const fn new() -> Self {
        Self {
            interiors: [0; 2],
            dressed: [None; 2],
            screens: [None; SCREENS.len()],
            pin_tries: 0,
            pin_at: 0,
            pinned: false,
            inside_since: None,
            ready: false,
            movie: None,
            movie_start: 0,
            movie_fails: 0,
            movie_at: 0,
            bind_at: 0,
            fog_asked: false,
            fog: [0; 2],
            fog_at: 0,
            look_at: 0,
            props_at: 0,
        }
    }

    /// The screens are pinned and the light groups at rest: the show may start, and the guests may come. The
    /// party's map states go on with the guests, and after that a fixture can no longer be pinned.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Dress the interiors again, whatever they have.
    pub fn redress(&mut self) {
        self.dressed = [None; 2];
    }

    /// Every frame. `dist` is None while the room is the mission's.
    pub fn keep(&mut self, st: &State, n: &Natives, now: u64, dist: Option<f32>, inside: bool, wish: Wish) {
        self.repeat_movie(n, now);
        if due(now, &mut self.props_at, PROPS_MS) && dist.is_some_and(|d| d <= PROPS) {
            self.dress(st, n, wish.props);
        }
        if !due(now, &mut self.look_at, LOOK_MS) {
            return;
        }
        self.smoke(st, n, now, wish.smoke && in_range(dist, self.fog_asked, SMOKE, SMOKE_END));
        self.video(st, n, now, wish.screens && in_range(dist, self.movie.is_some(), VIDEO, VIDEO_END));
        if dist.is_none_or(|d| d > ROOM_END) {
            self.leave(st, n);
        } else if dist.is_some_and(|d| d <= ROOM) {
            self.prepare(st, n, now, inside);
        }
    }

    fn dress(&mut self, st: &State, n: &Natives, party: bool) {
        for (k, def) in INTERIORS.iter().enumerate() {
            let [xy, z] = xyz(def.at);
            let id = n.int(n.interior_at, &[xy, z]);
            if (id as i32) <= 0 || !n.yes(n.interior_valid, &[id as u64]) {
                continue;
            }
            let id64 = id as u64;
            if self.interiors[k] != id {
                n.call(n.interior_pin, &[id64]);
                n.call(n.interior_active, &[id64, 1]);
                n.call(n.interior_disable, &[id64, 0]);
                self.interiors[k] = id;
                self.dressed[k] = None;
            }
            if self.dressed[k] == Some(party) || !n.yes(n.interior_ready, &[id64]) {
                continue;
            }
            for set in def.party {
                if n.yes(n.set_valid, &[id64, *set as u64]) {
                    if party {
                        n.call(n.set_on, &[id64, *set as u64, 0, 1]);
                    } else {
                        n.call(n.set_off, &[id64, *set as u64, 0]);
                    }
                }
            }
            for set in def.off.iter().filter(|_| party) {
                if n.yes(n.set_valid, &[id64, *set as u64]) {
                    n.call(n.set_off, &[id64, *set as u64, 0]);
                }
            }
            self.dressed[k] = Some(party);
            st.host.log(&format!("[VYB-ROOM] {} ({id}): party props {}", def.name, if party { "on" } else { "off" }));
        }
    }

    fn prepare(&mut self, st: &State, n: &Natives, now: u64, inside: bool) {
        if !self.pinned && now >= self.pin_at {
            self.pin(st, n, now);
        }
        for s in self.screens.iter_mut().flatten() {
            s.ready |= n.yes(n.pinned, &[s.pin as u64]);
        }
        if let Some(movie) = self.movie.filter(|_| due(now, &mut self.bind_at, BIND_MS)) {
            // the plugin's own hook on this function puts the video on the screen, and keeps it there
            for s in self.screens.iter().flatten().filter(|s| s.ready) {
                n.call(n.show, &[s.pin as u64, SCREEN_TARGET as u64, movie as u64]);
            }
        }
        if self.ready {
            return;
        }
        self.inside_since = if inside { self.inside_since.or(Some(now)) } else { None };
        if !self.pinned && self.inside_since.is_none_or(|t| now - t < PATIENCE_MS) {
            return;
        }
        for [controller, state] in LIGHT_GROUPS {
            n.call(n.light_group, &[controller as u64, state as u64]);
        }
        self.ready = true;
        st.host.log("[VYB-ROOM] ready for the show");
    }

    fn pin(&mut self, st: &State, n: &Natives, now: u64) {
        if self.interiors[0] == 0 || !n.yes(n.interior_ready, &[self.interiors[0] as u64]) {
            return;
        }
        for (slot, at) in self.screens.iter_mut().zip(SCREENS).filter(|(slot, _)| slot.is_none()) {
            let [xy, z] = xyz(at);
            let pin = [0xF, 0xB]
                .iter()
                .map(|flags| n.int(n.pin_closest, &[SCREEN_MODEL, xy, z, *flags]))
                .find(|pin| *pin as i32 > 0);
            *slot = pin.map(|pin| Screen { pin, ready: false });
        }
        self.pin_tries += 1;
        let count = self.screens.iter().flatten().count();
        st.host.log(&format!("[VYB-ROOM] screens pinned {count}/{} (try {})", SCREENS.len(), self.pin_tries));
        self.pinned = count == SCREENS.len() || self.pin_tries >= PIN_TRIES;
        self.pin_at = now + PIN_WAIT_MS;
    }

    fn leave(&mut self, st: &State, n: &Natives) {
        let count = self.screens.iter().flatten().count();
        for s in self.screens.iter().flatten() {
            n.call(n.unpin, &[s.pin as u64]);
        }
        if count != 0 {
            st.host.log(&format!("[VYB-ROOM] {count} screens let go"));
        }
        self.screens = [None; SCREENS.len()];
        self.pinned = false;
        self.pin_tries = 0;
        self.pin_at = 0;
        self.inside_since = None;
        self.ready = false;
    }

    /// The game does not repeat this video by itself.
    fn repeat_movie(&mut self, n: &Natives, now: u64) {
        if let Some(movie) = self.movie.filter(|_| now - self.movie_start >= MOVIE_MS) {
            self.movie_start = now;
            n.call(n.movie_seek, &[movie as u64, bits(0.0)]);
            n.call(n.movie_play, &[movie as u64]);
        }
    }

    fn video(&mut self, st: &State, n: &Natives, now: u64, on: bool) {
        if !on {
            self.movie_fails = 0;
            let Some(movie) = self.movie.take() else { return };
            for s in self.screens.iter().flatten() {
                n.call(n.show, &[s.pin as u64, SCREEN_TARGET as u64, u32::MAX as u64]);
            }
            n.call(n.movie_stop, &[movie as u64]);
            n.call(n.movie_release, &[movie as u64]);
            st.host.log("[VYB-ROOM] screen video off");
            return;
        }
        if self.movie.is_some() || self.movie_fails >= MOVIE_TRIES || now < self.movie_at {
            return;
        }
        // video slots are 0 to 7, -1 means none
        self.movie = MOVIES
            .iter()
            .filter_map(|m| n.call(n.movie_open, &[*m as u64, 0, 0, 0, 0, bits(0.0)]))
            .map(|r| r[0] as u32)
            .find(|slot| *slot < 8);
        match self.movie {
            Some(movie) => {
                n.call(n.movie_volume, &[movie as u64, bits(0.0)]);
                n.call(n.movie_play, &[movie as u64]);
                self.movie_start = now;
                st.host.log(&format!("[VYB-ROOM] screen video on (slot {movie})"));
            }
            None => {
                self.movie_fails += 1;
                self.movie_at = now + MOVIE_WAIT_MS;
                st.host.log(&format!("[VYB-ROOM] the screen video did not load ({}/{MOVIE_TRIES})", self.movie_fails));
            }
        }
    }

    fn smoke(&mut self, st: &State, n: &Natives, now: u64, on: bool) {
        let asset = FOG_ASSET as u64;
        if !on {
            if !self.fog_asked {
                return;
            }
            for fog in self.fog.iter().filter(|f| **f != 0) {
                if n.yes(n.fog_there, &[*fog as u64]) {
                    n.call(n.fog_stop, &[*fog as u64]);
                }
            }
            n.call(n.fog_drop, &[asset]);
            self.fog = [0; 2];
            self.fog_asked = false;
            self.fog_at = 0;
            st.host.log("[VYB-ROOM] smoke off");
            return;
        }
        if now < self.fog_at {
            return;
        }
        if self.fog != [0; 2] {
            self.fog_at = now + 1_000;
            if !self.fog.iter().any(|f| *f != 0 && n.yes(n.fog_there, &[*f as u64])) {
                self.fog = [0; 2]; // the game dropped both: start again
                self.fog_at = now + 2_000;
            }
            return;
        }
        if !self.fog_asked {
            n.call(n.fog_ask, &[asset]);
            self.fog_asked = true;
        }
        if !n.yes(n.fog_loaded, &[asset]) {
            return;
        }
        for (slot, (at, turn)) in self.fog.iter_mut().zip(MACHINES) {
            n.call(n.fog_use, &[asset]);
            let ([xy, z], [rxy, rz]) = (xyz(at), xyz([0.0, TILT, turn]));
            let id = n.int(n.fog_start, &[FOG as u64, xy, z, rxy, rz, bits(FOG_SIZE), 0, 0, 0, 0, 0]);
            if id as i32 > 0 {
                *slot = id;
                n.call(n.fog_alpha, &[id as u64, bits(1.0)]);
                let [r, g, b] = FOG_COLOUR.map(bits);
                n.call(n.fog_colour, &[id as u64, r, g, b]);
            }
        }
        let count = self.fog.iter().filter(|f| **f != 0).count();
        self.fog_at = now + if count == 0 { 5_000 } else { 1_000 };
        st.host.log(&format!("[VYB-ROOM] smoke machines on: {count}/2"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_game() {
        assert_eq!(MOVIES, [0x253F_3A34, 0x1617_665A]);
    }

    #[test]
    fn a_place_is_two_words() {
        assert_eq!(xyz([1.0, 2.0, 3.0]), [0x4000_0000_3F80_0000, 0x4040_0000]);
    }

    #[test]
    fn a_range_ends_later_than_it_starts() {
        assert!(!in_range(Some(70.0), false, SMOKE, SMOKE_END));
        assert!(in_range(Some(70.0), true, SMOKE, SMOKE_END));
        assert!(!in_range(Some(80.0), true, SMOKE, SMOKE_END));
        assert!(!in_range(None, true, SMOKE, SMOKE_END));
    }
}
