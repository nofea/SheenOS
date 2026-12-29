//! Draws the passphrase prompt.

use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::utils::{Logical, Rectangle};

use crate::clients::SCALE;
use crate::keyboard::{self, Key, Page};
use crate::prompt::Prompt;
use crate::shell::{buffer, Label, Shown};
use crate::text::{Picture, Text};

/// Height of the letters on the keys and of the texts above them, in layout units.
const KEY_LETTERS: i32 = 18;
const WORD_LETTERS: i32 = 14;
const TITLE_LETTERS: i32 = 20;

/// Where the title, the message and the dots start, from the top in layout units.
const TITLE_TOP: i32 = 110;
const MESSAGE_TOP: i32 = 160;
const TYPED_TOP: i32 = 230;

/// Space around a key's picture in layout units.
const GAP: i32 = 2;

/// Colour of the keys: blue, green, red and alpha.
const KEY_COLOR: [u8; 4] = [0x4a, 0x38, 0x2e, 0xff];

/// Opacity of the white that covers a key while a finger is on it.
const PRESSED: f32 = 0.35;

/// The prompt's pictures. They are drawn again only when they change.
#[derive(Default)]
pub struct PromptView {
    title: Label,
    message: Label,
    typed: Label,
    /// The page that is drawn, its keys, and where their top left corner goes.
    keys: Option<(Option<Page>, MemoryRenderBuffer, i32)>,
    pressed: Vec<(MemoryRenderBuffer, Rectangle<i32, Logical>)>,
}

impl PromptView {
    /// Draws what has changed.
    ///
    /// # Arguments
    ///
    /// * `prompt` - The prompt.
    /// * `text` - Draws the letters, if there is a font.
    /// * `width` - Width of the screen in pixels.
    pub fn update(&mut self, prompt: &Prompt, text: &mut Option<Text>, width: i32) {
        if !prompt.is_open() {
            // The keys take about 4 MB.
            *self = Self::default();
            return;
        }

        if let Some(drawer) = text {
            let texts = prompt.texts();
            self.title.set(drawer, texts.title.into(), TITLE_LETTERS, width);
            self.message.set(drawer, texts.message.into(), WORD_LETTERS, width);
            self.typed.set(drawer, texts.typed, KEY_LETTERS, width);
        }

        let page = prompt.page();

        if self.keys.as_ref().is_none_or(|(drawn, _, _)| *drawn != page) {
            let (picture, top) = draw_keys(page, text);
            self.keys = Some((page, buffer(&picture), top));
        }

        self.pressed = prompt
            .pressed()
            .map(|area| {
                let area = inside(area);
                let size = (area.size.w * SCALE, area.size.h * SCALE);
                (buffer(&Picture::plain(size, [0xff; 4])), area)
            })
            .collect();
    }

    /// Lists the pictures to draw.
    ///
    /// # Arguments
    ///
    /// * `width` - Width of the screen in pixels.
    ///
    /// # Returns
    ///
    /// Each picture and its place; earlier ones cover later ones.
    pub fn pictures(&self, width: i32) -> Vec<Shown<'_>> {
        let pressed = self.pressed.iter().map(|(picture, area)| Shown {
            corner: (area.loc.x * SCALE, area.loc.y * SCALE).into(),
            picture,
            opacity: PRESSED,
        });
        let texts = [
            (&self.title, TITLE_TOP),
            (&self.message, MESSAGE_TOP),
            (&self.typed, TYPED_TOP),
        ]
        .into_iter()
        .filter_map(|(label, top)| label.centred(width / 2, top * SCALE));
        let keys = self.keys.iter().map(|(_, picture, top)| Shown {
            corner: (0, top * SCALE).into(),
            picture,
            opacity: 1.0,
        });

        pressed.chain(texts).chain(keys).collect()
    }
}

/// Leaves the space between the keys out of a key's area.
///
/// # Arguments
///
/// * `area` - The area where the key can be tapped.
///
/// # Returns
///
/// The area of its picture.
fn inside(area: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    let (corner, size) = (area.loc, area.size);
    Rectangle::new(
        (corner.x + GAP, corner.y + GAP).into(),
        (size.w - 2 * GAP, size.h - 2 * GAP).into(),
    )
}

