//! The guests: scenario points at the places of the Headliners party, which the game itself fills with people, and
//! the map states that bring the mission's own guests.
//!
//! Guests are never deleted here: deleting one stops the game with an engine assert. The points only stop making new
//! guests; the game removes the present ones once the player cannot see the room, and the points go after them.
//! `crowd_places` knows which points are the mod's own.
use super::State;
use super::crowd_places::{Game, Handle, Places};
use super::crowd_points::{KEPT_EMPTY, PARTY_STATES, POINTS};
use super::drive::{Natives, due, joaat};
use super::room::xyz;

#[derive(Clone, Copy)]
pub struct Spot {
    pub kind: u32,
    pub at: [f32; 3],
}

#[derive(Clone, Copy)]
pub struct Point {
    pub kind: u32,
    pub at: [f32; 3],
    pub turn: f32,
    pub near: bool,
}

/// Distances from the middle of the club, m.
const COME: f32 = 60.0;
const GO: f32 = 95.0;
/// The hall lies beyond this x, the foyer before it.
const HALL_X: f32 = 1988.0;
const MIDDLE: [f32; 3] = [2012.0, 1168.0, 2.1];

const LOOK_MS: u64 = 750;
/// The room goes first, as its screens cannot be pinned once the party states are on; but not for ever.
const ROOM_MS: u64 = 25_000;
/// Then the DJ, as the guests fill nearly all places for people that the game has.
const DJ_MS: u64 = 10_000;
const POINTS_A_FRAME: usize = 15;
const FILL_MS: u64 = 5_000;
const LIVE_MS: u64 = 10_000;
const FILLS: u32 = 4;
const EMPTY_MS: u64 = 2_000;
const BOOTH_MS: u64 = 500;

