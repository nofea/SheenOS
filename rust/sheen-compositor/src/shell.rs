//! The phone's own user interface: the home screen that shows when no app does (decision 25).

use std::path::Path;

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::utils::{Physical, Point, Transform};

use crate::clients::SCALE;
use crate::status;
use crate::text::Text;

/// The font, from the `liberation-sans-regular` package.
const FONT: &str = "/usr/share/fonts/ttf/LiberationSans-Regular.ttf";

/// Height of the status bar's letters in layout units.
const LETTERS: i32 = 14;

/// Distance of the status bar's texts from the sides of the screen, in layout
/// units. The panel has round corners.
const SIDE: i32 = 20;

/// Distance of the status bar's texts from the top of the screen, in layout units.
const TOP: i32 = 8;

/// A text on the screen. It is drawn again only when it changes.
#[derive(Default)]
pub struct Label {
    text: String,
    picture: Option<MemoryRenderBuffer>,
    width: i32,
}

/// The home screen.
pub struct Shell {
    /// Missing if the font couldn't be loaded. The phone then works without texts.
    text: Option<Text>,
    time: Label,
    battery: Label,
    /// Width of the screen in pixels.
    width: i32,
}

impl Label {
    /// Changes the text.
    ///
    /// # Arguments
    ///
    /// * `drawer` - Draws the letters.
    /// * `text` - The new text.
    /// * `max_width` - Pixels that it may take.
    ///
    /// # Returns
    ///
    /// True if it differs from the old one.
    fn set(&mut self, drawer: &mut Text, text: String, max_width: i32) -> bool {
        if self.text == text {
            return false;
        }

        let picture = drawer.draw(&text, (LETTERS * SCALE) as f32, max_width);
        self.width = picture.as_ref().map_or(0, |picture| picture.size.0);
        self.picture = picture.map(|picture| {
            let format = Fourcc::Argb8888;
            MemoryRenderBuffer::from_slice(&picture.pixels, format, picture.size, SCALE, Transform::Normal, None)
        });
        self.text = text;
        true
    }
}

impl Shell {
    /// Loads the font and reads the time and the battery level.
    ///
    /// # Arguments
    ///
    /// * `width` - Width of the screen in pixels.
    ///
    /// # Returns
    ///
    /// The home screen. Without a usable font it has no texts, and the log says why.
    pub fn new(width: i32) -> Self {
        let text = Text::load(Path::new(FONT))
            .map_err(|error| eprintln!("sheen-compositor: no texts, can't use {FONT}: {error}"))
            .ok();
        let mut shell = Self {
            text,
            time: Label::default(),
            battery: Label::default(),
            width,
        };
        shell.refresh();
        shell
    }

    /// Reads the time and the battery level again.
    ///
    /// # Returns
    ///
    /// True if the status bar changed.
    pub fn refresh(&mut self) -> bool {
        self.show(status::time(), status::battery())
    }

    /// Puts texts into the status bar.
    ///
    /// # Arguments
    ///
    /// * `time` - Shown on the left.
    /// * `battery` - Shown on the right.
    ///
    /// # Returns
    ///
    /// True if one of them changed.
    fn show(&mut self, time: String, battery: String) -> bool {
        let Some(drawer) = &mut self.text else {
            return false;
        };

        // Half of the screen each, so they can't overlap.
        let max_width = self.width / 2 - SIDE * SCALE;
        let time_changed = self.time.set(drawer, time, max_width);
        self.battery.set(drawer, battery, max_width) || time_changed
    }

    /// Lists the texts to draw.
    ///
    /// # Returns
    ///
    /// Each picture with its top left corner in pixels.
    pub fn labels(&self) -> Vec<(Point<i32, Physical>, &MemoryRenderBuffer)> {
        let right = self.width - SIDE * SCALE - self.battery.width;

        [(SIDE * SCALE, &self.time), (right, &self.battery)]
            .into_iter()
            .filter_map(|(x, label)| Some(((x, TOP * SCALE).into(), label.picture.as_ref()?)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes a home screen as wide as the phone's, with the font from devenv.
    fn shell() -> Shell {
        let font = std::env::var("SHEEN_TEST_FONT").expect("devenv sets SHEEN_TEST_FONT");
        Shell {
            text: Some(Text::load(Path::new(&font)).unwrap()),
            time: Label::default(),
            battery: Label::default(),
            width: 1080,
        }
    }

    /// The bar is drawn again when the time or the level changes, and only then.
    #[test]
    fn fr22_the_status_bar_follows_changes() {
        let mut shell = shell();
        assert!(shell.show("--:--".into(), "70%".into()));
        assert!(!shell.show("--:--".into(), "70%".into()));
        assert!(shell.show("12:00".into(), "70%".into()));
        assert!(shell.show("12:00".into(), "71%".into()));
    }

    /// The time is on the left and the battery level ends at the right edge's margin.
    #[test]
    fn fr22_the_status_bar_fits_the_screen() {
        let mut shell = shell();
        shell.show("23:59".into(), "100%".into());
        let labels = shell.labels();
        assert_eq!(labels[0].0.x, 60);
        assert_eq!(labels[1].0.x + shell.battery.width, 1020);
        assert!(labels[0].0.x + shell.time.width < labels[1].0.x);
    }

    /// Without a font the home screen has no texts, but works.
    #[test]
    fn nfr07_the_shell_works_without_a_font() {
        let mut shell = shell();
        shell.text = None;
        assert!(!shell.show("12:00".into(), "70%".into()));
        assert!(shell.labels().is_empty());
    }
}