/// Draws all keys of a page into one picture.
///
/// # Arguments
///
/// * `page` - The page, or nothing for only the button that closes the prompt.
/// * `text` - Draws the letters, if there is a font.
///
/// # Returns
///
/// The picture and its top edge in layout units.
fn draw_keys(page: Option<Page>, text: &mut Option<Text>) -> (Picture, i32) {
    let mut keys = keyboard::keys(page.unwrap_or(Page::Small));

    if page.is_none() {
        keys.retain(|(key, _)| *key == Key::Later);
    }

    let edge = |limit: fn(i32, i32) -> i32, value: fn(&Rectangle<i32, Logical>) -> i32| {
        keys.iter().map(|(_, area)| value(area)).reduce(limit).unwrap_or(0)
    };
    let top = edge(i32::min, |area| area.loc.y);
    let bottom = edge(i32::max, |area| area.loc.y + area.size.h);
    let right = edge(i32::max, |area| area.loc.x + area.size.w);
    let mut picture = Picture::plain((right * SCALE, (bottom - top) * SCALE), [0; 4]);

    for (key, area) in keys {
        let area = inside(area);
        let (width, height) = (area.size.w * SCALE, area.size.h * SCALE);
        let mut face = Picture::plain((width, height), KEY_COLOR);
        let (label, letters) = label(key, page);
        let drawn = text
            .as_mut()
            .and_then(|text| text.draw(&label, (letters * SCALE) as f32, width));

        if let Some(drawn) = drawn {
            face.put(&drawn, ((width - drawn.size.0) / 2, (height - drawn.size.1) / 2));
        }

        picture.put(&face, (area.loc.x * SCALE, (area.loc.y - top) * SCALE));
    }

    (picture, top)
}

/// Says what is written on a key.
///
/// # Arguments
///
/// * `key` - The key.
/// * `page` - The page it is on, or nothing if there is no passphrase to type.
///
/// # Returns
///
/// The text, and the height of its letters in layout units.
fn label(key: Key, page: Option<Page>) -> (String, i32) {
    let word = match key {
        Key::Character(' ') => "space",
        Key::Character(character) => return (character.into(), KEY_LETTERS),
        Key::Delete => "delete",
        Key::Show(Page::Capital) => "ABC",
        Key::Show(Page::Small) => "abc",
        Key::Show(Page::Signs) => "?#&",
        Key::Unlock => "Unlock",
        Key::Later if page.is_none() => "Close",
        Key::Later => "Later",
    };
    (word.into(), WORD_LETTERS)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use sheen_data::State;

    use super::*;

    /// Loads the font from devenv.
    fn font() -> Option<Text> {
        let font = std::env::var("SHEEN_TEST_FONT").expect("devenv sets SHEEN_TEST_FONT");
        Some(Text::load(Path::new(&font)).unwrap())
    }

    /// Every key shows what it types: the font has all the characters.
    #[test]
    fn fr51_every_key_has_a_readable_label() {
        let mut text = font();

        for page in [Page::Small, Page::Capital, Page::Signs] {
            for (key, area) in keyboard::keys(page) {
                let (label, letters) = label(key, Some(page));
                let width = inside(area).size.w * SCALE;
                let drawn = text.as_mut().unwrap().draw(&label, (letters * SCALE) as f32, 10_000);
                let drawn = drawn.unwrap_or_else(|| panic!("nothing is written on {key:?}"));
                assert!(drawn.size.0 <= width, "the label of {key:?} is too wide");
            }
        }
    }

    /// The keys are drawn where they can be tapped.
    #[test]
    fn fr51_the_keys_are_drawn_in_their_place() {
        let (picture, top) = draw_keys(Some(Page::Small), &mut font());
        assert_eq!(picture.size.0, 360 * SCALE);

        for (key, area) in keyboard::keys(Page::Small) {
            let pixel = |x: i32, y: i32| {
                let start = (((y - top) * SCALE * picture.size.0 + x * SCALE) * 4) as usize;
                picture.pixels[start..start + 4].to_vec()
            };
            let (left, upper) = (area.loc.x, area.loc.y);
            assert_eq!(pixel(left, upper), [0; 4], "{key:?} has no space around it");
            assert_eq!(pixel(left + GAP, upper + GAP), KEY_COLOR, "{key:?}");
        }
    }

    /// The picture follows the prompt, and is gone when the prompt is closed.
    #[test]
    fn fr51_the_prompt_is_drawn_while_it_is_open() {
        let (mut prompt, mut view, mut text) = (Prompt::new(), PromptView::default(), font());
        view.update(&prompt, &mut text, 1080);
        assert!(view.pictures(1080).is_empty());

        prompt.learn(Some(State::Locked));
        view.update(&prompt, &mut text, 1080);
        // The title and the keys. Nothing is typed, and there is no message.
        assert_eq!(view.pictures(1080).len(), 2);

        prompt.learn(Some(State::Open));
        view.update(&prompt, &mut text, 1080);
        assert!(view.pictures(1080).is_empty());
    }

    /// Without a partition to unlock there is one button and no keyboard.
    #[test]
    fn fr51_a_notice_has_only_one_button() {
        let (picture, _) = draw_keys(None, &mut font());
        assert_eq!(picture.size, (180 * SCALE, 48 * SCALE));
        assert_eq!(label(Key::Later, None).0, "Close");
    }
}
