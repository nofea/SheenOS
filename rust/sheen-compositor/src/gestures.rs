//! Decides whether a finger belongs to the app or to a gesture of the phone's own.

use smithay::backend::input::TouchSlot;
use smithay::utils::{Logical, Point};

/// Height of the strip at the bottom of the screen where the swipe home starts, in
/// layout units (about 4 mm). Apps never get a finger that lands there.
const EDGE: f64 = 24.0;

/// How far up that finger has to move before the home screen appears, in layout units.
const SWIPE: f64 = 60.0;

/// What a movement means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Movement {
    /// The app's finger moved.
    App,
    /// Nothing to do: it isn't the app's finger, and the swipe isn't complete.
    Ignored,
    /// The swipe is complete: show the home screen.
    Home,
}

/// The fingers on the screen.
#[derive(Debug, Default)]
pub struct Fingers {
    /// The one that landed in the bottom strip, and the height it landed at.
    edge: Option<(TouchSlot, f64)>,
    /// The app's fingers and where each one is.
    app: Vec<(TouchSlot, Point<f64, Logical>)>,
}

impl Fingers {
    /// Adds a finger that touched the screen.
    ///
    /// # Arguments
    ///
    /// * `slot` - The touchscreen's number for the finger.
    /// * `at` - Where it is.
    /// * `height` - The height of the screen.
    ///
    /// # Returns
    ///
    /// True if the finger belongs to the app.
    pub fn down(&mut self, slot: TouchSlot, at: Point<f64, Logical>, height: i32) -> bool {
        // The touchscreen reuses numbers, and a lost "up" must not leave an old finger behind.
        self.up(slot);

        if at.y >= f64::from(height) - EDGE {
            // A second finger in the strip is ignored; the first one decides.
            self.edge.get_or_insert((slot, at.y));
            return false;
        }

        self.app.push((slot, at));
        true
    }

    /// Moves a finger.
    ///
    /// # Arguments
    ///
    /// * `slot` - The touchscreen's number for the finger.
    /// * `at` - Where it is now.
    ///
    /// # Returns
    ///
    /// What the movement means. A finger completes at most one swipe.
    pub fn moved(&mut self, slot: TouchSlot, at: Point<f64, Logical>) -> Movement {
        if let Some((_, place)) = self.app.iter_mut().find(|(other, _)| *other == slot) {
            *place = at;
            return Movement::App;
        }

        match self.edge {
            Some((edge, start)) if edge == slot && start - at.y >= SWIPE => {
                self.edge = None;
                Movement::Home
            }
            _ => Movement::Ignored,
        }
    }

    /// Removes a finger that left the screen.
    ///
    /// # Arguments
    ///
    /// * `slot` - The touchscreen's number for the finger.
    ///
    /// # Returns
    ///
    /// True if it was the app's.
    pub fn up(&mut self, slot: TouchSlot) -> bool {
        self.edge = self.edge.filter(|(edge, _)| *edge != slot);
        let before = self.app.len();
        self.app.retain(|(other, _)| *other != slot);
        self.app.len() < before
    }

    /// Forgets every finger. Each one is ignored until it touches the screen again.
    ///
    /// # Returns
    ///
    /// The app's fingers and where they were.
    pub fn clear(&mut self) -> Vec<(TouchSlot, Point<f64, Logical>)> {
        self.edge = None;
        std::mem::take(&mut self.app)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Height of the Pixel 3a's screen in layout units.
    const HEIGHT: i32 = 740;

    /// Names a finger.
    fn finger(id: u32) -> TouchSlot {
        Some(id).into()
    }

    /// Apps get every touch outside the bottom strip, wherever it goes afterwards.
    #[test]
    fn fr21_a_touch_on_the_app_stays_with_the_app() {
        let mut fingers = Fingers::default();
        assert!(fingers.down(finger(0), (100.0, 715.0).into(), HEIGHT));
        assert_eq!(fingers.moved(finger(0), (100.0, 730.0).into()), Movement::App);
        assert_eq!(fingers.moved(finger(0), (100.0, 100.0).into()), Movement::App);
        assert!(fingers.up(finger(0)));
    }

    /// Swiping up from the bottom edge goes home, once per finger.
    #[test]
    fn fr22_a_swipe_from_the_bottom_edge_goes_home() {
        let mut fingers = Fingers::default();
        assert!(!fingers.down(finger(0), (180.0, 735.0).into(), HEIGHT));
        assert_eq!(fingers.moved(finger(0), (180.0, 700.0).into()), Movement::Ignored);
        assert_eq!(fingers.moved(finger(0), (180.0, 670.0).into()), Movement::Home);
        assert_eq!(fingers.moved(finger(0), (180.0, 300.0).into()), Movement::Ignored);
        assert!(!fingers.up(finger(0)));
    }

    /// A tap in the strip, or a swipe that turns back early, does nothing.
    #[test]
    fn fr22_a_short_swipe_does_nothing() {
        let mut fingers = Fingers::default();
        fingers.down(finger(0), (180.0, 735.0).into(), HEIGHT);
        assert_eq!(fingers.moved(finger(0), (180.0, 690.0).into()), Movement::Ignored);
        assert!(!fingers.up(finger(0)));
        assert_eq!(fingers.moved(finger(0), (180.0, 300.0).into()), Movement::Ignored);
    }

    /// A second finger in the strip doesn't restart the first one's swipe.
    #[test]
    fn fr22_only_the_first_finger_in_the_strip_counts() {
        let mut fingers = Fingers::default();
        fingers.down(finger(0), (100.0, 735.0).into(), HEIGHT);
        fingers.down(finger(1), (200.0, 735.0).into(), HEIGHT);
        assert_eq!(fingers.moved(finger(1), (200.0, 300.0).into()), Movement::Ignored);
        assert_eq!(fingers.moved(finger(0), (100.0, 300.0).into()), Movement::Home);
    }

    /// Forgotten fingers have no effect until they touch the screen again.
    #[test]
    fn fr21_cleared_fingers_are_ignored() {
        let mut fingers = Fingers::default();
        fingers.down(finger(0), (100.0, 100.0).into(), HEIGHT);
        fingers.down(finger(1), (100.0, 735.0).into(), HEIGHT);
        fingers.moved(finger(0), (100.0, 120.0).into());
        assert_eq!(fingers.clear(), [(finger(0), (100.0, 120.0).into())]);
        assert_eq!(fingers.moved(finger(0), (100.0, 130.0).into()), Movement::Ignored);
        assert_eq!(fingers.moved(finger(1), (100.0, 100.0).into()), Movement::Ignored);
        assert!(!fingers.up(finger(0)));
    }
}
