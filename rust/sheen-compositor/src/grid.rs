//! Where the apps are on the home screen. All sizes are in layout units.

use smithay::utils::{Logical, Point, Rectangle};

/// Apps next to each other.
const COLUMNS: i32 = 4;

/// Rows that fit between the status bar and the strip where the swipe home starts.
const ROWS: i32 = 6;

/// Most apps that fit on the home screen.
pub const CAPACITY: usize = (COLUMNS * ROWS) as usize;

/// Width and height of the area that belongs to an app: its tile, its name and the
/// space around them. All of it can be tapped.
const CELL: (i32, i32) = (80, 100);

/// Top left corner of the first cell.
const START: (i32, i32) = (20, 56);

/// Width and height of a tile.
pub const TILE: i32 = 56;

/// Finds an app's area.
///
/// # Arguments
///
/// * `index` - The app's place, counted by row from the top left.
///
/// # Returns
///
/// The area.
pub fn cell(index: usize) -> Rectangle<i32, Logical> {
    let index = index as i32;
    let corner = (START.0 + index % COLUMNS * CELL.0, START.1 + index / COLUMNS * CELL.1);
    Rectangle::new(corner.into(), CELL.into())
}

/// Finds the app at a point.
///
/// # Arguments
///
/// * `at` - The point.
/// * `count` - How many apps there are.
///
/// # Returns
///
/// The app's place, or nothing between and below the apps.
pub fn hit(at: Point<f64, Logical>, count: usize) -> Option<usize> {
    (0..count.min(CAPACITY)).find(|&index| cell(index).to_f64().contains(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every app is on the screen, below the status bar and above the strip for the
    /// swipe home, and no two share a place.
    #[test]
    fn fr22_the_apps_fit_the_screen() {
        let screen = Rectangle::new((0, 32).into(), (360, 740 - 24 - 32).into());

        for index in 0..CAPACITY {
            assert!(screen.contains_rect(cell(index)), "{index}");
            assert!((0..index).all(|other| !cell(other).overlaps(cell(index))), "{index}");
        }
    }

    /// A tap finds the app under it, and nothing where no app is.
    #[test]
    fn fr22_a_tap_finds_the_app() {
        assert_eq!(hit((60.0, 80.0).into(), 5), Some(0));
        assert_eq!(hit((300.0, 80.0).into(), 5), Some(3));
        assert_eq!(hit((60.0, 180.0).into(), 5), Some(4));
        assert_eq!(hit((140.0, 180.0).into(), 5), None);
        assert_eq!(hit((60.0, 10.0).into(), 5), None);
        assert_eq!(hit((5.0, 80.0).into(), 5), None);
    }
}
