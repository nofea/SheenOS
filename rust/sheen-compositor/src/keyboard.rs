//! Where the keys of the passphrase prompt are. All sizes are in layout units.

use smithay::utils::{Logical, Point, Rectangle, Size};

/// Width of the screen that the keys are laid out for.
const SCREEN: i32 = 360;

/// Width and height of a key, with the space around its picture.
const KEY: (i32, i32) = (35, 52);

/// Space on the left of a full row of ten keys. The right has the same.
const MARGIN: i32 = (SCREEN - 10 * KEY.0) / 2;

/// Top of the first row of keys. The last one ends above the strip where a swipe starts.
const TOP: i32 = 452;

/// Top and height of the two buttons above the keys.
const BUTTONS: (i32, i32) = (396, 48);

/// What the keys type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Small,
    Capital,
    Signs,
}

/// Something that can be tapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Types a character.
    Character(char),
    /// Removes the last character.
    Delete,
    /// Shows another set of characters.
    Show(Page),
    /// Tries the passphrase.
    Unlock,
    /// Closes the prompt.
    Later,
}

/// The rows of characters on a page. The digits are on every page.
///
/// # Arguments
///
/// * `page` - The page.
///
/// # Returns
///
/// Four rows, from top to bottom.
fn rows(page: Page) -> [&'static str; 4] {
    match page {
        Page::Small => ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"],
        Page::Capital => ["1234567890", "QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"],
        Page::Signs => ["1234567890", "!@#$%^&*()", "-_=+[]{}\\|", ";:'\"<>/?`~"],
    }
}

/// Lists the keys of a page and the buttons above them.
///
/// # Arguments
///
/// * `page` - The page.
///
/// # Returns
///
/// Every key and the area where it can be tapped. No two overlap.
pub fn keys(page: Page) -> Vec<(Key, Rectangle<i32, Logical>)> {
    let half = SCREEN / 2;
    let mut keys = vec![
        (Key::Later, area(0, BUTTONS.0, half, BUTTONS.1)),
        (Key::Unlock, area(half, BUTTONS.0, half, BUTTONS.1)),
    ];

    for (row, characters) in rows(page).into_iter().enumerate() {
        // Each row is centred.
        let left = (SCREEN - characters.len() as i32 * KEY.0) / 2;

        for (column, character) in characters.chars().enumerate() {
            let x = left + column as i32 * KEY.0;
            keys.push((Key::Character(character), key(x, row as i32, 1)));
        }
    }

    // The keys that aren't characters stay where they are on every page.
    let (letters, signs) = match page {
        Page::Small => (Page::Capital, Page::Signs),
        Page::Capital => (Page::Small, Page::Signs),
        Page::Signs => (Page::Small, Page::Small),
    };

    if page != Page::Signs {
        keys.push((Key::Show(letters), area(0, TOP + 3 * KEY.1, 52, KEY.1)));
    }

    keys.extend([
        (Key::Show(signs), key(MARGIN, 4, 2)),
        (Key::Character(','), key(MARGIN + 2 * KEY.0, 4, 1)),
        (Key::Character(' '), key(MARGIN + 3 * KEY.0, 4, 4)),
        (Key::Character('.'), key(MARGIN + 7 * KEY.0, 4, 1)),
        (Key::Delete, key(MARGIN + 8 * KEY.0, 4, 2)),
    ]);
    keys
}

/// Finds the area of a key in one of the five rows.
///
/// # Arguments
///
/// * `x` - Its left edge.
/// * `row` - The row, from 0.
/// * `columns` - How many normal keys it is wide.
///
/// # Returns
///
/// The area.
fn key(x: i32, row: i32, columns: i32) -> Rectangle<i32, Logical> {
    area(x, TOP + row * KEY.1, columns * KEY.0, KEY.1)
}