/// Who asks for the map states. The mission has a name of its own (`clublaunchparty`), so its requests stay when
/// these are taken back.
const ASKER: u32 = 1_532_948_478;
const GROUPS: [u32; 5] = [
    joaat("sb_01_nightclub_base"),
    joaat("sb_01_luv_club_hiphop"),
    joaat("sb_01_vyb_lightshow"),
    joaat("sb_01_hotel_lobby"),
    joaat("vyb_launch_party_nies"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone {
    Hall,
    Foyer,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Idle,
    /// Waiting for the room and the DJ, then some points a frame.
    Create,
    Live,
    /// A refresh makes the game fill the points at once.
    Fill,
    /// The crowd is off; its points go when the last guests have.
    Leaving,
}

/// What is around the crowd.
#[derive(Clone, Copy)]
pub struct Around {
    pub at: [f32; 3],
    pub dist: f32,
    pub inside: bool,
    pub room_ready: bool,
    pub dj_done: bool,
    /// Guests wanted, and those of the mission too.
    pub wanted: bool,
    pub mission: bool,
}

pub struct Crowd {
    phase: Phase,
    want: bool,
    /// With the mission's guests: the points marked `near` are left out.
    mission: bool,
    states_on: bool,
    /// Time in the phase, and time that the room has been waited for, ms.
    spent: u64,
    waited: u64,
    last: u64,
    next: usize,
    fills: u32,
    refreshed: bool,
    zone: Option<Zone>,
    places: Places,
    sweep_at: u64,
    /// A point that would not go is logged once.
    stuck: bool,
    look_at: u64,
    booth_at: u64,
    groups: bool,
}

/// Whether the crowd is wanted: it comes at `COME` and goes beyond `GO`.
fn wanted(now: bool, on: bool, dist: f32) -> bool {
    on && dist <= if now { GO } else { COME }
}

pub fn zone_at(x: f32) -> Zone {
    if x > HALL_X { Zone::Hall } else { Zone::Foyer }
}

/// The game empties the zone that the player cannot see, so a zone counts as full from 85 %.
fn needs_guests(guests: usize, points: usize) -> bool {
    (guests as f32) < points as f32 * 0.85
}

impl Crowd {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            want: false,
            mission: true,
            states_on: false,
            spent: 0,
            waited: 0,
            last: 0,
            next: 0,
            fills: 0,
            refreshed: false,
            zone: None,
            places: Places::new(),
            sweep_at: 0,
            stuck: false,
            look_at: 0,
            booth_at: 0,
            groups: false,
        }
    }

    /// Every frame with a player.
    pub fn keep(&mut self, st: &State, n: &Natives, now: u64, a: Around) {
        let dt = now.saturating_sub(self.last).min(1_000);
        self.last = now;
        if self.phase != Phase::Idle {
            self.step(st, n, now, dt, a);
        }
        if !due(now, &mut self.look_at, LOOK_MS) {
            return;
        }
        if !self.groups && a.dist <= GO {
            self.groups = true;
            for group in GROUPS.iter().filter(|g| n.yes(n.group_there, &[**g as u64])) {
                n.call(n.group_on, &[*group as u64, 1]);
            }
        }
        let want = wanted(self.want, a.wanted, a.dist);
        if self.want && (!want || a.mission != self.mission) {
            self.stop(st, n);
        } else if want && !self.want {
            self.start(st, a.mission);
        }
    }

    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.spent = 0;
        self.refreshed = false;
    }

    fn start(&mut self, st: &State, mission: bool) {
        self.want = true;
        self.mission = mission;
        self.waited = 0;
        self.next = 0;
        self.fills = 0;
        self.zone = None;
        self.enter(Phase::Create);
        st.host.log(&format!("[VYB-CROWD] guests wanted{}", if mission { ", with those of the mission" } else { "" }));
    }

    fn stop(&mut self, st: &State, n: &Natives) {
        self.states(st, n, false);
        self.want = false;
        self.places.rest(n);
        let (_, resting, _) = self.places.numbers();
        st.host.log(&format!("[VYB-CROWD] off: {resting} own points make no more guests"));
        self.enter(Phase::Leaving);
    }

    /// The requests must not outlive the crowd: they beat the priority the mission itself uses.
    fn states(&mut self, st: &State, n: &Natives, on: bool) {
        if on == self.states_on {
            return;
        }
        self.states_on = on;
        let mut count = 0;
        for [name, value, priority] in PARTY_STATES.map(|s| s.map(u64::from)) {
            let done = if on {
                n.call(n.state_ask, &[ASKER as u64, name, value, priority, 1, 0, 0, 0])
            } else {
                n.call(n.state_drop, &[ASKER as u64, name, 1])
            };
            count += done.is_some() as u32;
        }
        n.call(n.state_now, &[]);
        let word = if on { "on" } else { "off" };
        st.host.log(&format!("[VYB-CROWD] map states of the party {word}: {count}/{}", PARTY_STATES.len()));
    }

    fn step(&mut self, st: &State, n: &Natives, now: u64, dt: u64, a: Around) {
        self.spent += dt;
        if a.dist < COME {
            self.empty_booth(n, now);
        }
        if matches!(self.phase, Phase::Live | Phase::Fill) && due(now, &mut self.sweep_at, EMPTY_MS) {
            self.sweep(st, n);
        }
        match self.phase {
            Phase::Idle => {}
            Phase::Create => self.create(st, n, dt, a),
            Phase::Fill if !self.refreshed => {
                self.refreshed = true;
                let [xy, z] = xyz(MIDDLE);
                n.call(n.people_refresh, &[xy, z, 3]);
                n.call(n.people_fill, &[]);
            }
            Phase::Fill if self.spent >= FILL_MS => {
                self.fills += 1;
                let (guests, points) = self.places.count(n, self.zone);
                let zone = self.zone;
                st.host.log(&format!("[VYB-CROWD] {zone:?}: {guests} of {points} places taken (fill {})", self.fills));
                self.enter(Phase::Live);
                self.spent = LIVE_MS; // the first refresh of a big crowd fills only a part: look again at once
            }
            Phase::Fill => {}
            Phase::Live => self.live(n, a),
            Phase::Leaving if self.spent >= EMPTY_MS => {
                self.spent = 0;
                if !self.places.any_taken(n) {
                    self.sweep(st, n);
                    if self.places.numbers().1 == 0 {
                        self.enter(Phase::Idle);
                    }
                }
            }
            Phase::Leaving => {}
        }
    }

    fn create(&mut self, st: &State, n: &Natives, dt: u64, a: Around) {
        if a.dist > COME {
            return;
        }
        if !a.room_ready && self.waited < ROOM_MS {
            self.waited += dt;
            self.spent = 0;
            return;
        }
        if !a.dj_done && self.spent < DJ_MS {
            return;
        }
        if self.next == 0 {
            self.states(st, n, self.mission);
            self.places.begin();
        }
        let end = (self.next + POINTS_A_FRAME).min(POINTS.len());
        for (i, p) in POINTS.iter().enumerate().take(end).skip(self.next) {
            self.places.take(n, i, p, !(p.near && self.mission));
        }
        self.next = end;
        if end == POINTS.len() {
            let (used, resting, found) = self.places.numbers();
            let all = POINTS.len();
            st.host.log(&format!(
                "[VYB-CROWD] {} of {all} points ready: {used} own, {found} of others; {resting} own to go",
                used + found
            ));
            self.enter(Phase::Live);
        }
    }

    /// Fills a zone when the player enters it, and again if it empties around them.
    fn live(&mut self, n: &Natives, a: Around) {
        let zone = a.inside.then(|| zone_at(a.at[0]));
        if zone != self.zone {
            self.zone = zone;
            self.fills = 0;
        } else if self.spent < LIVE_MS {
            return;
        }
        self.spent = 0;
        if zone.is_some() && self.fills < FILLS {
            let (guests, points) = self.places.count(n, zone);
            if needs_guests(guests, points) {
                self.enter(Phase::Fill);
            }
        }
    }

    /// The mission's places come with the map states, some seconds after the request, and again when the room
    /// streams in.
    fn empty_booth(&mut self, n: &Natives, now: u64) {
        if !self.states_on || now < self.booth_at {
            return;
        }
        self.booth_at = if self.phase == Phase::Live { now + BOOTH_MS } else { now };
        for spot in &KEPT_EMPTY {
            if let Some(Some(h)) = n.find(spot.kind, spot.at) {
                n.call(n.point_spawns, &[h[0], h[1], 0]);
                n.call(n.point_active, &[h[0], h[1], 0]);
            }
        }
    }

    /// Deletes the points that are not needed any more.
    fn sweep(&mut self, st: &State, n: &Natives) {
        let gone = self.places.sweep(n);
        let (used, resting, _) = self.places.numbers();
        if gone > 0 {
            self.stuck = false;
            st.host.log(&format!("[VYB-CROWD] {gone} own points deleted, {used} in use, {resting} still to go"));
        } else if self.phase == Phase::Leaving && resting > 0 && !self.stuck {
            self.stuck = true;
            st.host.log(&format!("[VYB-CROWD] {resting} own points do not go, trying again"));
        }
    }
}

