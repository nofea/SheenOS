//! Turns short texts into pictures, with the one font that SheenOS ships (decision 35).

use std::error::Error;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use parley::fontique::{Blob, Collection, CollectionOptions, SourceCache};
use parley::{FontContext, FontFamilyName, Layout, LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty};
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Format, Vector};
use swash::FontRef;

/// Longest text that is drawn. App names come from outside the compositor, and the
/// work grows with their length.
const MAX_CHARS: usize = 64;

/// Largest font file that is read. Liberation Sans has 0.4 MB.
const MAX_FONT_BYTES: u64 = 8 * 1024 * 1024;

/// Line height as a share of the letter size, with room for accents and descenders.
const LINE_HEIGHT: f32 = 1.3;

/// Draws texts with one font. It never looks for others on the system.
pub struct Text {
    fonts: FontContext,
    family: String,
    layouts: LayoutContext<()>,
    glyphs: ScaleContext,
}

/// A drawn text: white letters on nothing.
#[derive(Debug)]
pub struct Picture {
    /// Four bytes per pixel: blue, green, red and alpha, with the colours already
    /// multiplied by alpha, as the renderer expects.
    pub pixels: Vec<u8>,
    /// Width and height in pixels.
    pub size: (i32, i32),
}

impl Text {
    /// Loads the font.
    ///
    /// # Arguments
    ///
    /// * `path` - A TrueType file.
    ///
    /// # Returns
    ///
    /// The text drawer.
    ///
    /// # Errors
    ///
    /// If the file can't be read, isn't a font or is too damaged to draw a digit.
    pub fn load(path: &Path) -> Result<Self, Box<dyn Error>> {
        let mut data = Vec::new();
        File::open(path)?.take(MAX_FONT_BYTES + 1).read_to_end(&mut data)?;

        if data.len() as u64 > MAX_FONT_BYTES {
            return Err("the font file is too large".into());
        }

        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        let families = collection.register_fonts(Blob::from(data), None);
        let (family, _) = families.first().ok_or("not a usable font file")?;
        let family = collection
            .family_name(*family)
            .ok_or("the font has no name")?
            .to_owned();
        let mut text = Self {
            family,
            fonts: FontContext {
                collection,
                source_cache: SourceCache::default(),
            },
            layouts: LayoutContext::new(),
            glyphs: ScaleContext::new(),
        };
        text.draw("0", 16.0, 100).ok_or("the font is damaged")?;

        Ok(text)
    }

    /// Draws one line of text.
    ///
    /// # Arguments
    ///
    /// * `text` - What to draw. Only the first [`MAX_CHARS`] characters count, and
    ///   control characters such as line breaks become spaces.
    /// * `size` - Height of the letters in pixels.
    /// * `max_width` - Width in pixels that the text may take. Longer text ends in an ellipsis.
    ///
    /// # Returns
    ///
    /// The picture, or nothing if there is nothing to see.
    pub fn draw(&mut self, text: &str, size: f32, max_width: i32) -> Option<Picture> {
        let mut text = clean(text);
        let mut layout = self.lay_out(&text, size);

        // The library can't shorten a text itself.
        while layout.width() > max_width as f32 && text.pop().is_some() {
            layout = self.lay_out(&format!("{}…", text.trim_end()), size);
        }

        let width = (layout.width().ceil() as i32).min(max_width);
        let height = (size * LINE_HEIGHT).ceil() as i32;

        if width <= 0 || height <= 0 {
            return None;
        }

        let mut picture = Picture {
            pixels: vec![0; (width * height * 4) as usize],
            size: (width, height),
        };

        for item in layout.lines().flat_map(|line| line.items()) {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };

            let font = run.run().font();
            let font = FontRef::from_index(font.data.as_ref(), font.index as usize)?;
            let mut scaler = self.glyphs.builder(font).size(size).build();

            for glyph in run.positioned_glyphs() {
                let Ok(id) = u16::try_from(glyph.id) else {
                    continue;
                };

                let image = Render::new(&[Source::Outline])
                    .format(Format::Alpha)
                    .offset(Vector::new(glyph.x.fract(), 0.0))
                    .render(&mut scaler, id);

                if let Some(image) = image {
                    let left = glyph.x.trunc() as i32 + image.placement.left;
                    let top = glyph.y.round() as i32 - image.placement.top;
                    picture.stamp(&image.data, image.placement.width, (left, top));
                }
            }
        }

        // A font whose letters are all missing would otherwise look like success.
        picture.pixels.iter().any(|&byte| byte > 0).then_some(picture)
    }

    /// Finds the place of each letter of a line.
    ///
    /// # Arguments
    ///
    /// * `text` - The line, already made safe by [`clean`].
    /// * `size` - Height of the letters in pixels.
    ///
    /// # Returns
    ///
    /// The line with its glyphs.
    fn lay_out(&mut self, text: &str, size: f32) -> Layout<()> {
        let mut builder = self.layouts.ranged_builder(&mut self.fonts, text, 1.0, true);
        builder.push_default(StyleProperty::FontSize(size));
        builder.push_default(LineHeight::FontSizeRelative(LINE_HEIGHT));
        builder.push_default(FontFamilyName::named(&self.family));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        layout
    }
}

impl Picture {
    /// Makes a picture of one colour.
    ///
    /// # Arguments
    ///
    /// * `size` - Width and height in pixels.
    /// * `color` - Blue, green, red and alpha.
    ///
    /// # Returns
    ///
    /// The picture.
    pub fn plain(size: (i32, i32), color: [u8; 4]) -> Self {
        Self {
            pixels: color.repeat((size.0 * size.1) as usize),
            size,
        }
    }