/// Makes a rectangle.
///
/// # Arguments
///
/// * `x` - Left edge.
/// * `y` - Top edge.
/// * `width` - Width.
/// * `height` - Height.
///
/// # Returns
///
/// The rectangle.
fn area(x: i32, y: i32, width: i32, height: i32) -> Rectangle<i32, Logical> {
    Rectangle::new((x, y).into(), Size::from((width, height)))
}

/// Finds the key at a point.
///
/// # Arguments
///
/// * `page` - The page that is shown.
/// * `at` - The point.
///
/// # Returns
///
/// The key and its area, or nothing between the keys.
pub fn hit(page: Page, at: Point<f64, Logical>) -> Option<(Key, Rectangle<i32, Logical>)> {
    keys(page).into_iter().find(|(_, area)| area.to_f64().contains(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every page.
    const PAGES: [Page; 3] = [Page::Small, Page::Capital, Page::Signs];

    /// Whatever the setup accepts can be typed on the phone, and nothing else has a key.
    #[test]
    fn fr51_every_allowed_character_has_a_key() {
        let typed: Vec<char> = PAGES
            .into_iter()
            .flat_map(keys)
            .filter_map(|(key, _)| match key {
                Key::Character(character) => Some(character),
                _ => None,
            })
            .collect();

        for character in (0..=127u8).map(char::from) {
            assert_eq!(
                typed.contains(&character),
                sheen_data::is_allowed(character),
                "{character:?}"
            );
        }

        assert!(typed.iter().all(char::is_ascii));
    }

    /// Every page can be reached from every other one, and has the other keys.
    #[test]
    fn fr51_no_page_is_a_dead_end() {
        for page in PAGES {
            let keys: Vec<Key> = keys(page).into_iter().map(|(key, _)| key).collect();

            for needed in [Key::Delete, Key::Unlock, Key::Later] {
                assert!(keys.contains(&needed), "{page:?} lacks {needed:?}");
            }

            let next: Vec<Page> = keys
                .iter()
                .filter_map(|key| match key {
                    Key::Show(page) => Some(*page),
                    _ => None,
                })
                .collect();
            assert!(!next.contains(&page));
            assert_eq!(next.contains(&Page::Small), page != Page::Small);
            assert_eq!(next.contains(&Page::Signs), page != Page::Signs);
        }

        assert!(keys(Page::Small)
            .iter()
            .any(|(key, _)| *key == Key::Show(Page::Capital)));
    }

    /// The keys are on the screen, below the texts and above the strip at the bottom
    /// edge, and no tap can mean two of them.
    #[test]
    fn fr51_the_keys_fit_the_screen() {
        let room = area(0, 396, 360, 740 - 24 - 396);

        for page in PAGES {
            let keys = keys(page);

            for (index, (key, place)) in keys.iter().enumerate() {
                assert!(room.contains_rect(*place), "{page:?} {key:?} {place:?}");
                assert!(place.size.w >= 35 && place.size.h >= 48, "{key:?} is too small");

                for (other, elsewhere) in &keys[..index] {
                    assert!(!place.overlaps(*elsewhere), "{page:?}: {key:?} and {other:?}");
                }
            }
        }
    }

    /// A tap finds the key under it.
    #[test]
    fn fr51_a_tap_finds_the_key() {
        let found = |page, x: f64, y: f64| hit(page, (x, y).into()).map(|(key, _)| key);
        assert_eq!(found(Page::Small, 10.0, 460.0), Some(Key::Character('1')));
        assert_eq!(found(Page::Small, 350.0, 520.0), Some(Key::Character('p')));
        assert_eq!(found(Page::Capital, 350.0, 520.0), Some(Key::Character('P')));
        assert_eq!(found(Page::Small, 180.0, 690.0), Some(Key::Character(' ')));
        assert_eq!(found(Page::Small, 300.0, 420.0), Some(Key::Unlock));
        assert_eq!(found(Page::Small, 180.0, 200.0), None);
        assert_eq!(found(Page::Small, 180.0, 730.0), None);
    }
}