#[repr(C, align(16))]
struct Aligned(Handle);

fn handle(answer: [u64; 4]) -> Option<Handle> {
    Some([answer[0], answer[1]]).filter(|h| *h != [0, 0])
}

impl Game for Natives {
    fn find(&self, kind: u32, at: [f32; 3]) -> Option<Option<Handle>> {
        let [xy, z] = xyz(at);
        self.call(self.point_find, &[xy, z, kind as u64, 0.3f32.to_bits() as u64, 0, 0]).map(handle)
    }

    fn make(&self, p: &Point) -> Option<Handle> {
        let [xy, z] = xyz(p.at);
        let turn = p.turn.to_radians().to_bits() as u64;
        self.call(self.point_make, &[0, 0, p.kind as u64, xy, z, turn, 0, 0, 1]).and_then(handle)
    }

    fn there(&self, point: &Handle) -> Option<bool> {
        self.call(self.point_there, point).map(|r| r[0] & 0xff != 0)
    }

    fn taken(&self, point: &Handle) -> Option<bool> {
        self.call(self.point_guest, point).map(|r| handle(r).is_some())
    }

    fn activate(&self, point: &Handle) {
        self.call(self.point_active, &[point[0], point[1], 1]);
    }

    fn spawns(&self, point: &Handle, on: bool) {
        self.call(self.point_spawns, &[point[0], point[1], on as u64]);
    }

    fn delete(&self, point: &Handle) {
        // takes the place of the number, not the number itself
        let number = Aligned(*point);
        self.call(self.point_delete, &[&raw const number as u64]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_near_and_goes_far() {
        assert!(!wanted(false, true, 70.0));
        assert!(wanted(false, true, 60.0));
        assert!(wanted(true, true, 95.0));
        assert!(!wanted(true, true, 96.0));
        assert!(!wanted(true, false, 10.0));
    }

    #[test]
    fn the_tables_are_whole() {
        // as the script logged them: 76 points besides the mission's guests, 61 in the hall and 15 in the foyer
        let own: Vec<_> = POINTS.iter().filter(|p| !p.near).collect();
        assert_eq!((POINTS.len(), own.len()), (334, 76));
        assert_eq!(own.iter().filter(|p| zone_at(p.at[0]) == Zone::Hall).count(), 61);
        assert!(POINTS.iter().all(|p| (1930.0..2045.0).contains(&p.at[0]) && (0.0..360.0).contains(&p.turn)));
    }

    #[test]
    fn kinds_are_names_of_scenarios() {
        assert_eq!(joaat("stand_drink"), 0x68AA_60CB);
        assert_eq!(joaat("stand_cellphone"), 0xA987_83F1);
    }

    #[test]
    fn a_zone_is_full_from_85_percent() {
        assert!(needs_guests(51, 61));
        assert!(!needs_guests(52, 61));
        assert!(!needs_guests(0, 0));
    }
}
