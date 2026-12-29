//! The volume level that the keys change. It is only shown for now; sound comes with M4.

use std::time::{Duration, Instant};

use smithay::utils::{Logical, Rectangle};

/// Steps from silent to loudest.
const STEPS: i32 = 15;

/// How long the level stays on the screen after the last key press.
pub const SHOWN_FOR: Duration = Duration::from_secs(2);

/// Size of the bar in layout units.
const BAR: (i32, i32) = (240, 12);

/// Distance of the bar from the top of the screen, in layout units.
const TOP: i32 = 64;

/// The level, and when it was last changed.
#[derive(Debug)]
pub struct Volume {
    level: i32,
    pressed: Option<Instant>,
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            level: STEPS / 2,
            pressed: None,
        }
    }
}

impl Volume {
    /// Changes the level by one step and shows it. It stops at both ends.
    ///
    /// # Arguments
    ///
    /// * `louder` - True for the volume up key.
    /// * `now` - The current time.
    pub fn press(&mut self, louder: bool, now: Instant) {
        let step = if louder { 1 } else { -1 };
        self.level = (self.level + step).clamp(0, STEPS);
        self.pressed = Some(now);
    }

    /// Computes what to draw.
    ///
    /// # Arguments
    ///
    /// * `now` - The current time.
    /// * `screen_width` - In layout units.
    ///
    /// # Returns
    ///
    /// The filled part of the bar and the whole bar, or nothing when it isn't shown.
    pub fn bar(&self, now: Instant, screen_width: i32) -> Option<[Rectangle<i32, Logical>; 2]> {
        self.pressed.filter(|pressed| now < *pressed + SHOWN_FOR)?;

        let corner = ((screen_width - BAR.0) / 2, TOP);
        let filled = (BAR.0 * self.level / STEPS, BAR.1);
        Some([
            Rectangle::new(corner.into(), filled.into()),
            Rectangle::new(corner.into(), BAR.into()),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads how much of the bar is filled right after a press.
    fn filled(volume: &Volume, now: Instant) -> i32 {
        volume.bar(now, 360).unwrap()[0].size.w
    }

    /// Each key moves the level its own way, within the bar.
    #[test]
    fn fr21_volume_keys_move_the_level() {
        let now = Instant::now();
        let mut volume = Volume::default();
        volume.press(true, now);
        let louder = filled(&volume, now);
        volume.press(false, now);
        assert!(filled(&volume, now) < louder);

        for _ in 0..2 * STEPS {
            volume.press(true, now);
        }

        assert_eq!(filled(&volume, now), BAR.0);

        for _ in 0..2 * STEPS {
            volume.press(false, now);
        }

        assert_eq!(filled(&volume, now), 0);
        volume.press(true, now);
        assert!(filled(&volume, now) > 0);
    }

    /// The level appears with a key press and goes away by itself.
    #[test]
    fn fr21_the_level_is_shown_for_a_moment() {
        let now = Instant::now();
        let mut volume = Volume::default();
        assert!(volume.bar(now, 360).is_none());

        volume.press(true, now);
        volume.press(true, now + SHOWN_FOR / 2);
        assert!(volume.bar(now + SHOWN_FOR, 360).is_some());
        assert!(volume.bar(now + SHOWN_FOR / 2 + SHOWN_FOR, 360).is_none());
    }

    /// The bar is centred on the Pixel 3a's screen.
    #[test]
    fn fr21_the_bar_is_centred() {
        let now = Instant::now();
        let mut volume = Volume::default();
        volume.press(true, now);
        let [_, whole] = volume.bar(now, 360).unwrap();
        assert_eq!(whole.loc.x, 360 - whole.loc.x - whole.size.w);
    }
}
