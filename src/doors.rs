//! Unlocks the club's doors. Their numbers never change, so the list is fixed (`door_ids.rs`).
use super::door_ids::DOORS;
use super::drive::Natives;
use super::show::Code;
use super::{MAP_PIN, State, show};

/// Bits that keep a door shut: locked, barred, stuck, and bits 20 and 24 of the club's story doors.
const SHUT: u32 = 0x0130_0401;
/// `(number) -> door record`, 0 when the game does not know it.
const FIND: Code = Code(0x0068_6700, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28]);
/// A record's state bits.
const BITS: usize = 0x34;
/// How often one door is asked before it is left alone.
const TRIES: u8 = 3;
/// Looks after arriving until the count is logged (about 10 s, when the building has loaded).
const SETTLED: u32 = 14;

/// `0xDB << 24 | place in DOORS`: is the door shut? Asked through the game function that the plugin hooks, as
/// the door records may only be read while the game's script lock is held.
pub const DOOR_CMD: u32 = 0xdb;
const UNKNOWN: u32 = 1;
const OPEN: u32 = 2;
const CLOSED: u32 = 3;

/// The answer to `DOOR_CMD`.
pub fn answer(st: &State, place: u32) -> u32 {
    let Some(id) = DOORS.get(place as usize) else { return UNKNOWN };
    if !FIND.ok(&st.host) {
        return UNKNOWN;
    }
    let record = show::call(st, FIND, &[*id]).unwrap_or(0) as usize;
    match if record == 0 { None } else { st.host.read_u32(record + BITS) } {
        None => UNKNOWN,
        Some(bits) if bits & SHUT != 0 => CLOSED,
        Some(_) => OPEN,
    }
}

pub struct Doors {
    asked: [u8; DOORS.len()],
    looks: u32,
}

/// Whether to ask a door again: `asked` times before, and it is `shut` now.
fn ask(asked: u8, shut: bool, force: bool) -> bool {
    force || asked == 0 || (shut && asked < TRIES)
}

impl Doors {
    pub const fn new() -> Self {
        Self { asked: [0; DOORS.len()], looks: 0 }
    }

    /// The next visit starts anew: the game locks the doors again when it loads them.
    pub fn forget(&mut self) {
        *self = Self::new();
    }

    /// Unlocks the loaded doors. `force` also swings them open.
    pub fn unlock(&mut self, st: &State, n: &Natives, force: bool) {
        let (mut loaded, mut shut, mut count) = (0, 0, 0);
        for (place, (id, asked)) in DOORS.iter().zip(&mut self.asked).enumerate() {
            if !n.yes(n.door_loaded, &[*id]) {
                continue;
            }
            loaded += 1;
            let args = [MAP_PIN as u32 as u64, (DOOR_CMD << 24) as u64 | place as u64, u32::MAX as u64];
            let closed = match n.call(n.show, &args).map_or(UNKNOWN, |r| r[0] as u32) {
                CLOSED => true,
                OPEN => false,
                _ => continue,
            };
            shut += closed as u32;
            if !ask(*asked, closed, force) {
                continue;
            }
            *asked = asked.saturating_add(1);
            count += 1;
            n.call(n.door_flags, &[*id, 1, SHUT as u64, 0, 0]);
            n.call(n.door_access, &[*id, 0]);
            n.call(n.door_group, &[*id, 0, 0]);
            n.call(n.door_lock_state, &[*id, 0]);
            n.call(n.door_distance, &[*id, 3.0f32.to_bits() as u64]);
            if force {
                n.call(n.door_ratio, &[*id, 0.95f32.to_bits() as u64, 0, 2]);
            }
        }
        self.looks += 1;
        if count != 0 || self.looks == SETTLED {
            let does = if force { "opened" } else { "unlocked" };
            let known = if FIND.ok(&st.host) { "" } else { "; door lookup differs from 1.0.2.1" };
            st.host.log(&format!("[VYB-DOORS] {does} {count}; loaded {loaded}/{}, shut {shut}{known}", DOORS.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_once_and_again_only_while_shut() {
        assert!(ask(0, false, false));
        assert!(!ask(1, false, false));
        assert!(ask(1, true, false));
        assert!(!ask(TRIES, true, false));
        assert!(ask(TRIES, false, true));
    }

    #[test]
    fn no_door_twice() {
        let mut ids = DOORS.to_vec();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), DOORS.len());
        assert!(!ids.contains(&0));
    }
}
