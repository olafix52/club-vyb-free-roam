//! The club's page in PengVIn's mod menu: switches, which PengVIn saves, and the teleports.
use super::State;
use super::drive::Natives;
use super::room::xyz;
use pengvin_mod::config::{Config, ConfigId};
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy)]
pub enum Switch {
    Doors,
    Props,
    Show,
    Screens,
    Smoke,
    Crowd,
    MissionGuests,
}

/// In the order of `Switch`: key, name, explanation. All are on at first.
const SWITCHES: [(&str, &str, &str); 7] = [
    ("doors", "Unlock the doors", "Keeps the doors of Club VYB unlocked"),
    ("props", "Party props and DJ booth", "Bar, VIP tables, lounge and the DJ booth"),
    ("show", "Light show", "The Headliners party lights, the DJ's music and the pad haptics"),
    ("screens", "Screens and stairs", "Plays the club's video on the screens and stairs"),
    ("smoke", "Smoke machines", "Fog from the two machines at the DJ booth"),
    ("crowd", "Guests and DJ", "The crowd of the club, and the DJ at his desk"),
    (
        "mission_guests",
        "Headliners guests",
        "Adds the guests of the Headliners mission, in their outfits. Turn this off before you play that mission",
    ),
];

const FORCE_OPEN: u32 = 4;
const BUTTONS: [(&str, &str, &str); 4] = [
    ("tp_entrance", "Go to the entrance", "Teleports you to the street in front of the club"),
    ("tp_floor", "Go to the dance floor", "From outside with a stop of 7 s at the lobby bar"),
    ("tp_bar", "Go to the upper bar", "From outside with a stop of 7 s at the lobby bar"),
    ("force_open", "Swing the doors open", "Unlocks all doors again and opens them"),
];

static MENU: OnceLock<(Config, [Option<ConfigId>; SWITCHES.len()])> = OnceLock::new();
/// The button pressed last, 1 to 4 in the order of `BUTTONS`; 0 = none.
static PRESSED: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn press(button: usize, _id: ConfigId) {
    let _ = std::panic::catch_unwind(|| PRESSED.store(button as u32, Ordering::Relaxed));
}

/// Only valid while the mod starts.
pub fn init(st: &State, config: Config) {
    let ids = SWITCHES.map(|(key, label, text)| config.register_bool(key, label, text, true, None, 0));
    let buttons = BUTTONS
        .iter()
        .enumerate()
        .filter(|(k, (key, label, text))| config.register_button(key, label, text, press, k + 1).is_some());
    let (switches, buttons) = (ids.iter().flatten().count(), buttons.count());
    st.host.log(&format!("[VYB-MENU] {switches}/{} switches, {buttons}/{} buttons", SWITCHES.len(), BUTTONS.len()));
    let _ = MENU.set((config, ids));
}

/// A switch that could not be made counts as on.
pub fn on(switch: Switch) -> bool {
    MENU.get().is_none_or(|(config, ids)| ids[switch as usize].is_none_or(|id| config.get_bool(id)))
}

struct Place {
    at: [f32; 3],
    /// Radians, as the game takes them; it refuses degrees.
    turn: f32,
}

const PLACES: [Place; 3] = [
    Place { at: [1938.5, 1155.5, 4.25], turn: -FRAC_PI_2 },
    Place { at: [2014.0, 1168.5, 1.25], turn: -FRAC_PI_2 },
    Place { at: [1999.5, 1157.5, 4.75], turn: PI },
];
/// The barmaids of the hall only serve someone who came past the lobby bar, so the way in from outside stops there.
const LOBBY: Place = Place { at: [1961.16, 1142.48, 4.72], turn: 2.0 * PI / 3.0 };
const STOP_MS: u64 = 7_000;
/// Closer to the middle of the club than this is not outside.
const OUTSIDE: f32 = 45.0;

fn gap(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum::<f32>().sqrt()
}

/// Whether the way to `place` first stops at the lobby bar.
fn by_the_lobby(place: usize, at: [f32; 3], centre: [f32; 3]) -> bool {
    place != 0 && gap(at, centre) > OUTSIDE && gap(at, LOBBY.at) > 15.0
}

pub struct Trip {
    next: Option<(usize, u64)>,
}

impl Trip {
    pub const fn new() -> Self {
        Self { next: None }
    }

    /// Does what was pressed. True: swing the doors open.
    pub fn look(&mut self, st: &State, n: &Natives, now: u64, ped: [u64; 2], at: [f32; 3], centre: [f32; 3]) -> bool {
        let pressed = PRESSED.swap(0, Ordering::Relaxed);
        if pressed == FORCE_OPEN {
            return true;
        }
        if let Some(place) = (pressed as usize).checked_sub(1).filter(|p| *p < PLACES.len()) {
            self.next = None;
            if by_the_lobby(place, at, centre) {
                self.next = Some((place, now + STOP_MS));
                go(st, n, ped, &LOBBY);
            } else {
                go(st, n, ped, &PLACES[place]);
            }
        } else if let Some((place, _)) = self.next.filter(|(_, t)| now >= *t) {
            self.next = None;
            if gap(at, LOBBY.at) < 6.0 {
                go(st, n, ped, &PLACES[place]); // dropped if the player walked off
            }
        }
        false
    }
}

fn go(st: &State, n: &Natives, ped: [u64; 2], place: &Place) {
    let [xy, z] = xyz(place.at);
    n.call(n.load_ground, &[xy, z]);
    n.call(n.move_to, &[ped[0], ped[1], xy, z, 0, 0, 0, 0]);
    n.call(n.turn_to, &[ped[0], ped[1], place.turn.to_bits() as u64]);
    st.host.log(&format!("[VYB-MENU] teleport to {:?}", place.at));
}

#[cfg(test)]
mod tests {
    use super::*;

    const CENTRE: [f32; 3] = [1985.0, 1164.0, 4.5];

    #[test]
    fn stops_at_the_lobby_only_on_the_way_in() {
        let street = [1900.0, 1100.0, 4.0];
        assert!(!by_the_lobby(0, street, CENTRE));
        assert!(by_the_lobby(1, street, CENTRE));
        assert!(!by_the_lobby(1, PLACES[2].at, CENTRE));
        assert!(!by_the_lobby(2, LOBBY.at, CENTRE));
    }
}
