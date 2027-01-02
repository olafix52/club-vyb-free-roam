//! Which of the crowd's scenario points are the mod's own. Only those are changed or deleted: a point that the game, the
//! mission or another mod has made is counted, and keeps a second one from being made at its place, but is left as it
//! is. (The mission's places behind the DJ desk are another matter: `crowd` switches them off, and never deletes them.)
//!
//! An own point is forgotten only when the game no longer has it, so none can be left behind.
use super::crowd::{Point, Zone, zone_at};

pub type Handle = [u64; 2];

/// What the places need from the game. `None` from `find`, `there` and `taken` = the game did not answer: then nothing is
/// forgotten, deleted or made twice.
pub trait Game {
    fn find(&self, kind: u32, at: [f32; 3]) -> Option<Option<Handle>>;
    fn make(&self, p: &Point) -> Option<Handle>;
    fn there(&self, point: &Handle) -> Option<bool>;
    fn taken(&self, point: &Handle) -> Option<bool>;
    fn activate(&self, point: &Handle);
    /// Whether the point brings new guests.
    fn spawns(&self, point: &Handle, on: bool);
    fn delete(&self, point: &Handle);
}

struct Own {
    /// Its place in the table of points.
    index: usize,
    point: Handle,
    zone: Zone,
    /// Part of the present crowd. The others go as soon as nobody is at them.
    used: bool,
}

pub struct Places {
    own: Vec<Own>,
    found: Vec<(Handle, Zone)>,
}

impl Places {
    pub const fn new() -> Self {
        Self { own: Vec::new(), found: Vec::new() }
    }

    /// A new crowd is about to take its places. Own points of an earlier one stay, for `take` or `sweep`.
    pub fn begin(&mut self) {
        self.found.clear();
    }

    /// Sees to the point `index` of the table; `wanted`: it is part of this crowd.
    pub fn take(&mut self, g: &impl Game, index: usize, p: &Point, wanted: bool) {
        if let Some(i) = self.own.iter().position(|o| o.index == index) {
            if g.there(&self.own[i].point) != Some(false) {
                let own = &mut self.own[i];
                own.used = wanted;
                if wanted {
                    // one of them lies at a place that `crowd` switches off behind the DJ desk
                    g.activate(&own.point);
                }
                return g.spawns(&own.point, wanted);
            }
            self.own.swap_remove(i);
        }
        if !wanted {
            return;
        }
        let zone = zone_at(p.at[0]);
        match g.find(p.kind, p.at) {
            None => {}
            // the same point serves two places of the table
            Some(Some(point)) if self.own.iter().any(|o| o.point == point) => {}
            Some(Some(point)) => self.found.push((point, zone)),
            Some(None) => {
                if let Some(point) = g.make(p) {
                    self.own.push(Own { index, point, zone, used: true });
                    g.activate(&point);
                    g.spawns(&point, true);
                }
            }
        }
    }

    /// The crowd is over: no more guests, and every own point may go.
    pub fn rest(&mut self, g: &impl Game) {
        for own in &mut self.own {
            own.used = false;
            g.spawns(&own.point, false);
        }
        self.found.clear();
    }

    /// Deletes the own points that are no longer used and that nobody is at. How many went.
    pub fn sweep(&mut self, g: &impl Game) -> usize {
        let before = self.own.len();
        self.own.retain(|o| {
            if o.used {
                return true;
            }
            if g.there(&o.point) == Some(true) && g.taken(&o.point) == Some(false) {
                g.delete(&o.point);
            }
            g.there(&o.point) != Some(false)
        });
        before - self.own.len()
    }

    /// Is somebody at an own point, or could be?
    pub fn any_taken(&self, g: &impl Game) -> bool {
        self.own.iter().any(|o| g.taken(&o.point) != Some(false))
    }

    /// Guests at the points of the present crowd, and the points, of one zone.
    pub fn count(&self, g: &impl Game, zone: Option<Zone>) -> (usize, usize) {
        let own = self.own.iter().filter(|o| o.used).map(|o| (&o.point, o.zone));
        let points = own.chain(self.found.iter().map(|(h, z)| (h, *z)));
        points
            .filter(|(_, z)| zone.is_none_or(|want| *z == want))
            .fold((0, 0), |(guests, points), (h, _)| (guests + (g.taken(h) == Some(true)) as usize, points + 1))
    }

