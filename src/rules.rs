//! Inside the club: no jumping, no running, no weapons. And the club's icon on the map, all the time.
use super::drive::{Natives, joaat};
use super::{MAP_BLIP, State};
use std::sync::atomic::Ordering;

const UNARMED: u32 = 0x5595_784F;
const WALK: f32 = 1.0;
const BLOCKED: [u32; 10] = [
    joaat("INPUT_JUMP"),
    joaat("INPUT_SPRINT"),
    joaat("INPUT_TOGGLE_HOLSTER"),
    joaat("INPUT_DRAW_WEAPON"),
    joaat("INPUT_NEXT_WEAPON"),
    joaat("INPUT_PREV_WEAPON"),
    joaat("INPUT_SELECT_NEXT_WEAPON"),
    joaat("INPUT_SELECT_PREV_WEAPON"),
    joaat("INPUT_SELECT_WEAPON_MELEE"),
    joaat("INPUT_SELECT_WEAPON_HANDGUN"),
];

/// The person whose speed is limited, if any.
pub struct Rules {
    capped: Option<[u64; 2]>,
}

impl Rules {
    pub const fn new() -> Self {
        Self { capped: None }
    }

    /// Every frame, as the game forgets a blocked button after one.
    pub fn keep(&mut self, st: &State, n: &Natives, ped: [u64; 2], inside: bool) {
        if inside != self.capped.is_some() {
            st.host.log(&format!("[VYB-RULES] {}", if inside { "on" } else { "off" }));
        }
        if let Some(old) = self.capped.filter(|old| !inside || *old != ped) {
            n.call(n.free_speed, &old);
            self.capped = None;
        }
        if !inside {
            return;
        }
        for button in BLOCKED {
            n.call(n.block_button, &[0, button as u64, 0]);
        }
        n.call(n.limit_speed, &[ped[0], ped[1], WALK.to_bits() as u64]);
        self.capped = Some(ped);
        // a weapon from the weapon wheel, or one already in hand at the door, goes away at once
        if n.yes(n.armed, &[ped[0], ped[1], 7]) {
            n.call(n.hold_weapon, &[ped[0], ped[1], UNARMED as u64, 0, 0, 0, 0, 4]);
        }
    }
}

const ENTRANCE: [f32; 3] = [1938.5, 1155.5, 4.25];
/// The style that all clubs of the game share, the VYB logo, and the club in the game's list of places (also
/// its name).
const CLUB_STYLE: u32 = 0x92C1_A9E3;
const VYB_LOGO: u32 = joaat("blip_location_nightclub_vyb");
const VYB_PLACE: u32 = 0x9864_A5FC;

/// The map icon, looked after every 3 s.
pub struct Icon {
    id: u32,
    /// Empty answers in a row: one can be a loading hiccup, three mean that the icon is gone (a loaded save).
    missing: u8,
    /// Icons made since one last lasted a minute, and looks to wait before the next.
    made: u8,
    wait: u32,
    lasted: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum IconStep {
    Wait,
    Make,
    Keep,
    Forget,
}

impl Icon {
    pub const fn new() -> Self {
        Self { id: 0, missing: 0, made: 0, wait: 1, lasted: 0 }
    }

    /// `there`: whether the game still has the icon.
    fn step(&mut self, there: bool) -> IconStep {
        if self.id == 0 {
            if self.made >= 5 {
                return IconStep::Wait;
            }
            if self.wait > 0 {
                self.wait -= 1;
                return IconStep::Wait;
            }
            self.made += 1;
            self.wait = 2 << self.made;
            self.lasted = 0;
            self.missing = 0;
            return IconStep::Make;
        }
        if there {
            self.missing = 0;
            self.lasted += 1;
            if self.lasted >= 20 {
                self.made = 0;
            }
            return IconStep::Keep;
        }
        self.missing += 1;
        if self.missing < 3 {
            return IconStep::Wait;
        }
        self.id = 0;
        self.wait = 1;
        IconStep::Forget
    }

    pub fn look(&mut self, st: &State, n: &Natives) {
        let there =
            self.id != 0 && n.call(n.icon_at, &[self.id as u64]).is_none_or(|at| at[0] != 0 || at[1] as u32 != 0);
        match self.step(there) {
            IconStep::Wait => {}
            IconStep::Keep => MAP_BLIP.store(self.id, Ordering::Relaxed),
            IconStep::Forget => MAP_BLIP.store(0, Ordering::Relaxed),
            IconStep::Make => {
                let [x, y, z] = ENTRANCE.map(|v| v.to_bits() as u64);
                self.id = n.call(n.icon_add, &[CLUB_STYLE as u64, x | y << 32, z]).map_or(0, |r| r[0] as u32);
                if self.id != 0 {
                    n.call(n.icon_logo, &[self.id as u64, VYB_LOGO as u64, 1]);
                    n.call(n.icon_name, &[self.id as u64, VYB_PLACE as u64]);
                }
                MAP_BLIP.store(self.id, Ordering::Relaxed);
                st.host.log(&format!("[VYB-MAP] club icon {}", self.id));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_icon() -> Icon {
        let mut i = Icon::new();
        assert_eq!([i.step(false), i.step(false)], [IconStep::Wait, IconStep::Make]);
        i.id = 7;
        i
    }

    #[test]
    fn one_empty_answer_keeps_the_icon() {
        let mut i = with_icon();
        assert_eq!(
            [i.step(false), i.step(true), i.step(false), i.step(false)],
            [IconStep::Wait, IconStep::Keep, IconStep::Wait, IconStep::Wait]
        );
        assert_eq!(i.step(false), IconStep::Forget);
        assert_eq!([i.step(false), i.step(false)], [IconStep::Wait, IconStep::Make]);
    }

    #[test]
    fn gives_up_when_the_game_makes_none() {
        let mut i = Icon::new();
        assert_eq!((0..1000).filter(|_| i.step(false) == IconStep::Make).count(), 5);
    }
}