    /// Puts another picture on top of this one.
    ///
    /// # Arguments
    ///
    /// * `other` - The other picture.
    /// * `corner` - Where its top left corner goes. It must not reach over the edges.
    pub fn put(&mut self, other: &Picture, corner: (i32, i32)) {
        for (index, source) in other.pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (
                corner.0 + index as i32 % other.size.0,
                corner.1 + index as i32 / other.size.0,
            );
            let start = ((y * self.size.0 + x) * 4) as usize;
            let covered = 255 - u32::from(source[3]);

            for (below, above) in self.pixels[start..start + 4].iter_mut().zip(source) {
                *below = above + (u32::from(*below) * covered / 255) as u8;
            }
        }
    }

    /// Adds a letter in white.
    ///
    /// # Arguments
    ///
    /// * `alpha` - How much of each pixel the letter covers, row by row.
    /// * `width` - Pixels in a row of `alpha`.
    /// * `corner` - Where its top left corner goes. Parts outside the picture are left out,
    ///   because letters may reach a little over the edges.
    fn stamp(&mut self, alpha: &[u8], width: u32, corner: (i32, i32)) {
        for (index, &alpha) in alpha.iter().enumerate() {
            let x = corner.0 + (index % width as usize) as i32;
            let y = corner.1 + (index / width as usize) as i32;

            if (0..self.size.0).contains(&x) && (0..self.size.1).contains(&y) {
                let start = ((y * self.size.0 + x) * 4) as usize;
                let alpha = alpha.max(self.pixels[start]);
                self.pixels[start..start + 4].fill(alpha);
            }
        }
    }
}

/// Makes a text safe to draw on one line.
///
/// # Arguments
///
/// * `text` - Any text.
///
/// # Returns
///
/// At most [`MAX_CHARS`] characters, none of them a control character.
fn clean(text: &str) -> String {
    text.chars()
        .take(MAX_CHARS)
        .map(|character| if character.is_control() { ' ' } else { character })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Loads the font that the image ships; devenv.nix says where it is on the PC.
    fn text() -> Text {
        Text::load(Path::new(&font_path())).unwrap()
    }

    /// Finds the font on the PC.
    fn font_path() -> String {
        std::env::var("SHEEN_TEST_FONT").expect("devenv sets SHEEN_TEST_FONT")
    }

    /// Letters are visible, and a longer text is wider.
    #[test]
    fn fr22_text_is_drawn() {
        let mut text = text();
        let short = text.draw("9:41", 42.0, 1080).unwrap();
        let long = text.draw("19:41", 42.0, 1080).unwrap();
        assert!(short.pixels.contains(&255));
        assert!(long.size.0 > short.size.0);
        assert_eq!(short.pixels.len(), (short.size.0 * short.size.1 * 4) as usize);
    }

    /// A text that is too long is cut and ends in an ellipsis, inside the allowed width.
    #[test]
    fn fr22_long_text_is_shortened() {
        let mut text = text();
        let whole = text.draw("Calculator", 36.0, 1080).unwrap();
        let fits = text.draw("Calculator", 36.0, whole.size.0).unwrap();
        assert!(fits.pixels == whole.pixels);
        let cut = text.draw("Calculator", 36.0, 120).unwrap();
        let longest = ["Calculat…", "Calcula…", "Calcul…", "Calcu…", "Calc…", "Cal…"]
            .into_iter()
            .filter_map(|short| text.draw(short, 36.0, 1080))
            .find(|short| short.size.0 <= 120)
            .unwrap();
        assert!(cut.size.0 <= 120);
        assert!(cut.pixels == longest.pixels);
    }

    /// Nothing that an app list contains breaks the drawing or makes it wider than allowed.
    #[test]
    fn t11_strange_names_are_safe() {
        let mut text = text();
        let long = "W".repeat(100_000);
        let names = [
            &long,
            "a\nb\r\n\0\u{1b}[2J",
            "\u{202e}abc",
            "שלום عربي हिन्दी 📱",
            "e\u{301}\u{301}\u{301}",
            "\u{ffff}",
        ];

        for name in names {
            if let Some(picture) = text.draw(name, 36.0, 240) {
                assert!(picture.size.0 <= 240 && picture.size.1 <= 48, "{:?}", picture.size);
            }
        }

        assert!(text.draw("", 36.0, 240).is_none());
        assert!(text.draw("abc", 36.0, 0).is_none());
        assert_eq!(clean(&long).len(), MAX_CHARS);
        assert_eq!(clean("a\nb"), "a b");
    }

    /// A missing or damaged font is an error to report, not a crash.
    #[test]
    fn nfr07_a_bad_font_is_an_error() {
        let whole = std::fs::read(font_path()).unwrap();
        let bad = std::env::temp_dir().join(format!("sheen-bad-font-{}", std::process::id()));
        assert!(Text::load(&bad).is_err());

        for contents in [&b""[..], b"not a font", &whole[..1000]] {
            std::fs::write(&bad, contents).unwrap();
            assert!(Text::load(&bad).is_err(), "{} bytes", contents.len());
        }

        // Half a font still has its tables, so it may load; then drawing must work too.
        std::fs::write(&bad, &whole[..whole.len() / 2]).unwrap();

        if let Ok(mut text) = Text::load(&bad) {
            text.draw("SheenOS 12:34", 42.0, 1080);
        }

        std::fs::remove_file(&bad).unwrap();
    }
}