    /// Own points in use, own points that are to go, and points of others.
    pub fn numbers(&self) -> (usize, usize, usize) {
        let used = self.own.iter().filter(|o| o.used).count();
        (used, self.own.len() - used, self.found.len())
    }
}

#[cfg(test)]
mod tests {
    use super::super::crowd_points::POINTS;
    use super::*;
    use std::cell::{Cell, RefCell};

    struct Made {
        point: Handle,
        kind: u32,
        at: [f32; 3],
        foreign: bool,
        taken: bool,
        active: bool,
        spawns: bool,
    }

    /// A game with the points that there are.
    #[derive(Default)]
    struct Fake {
        points: RefCell<Vec<Made>>,
        last: Cell<u64>,
        most: Cell<usize>,
        /// Deleting does nothing.
        stuck: Cell<bool>,
        /// Questions are not answered.
        mute: Cell<bool>,
    }

    impl Fake {
        fn add(&self, p: &Point, foreign: bool) -> Handle {
            self.last.set(self.last.get() + 1);
            let point = [self.last.get(), 7];
            let mut points = self.points.borrow_mut();
            points.push(Made {
                point,
                kind: p.kind,
                at: p.at,
                foreign,
                taken: false,
                active: foreign,
                spawns: foreign,
            });
            self.most.set(self.most.get().max(points.iter().filter(|m| !m.foreign).count()));
            point
        }

        fn own(&self) -> usize {
            self.points.borrow().iter().filter(|m| !m.foreign).count()
        }

        fn set_taken(&self, taken: bool) {
            self.points.borrow_mut().iter_mut().for_each(|m| m.taken = taken);
        }
    }

    impl Game for Fake {
        fn find(&self, kind: u32, at: [f32; 3]) -> Option<Option<Handle>> {
            let points = self.points.borrow();
            (!self.mute.get()).then(|| points.iter().find(|m| m.kind == kind && m.at == at).map(|m| m.point))
        }
        fn make(&self, p: &Point) -> Option<Handle> {
            Some(self.add(p, false))
        }
        fn there(&self, point: &Handle) -> Option<bool> {
            (!self.mute.get()).then(|| self.points.borrow().iter().any(|m| m.point == *point))
        }
        fn taken(&self, point: &Handle) -> Option<bool> {
            (!self.mute.get()).then(|| self.points.borrow().iter().any(|m| m.point == *point && m.taken))
        }
        fn activate(&self, point: &Handle) {
            let mut points = self.points.borrow_mut();
            let Some(m) = points.iter_mut().find(|m| m.point == *point) else { return };
            assert!(!m.foreign, "switched on a point of somebody else");
            m.active = true;
        }
        fn spawns(&self, point: &Handle, on: bool) {
            let mut points = self.points.borrow_mut();
            let Some(m) = points.iter_mut().find(|m| m.point == *point) else { return };
            assert!(!m.foreign, "changed a point of somebody else");
            m.spawns = on;
        }
        fn delete(&self, point: &Handle) {
            let mut points = self.points.borrow_mut();
            let Some(i) = points.iter().position(|m| m.point == *point) else { return };
            assert!(!points[i].foreign, "deleted a point of somebody else");
            assert!(!points[i].taken, "deleted a point with a guest");
            if !self.stuck.get() {
                points.remove(i);
            }
        }
    }

    /// The crowd comes, with or without the mission's guests.
    fn come(places: &mut Places, g: &Fake, mission: bool) {
        places.begin();
        for (i, p) in POINTS.iter().enumerate() {
            places.take(g, i, p, !(p.near && mission));
        }
        assert_eq!(places.own.len(), g.own(), "every own point is known");
    }

    #[test]
    fn mission_guests_off_on_off() {
        let (g, mut places) = (Fake::default(), Places::new());
        come(&mut places, &g, true);
        assert_eq!(places.numbers(), (76, 0, 0));
        places.rest(&g);
        come(&mut places, &g, false);
        assert_eq!(places.numbers(), (334, 0, 0));
        g.set_taken(true);
        places.rest(&g);
        // on again before anything was deleted: the other 258 are kept until their guests have gone
        come(&mut places, &g, true);
        assert_eq!(places.numbers(), (76, 258, 0));
        assert_eq!(places.count(&g, None), (76, 76));
        assert_eq!(g.points.borrow().iter().filter(|m| m.spawns).count(), 76);
        assert_eq!(places.sweep(&g), 0);
        g.set_taken(false);
        assert_eq!(places.sweep(&g), 258);
        assert_eq!(g.own(), 76);
        places.rest(&g);
        come(&mut places, &g, false);
        places.rest(&g);
        assert_eq!(places.sweep(&g), 334);
        assert_eq!((g.own(), g.most.get()), (0, 334));
    }

    #[test]
    fn back_before_the_points_are_gone() {
        let (g, mut places) = (Fake::default(), Places::new());
        for mission in [false, true, true, false, true] {
            come(&mut places, &g, mission);
            places.rest(&g);
        }
        assert_eq!(g.most.get(), 334);
        assert_eq!(places.sweep(&g), 334);
        assert_eq!((g.own(), places.numbers()), (0, (0, 0, 0)));
    }

    #[test]
    fn a_crowd_that_stops_half_way_leaves_nothing() {
        let (g, mut places) = (Fake::default(), Places::new());
        come(&mut places, &g, false);
        places.rest(&g);
        places.begin();
        for (i, p) in POINTS.iter().enumerate().take(100) {
            places.take(&g, i, p, true);
        }
        places.rest(&g);
        assert_eq!((places.sweep(&g), g.own()), (334, 0));
    }

    /// `Fake` refuses any change to a point of somebody else.
    #[test]
    fn points_of_others_stay_as_they_are() {
        let (g, mut places) = (Fake::default(), Places::new());
        let near = POINTS.iter().find(|p| p.near).unwrap();
        let far = POINTS.iter().find(|p| !p.near).unwrap();
        g.add(near, true);
        g.add(far, true);
        for mission in [true, false, true] {
            come(&mut places, &g, mission);
            let (used, _, found) = places.numbers();
            assert_eq!((used, found), if mission { (75, 1) } else { (332, 2) });
            places.rest(&g);
        }
        places.sweep(&g);
        assert_eq!((g.own(), g.points.borrow().len()), (0, 2));
        assert!(g.points.borrow().iter().all(|m| m.spawns));
    }

    #[test]
    fn a_point_that_does_not_go_is_tried_again() {
        let (g, mut places) = (Fake::default(), Places::new());
        come(&mut places, &g, true);
        places.rest(&g);
        g.stuck.set(true);
        assert_eq!((places.sweep(&g), places.numbers()), (0, (0, 76, 0)));
        g.stuck.set(false);
        assert_eq!((places.sweep(&g), places.numbers()), (76, (0, 0, 0)));
    }

    #[test]
    fn without_an_answer_nothing_is_lost_or_made_twice() {
        let (g, mut places) = (Fake::default(), Places::new());
        come(&mut places, &g, true);
        g.mute.set(true);
        places.rest(&g);
        assert!(places.any_taken(&g));
        assert_eq!((places.sweep(&g), places.numbers(), g.own()), (0, (0, 76, 0), 76));
        // the 258 others cannot be looked for, so they are not made
        come(&mut places, &g, false);
        assert_eq!((places.numbers(), places.count(&g, None)), ((76, 0, 0), (0, 76)));
        g.mute.set(false);
        places.rest(&g);
        assert_eq!((places.sweep(&g), g.own()), (76, 0));
    }

    #[test]
    fn a_point_that_was_switched_off_is_on_when_used_again() {
        let (g, mut places) = (Fake::default(), Places::new());
        come(&mut places, &g, false);
        places.rest(&g);
        g.points.borrow_mut().iter_mut().for_each(|m| m.active = false);
        come(&mut places, &g, true);
        assert_eq!(g.points.borrow().iter().filter(|m| m.active).count(), 76);
        come(&mut places, &g, false);
        assert!(g.points.borrow().iter().all(|m| m.active && m.spawns));
    }

    #[test]
    fn a_point_that_the_game_lost_is_made_again() {
        let (g, mut places) = (Fake::default(), Places::new());
        come(&mut places, &g, true);
        g.points.borrow_mut().clear();
        come(&mut places, &g, true);
        assert_eq!((g.own(), places.numbers()), (76, (76, 0, 0)));
    }
}
