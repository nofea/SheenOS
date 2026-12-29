//! The phone's own user interface: the home screen that shows when no app does (decision 25).

use std::path::Path;

use sheen_service_spec::{load_dir, parse_app, AppSpec, APPS_DIR};
use smithay::backend::allocator::Fourcc;
use smithay::backend::input::TouchSlot;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::utils::{Logical, Physical, Point, Rectangle, Transform};

use crate::clients::SCALE;
use crate::grid;
use crate::input::Touch;
use crate::prompt::Prompt;
use crate::prompt_view::PromptView;
use crate::status;
use crate::text::{Picture, Text};

/// The font, from the `liberation-sans-regular` package.
const FONT: &str = "/usr/share/fonts/ttf/LiberationSans-Regular.ttf";

/// Height of the status bar's letters in layout units.
const LETTERS: i32 = 14;

/// Distance of the status bar's texts from the sides of the screen, in layout
/// units. The panel has round corners.
const SIDE: i32 = 20;

/// Distance of the status bar's texts from the top of the screen, in layout units.
const TOP: i32 = 8;

/// Left edge, top, width and height of the place in the status bar that opens the
/// passphrase prompt, in layout units. It is larger than its text, to be easy to hit.
const OFFER: [i32; 4] = [120, 0, 120, 44];

/// Height of the letters of an app's name in layout units.
const NAME_LETTERS: i32 = 12;

/// Widest name in layout units, so that names next to each other stay apart.
const NAME_WIDTH: i32 = 76;

/// Space between a tile and the name below it in layout units.
const NAME_GAP: i32 = 6;

/// Height of the letter on a tile in layout units.
const TILE_LETTER: i32 = 28;

/// Colour of the tiles: blue, green, red and alpha.
const TILE_COLOR: [u8; 4] = [0x8a, 0x5c, 0x3a, 0xff];

/// Opacity of a tile while a finger is on it.
const PRESSED: f32 = 0.5;

/// A text on the screen. It is drawn again only when it changes.
#[derive(Default)]
pub struct Label {
    text: String,
    picture: Option<MemoryRenderBuffer>,
    width: i32,
}

/// An app on the home screen.
struct App {
    id: String,
    /// Missing without a font.
    name: Option<(MemoryRenderBuffer, i32)>,
    tile: MemoryRenderBuffer,
}

/// A picture and where it goes.
pub struct Shown<'a> {
    /// Top left corner in pixels.
    pub corner: Point<i32, Physical>,
    pub picture: &'a MemoryRenderBuffer,
    /// From 0, invisible, to 1.
    pub opacity: f32,
}

/// What a finger did on the home screen. Either way, it looks different afterwards.
#[derive(Debug, PartialEq, Eq)]
pub enum Tap {
    /// An app was pressed or let go of.
    Changed,
    /// The app with this ID was tapped.
    Opened(String),
    /// The status bar's offer to unlock the data was tapped.
    Prompt,
}

/// The home screen.
pub struct Shell {
    /// Missing if the font couldn't be loaded. The phone then works without texts.
    text: Option<Text>,
    time: Label,
    battery: Label,
    /// Says that the data isn't open, in the middle of the status bar.
    offer: Label,
    /// The passphrase prompt. Call `prompt_changed` after changing it.
    pub prompt: Prompt,
    prompt_view: PromptView,
    apps: Vec<App>,
    /// The finger that presses an app, and the app's place.
    pressed: Option<(TouchSlot, usize)>,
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
    /// * `letters` - Height of the letters in layout units.
    /// * `max_width` - Pixels that it may take.
    ///
    /// # Returns
    ///
    /// True if it differs from the old one.
    pub fn set(&mut self, drawer: &mut Text, text: String, letters: i32, max_width: i32) -> bool {
        if self.text == text {
            return false;
        }

        let picture = drawer.draw(&text, (letters * SCALE) as f32, max_width);
        self.width = picture.as_ref().map_or(0, |picture| picture.size.0);
        self.picture = picture.as_ref().map(buffer);
        self.text = text;
        true
    }

    /// Places the text.
    ///
    /// # Arguments
    ///
    /// * `middle` - Pixels from the left to the middle of the text.
    /// * `top` - Pixels from the top.
    ///
    /// # Returns
    ///
    /// The picture and its place, or nothing if the text is empty.
    pub fn centred(&self, middle: i32, top: i32) -> Option<Shown<'_>> {
        Some(Shown {
            corner: (middle - self.width / 2, top).into(),
            picture: self.picture.as_ref()?,
            opacity: 1.0,
        })
    }
}

impl Shell {
    /// Loads the font and reads the time and the battery level.
    ///
    /// # Arguments
    ///
    /// * `width` - Width of the screen in pixels.
    /// * `apps` - The apps to show.
    ///
    /// # Returns
    ///
    /// The home screen. Without a usable font it has no texts, and the log says why.
    pub fn new(width: i32, apps: Vec<AppSpec>) -> Self {
        let mut text = Text::load(Path::new(FONT))
            .map_err(|error| eprintln!("sheen-compositor: no texts, can't use {FONT}: {error}"))
            .ok();
        let apps = apps.into_iter().map(|app| App::new(app, &mut text)).collect();
        let mut shell = Self {
            text,
            time: Label::default(),
            battery: Label::default(),
            offer: Label::default(),
            prompt: Prompt::new(),
            prompt_view: PromptView::default(),
            apps,
            pressed: None,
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

        // A third of the screen each, so they can't overlap.
        let max_width = self.width / 3 - SIDE * SCALE;
        let time_changed = self.time.set(drawer, time, LETTERS, max_width);
        self.battery.set(drawer, battery, LETTERS, max_width) || time_changed
    }

    /// Draws the prompt, and what the status bar says about it, as they are now.
    pub fn prompt_changed(&mut self) {
        self.prompt_view.update(&self.prompt, &mut self.text, self.width);

        if let Some(drawer) = &mut self.text {
            let max_width = OFFER[2] * SCALE;
            self.offer.set(drawer, self.prompt.offer().into(), LETTERS, max_width);
        }
    }

    /// Handles a touch.
    ///
    /// # Arguments
    ///
    /// * `touch` - What a finger did.
    /// * `at_home` - Whether the home screen is shown.
    ///
    /// # Returns
    ///
    /// What it meant, or nothing if the home screen looks as before.
    pub fn touched(&mut self, touch: Touch, at_home: bool) -> Option<Tap> {
        match (touch, self.pressed) {
            // A second finger is ignored; the first one decides.
            (Touch::Down { at, .. }, None) if at_home && self.is_offer(at) => Some(Tap::Prompt),
            // The prompt has to come before the first app (FR-51).
            (Touch::Down { slot, at, .. }, None) if at_home && self.prompt.is_ready() => {
                self.pressed = Some((slot, grid::hit(at, self.apps.len())?));
                Some(Tap::Changed)
            }
            (Touch::Moved { slot, at, .. }, Some((finger, app))) if slot == finger => {
                if grid::hit(at, self.apps.len()) == Some(app) {
                    return None;
                }

                self.pressed = None;
                Some(Tap::Changed)
            }
            (Touch::Up { slot, .. }, Some((finger, app))) if slot == finger => {
                self.pressed = None;

                // An app may have opened its window under the finger.
                if at_home {
                    Some(Tap::Opened(self.apps[app].id.clone()))
                } else {
                    Some(Tap::Changed)
                }
            }
            (Touch::Cancelled, Some(_)) => {
                self.release_finger();
                Some(Tap::Changed)
            }
            _ => None,
        }
    }

    /// Checks whether a finger is on the status bar's offer to unlock the data.
    ///
    /// # Arguments
    ///
    /// * `at` - Where the finger is.
    ///
    /// # Returns
    ///
    /// True if there is an offer and the finger is on it.
    fn is_offer(&self, at: Point<f64, Logical>) -> bool {
        let [x, y, width, height] = OFFER.map(f64::from);
        let area = Rectangle::<f64, Logical>::new((x, y).into(), (width, height).into());
        !self.prompt.offer().is_empty() && area.contains(at)
    }

    /// Forgets the finger that presses an app, without opening it.
    pub fn release_finger(&mut self) {
        self.pressed = None;
    }

    /// Lists the pictures to draw: the status bar, and the prompt or the apps.
    ///
    /// # Returns
    ///
    /// Each picture and its place.
    pub fn pictures(&self) -> Vec<Shown<'_>> {
        let right = self.width - SIDE * SCALE - self.battery.width;
        let mut pictures: Vec<Shown> = [(SIDE * SCALE, &self.time), (right, &self.battery)]
            .into_iter()
            .filter_map(|(x, label)| {
                Some(Shown {
                    corner: (x, TOP * SCALE).into(),
                    picture: label.picture.as_ref()?,
                    opacity: 1.0,
                })
            })
            .collect();

        if self.prompt.is_open() {
            pictures.extend(self.prompt_view.pictures(self.width));
            return pictures;
        }

        pictures.extend(self.offer.centred(self.width / 2, TOP * SCALE));

        for (index, app) in self.apps.iter().enumerate() {
            let cell = grid::cell(index);
            let middle = (2 * cell.loc.x + cell.size.w) * SCALE / 2;
            let is_pressed = self.pressed.is_some_and(|(_, pressed)| pressed == index);

            pictures.push(Shown {
                corner: (middle - grid::TILE * SCALE / 2, cell.loc.y * SCALE).into(),
                picture: &app.tile,
                opacity: if is_pressed { PRESSED } else { 1.0 },
            });

            if let Some((picture, width)) = &app.name {
                pictures.push(Shown {
                    corner: (middle - width / 2, (cell.loc.y + grid::TILE + NAME_GAP) * SCALE).into(),
                    picture,
                    opacity: 1.0,
                });
            }
        }

        pictures
    }
}

impl App {
    /// Draws an app's name and tile.
    ///
    /// # Arguments
    ///
    /// * `app` - The app.
    /// * `text` - Draws the letters, if there is a font.
    ///
    /// # Returns
    ///
    /// The app, ready to show. Its tile has the first letter of its name until apps
    /// get real icons.
    fn new(app: AppSpec, text: &mut Option<Text>) -> Self {
        let mut draw = |letters: &str, size: i32, width: i32| {
            let drawer = text.as_mut()?;
            drawer.draw(letters, (size * SCALE) as f32, width * SCALE)
        };
        let name = draw(&app.name, NAME_LETTERS, NAME_WIDTH);
        let first: String = app.name.trim_start().chars().take(1).collect();
        let letter = draw(&first.to_uppercase(), TILE_LETTER, grid::TILE);

        Self {
            id: app.id,
            name: name.map(|name| (buffer(&name), name.size.0)),
            tile: buffer(&tile(letter.as_ref())),
        }
    }
}

/// Draws a tile.
///
/// # Arguments
///
/// * `letter` - A letter to put in its middle. It must not be larger than the tile.
///
/// # Returns
///
/// The tile.
fn tile(letter: Option<&Picture>) -> Picture {
    let side = grid::TILE * SCALE;
    let mut tile = Picture::plain((side, side), TILE_COLOR);

    if let Some(letter) = letter {
        tile.put(letter, ((side - letter.size.0) / 2, (side - letter.size.1) / 2));
    }

    tile
}

/// Prepares a picture for the renderer.
///
/// # Arguments
///
/// * `picture` - The picture.
///
/// # Returns
///
/// A copy that the GPU loads when it is first drawn.
pub fn buffer(picture: &Picture) -> MemoryRenderBuffer {
    MemoryRenderBuffer::from_slice(
        &picture.pixels,
        Fourcc::Argb8888,
        picture.size,
        SCALE,
        Transform::Normal,
        None,
    )
}

/// Reads which apps there are (decision 36).
///
/// # Returns
///
/// The apps that fit on the home screen, by ID. The log names every problem; none
/// of them keeps the screen off.
pub fn installed_apps() -> Vec<AppSpec> {
    let loaded = match load_dir(Path::new(APPS_DIR), parse_app) {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("sheen-compositor: no apps: {APPS_DIR}: {error}");
            return Vec::new();
        }
    };

    for problem in &loaded.problems {
        eprintln!("sheen-compositor: skipped {problem}");
    }

    let mut apps = loaded.specs;

    if apps.len() > grid::CAPACITY {
        eprintln!(
            "sheen-compositor: {} apps, only the first {} fit",
            apps.len(),
            grid::CAPACITY
        );
        apps.truncate(grid::CAPACITY);
    }

    apps
}

#[cfg(test)]
mod tests {
    use sheen_data::State;

    use super::*;

    /// Makes a home screen as wide as the phone's, with two apps and the font from devenv.
    fn shell() -> Shell {
        let font = std::env::var("SHEEN_TEST_FONT").expect("devenv sets SHEEN_TEST_FONT");
        let mut text = Some(Text::load(Path::new(&font)).unwrap());
        let apps = [("one", "First"), ("two", "A name that is far too long")]
            .map(|(id, name)| parse_app(id, &format!("name = {name:?}\nexec = [\"/bin/true\"]")).unwrap())
            .map(|app| App::new(app, &mut text));
        let mut prompt = Prompt::new();
        prompt.learn(Some(State::Open));
        Shell {
            text,
            time: Label::default(),
            battery: Label::default(),
            offer: Label::default(),
            prompt,
            prompt_view: PromptView::default(),
            apps: apps.into(),
            pressed: None,
            width: 1080,
        }
    }

    /// Puts the first finger somewhere.
    fn down(x: f64, y: f64) -> Touch {
        let (slot, at) = (Some(0).into(), (x, y).into());
        Touch::Down { slot, at, time: 1 }
    }

    /// Moves the first finger.
    fn moved(x: f64, y: f64) -> Touch {
        let (slot, at) = (Some(0).into(), (x, y).into());
        Touch::Moved { slot, at, time: 2 }
    }

    /// Lifts a finger.
    fn up(finger: u32) -> Touch {
        let slot = Some(finger).into();
        Touch::Up { slot, time: 3 }
    }

    /// Tapping an app opens it, and it looks pressed until then.
    #[test]
    fn fr22_a_tap_opens_the_app() {
        let mut shell = shell();
        assert_eq!(shell.touched(down(140.0, 80.0), true), Some(Tap::Changed));
        assert_eq!(shell.pictures()[2].opacity, PRESSED);
        assert_eq!(shell.touched(moved(145.0, 85.0), true), None);
        assert_eq!(shell.touched(up(1), true), None);
        assert_eq!(shell.touched(up(0), true), Some(Tap::Opened("two".into())));
        assert!(shell.pictures().iter().all(|shown| shown.opacity == 1.0));
        assert_eq!(shell.touched(up(0), true), None);
    }

    /// Nothing opens when the finger slides away, is lost, or belongs to an app that
    /// is open or has just appeared.
    #[test]
    fn fr22_other_touches_open_nothing() {
        let mut shell = shell();
        shell.touched(down(60.0, 80.0), true);
        assert_eq!(shell.touched(moved(60.0, 400.0), true), Some(Tap::Changed));
        assert_eq!(shell.touched(moved(60.0, 80.0), true), None);
        assert_eq!(shell.touched(up(0), true), None);

        shell.touched(down(60.0, 80.0), true);
        assert_eq!(shell.touched(Touch::Cancelled, true), Some(Tap::Changed));
        assert_eq!(shell.touched(up(0), true), None);

        assert_eq!(shell.touched(down(60.0, 400.0), true), None);
        assert_eq!(shell.touched(down(60.0, 80.0), false), None);
        assert_eq!(shell.touched(up(0), true), None);

        shell.touched(down(60.0, 80.0), true);
        assert_eq!(shell.touched(up(0), false), Some(Tap::Changed));
    }

    /// Names stay inside their app's area, centred below the tile.
    #[test]
    fn fr22_names_do_not_overlap() {
        let shell = shell();

        for (index, app) in shell.apps.iter().enumerate() {
            let width = app.name.as_ref().unwrap().1;
            assert!(width > 0 && width <= grid::cell(index).size.w * SCALE);
        }

        // Tile and name of the first app, whose area is 80 units wide and starts at 20.
        let corners: Vec<_> = shell.pictures().iter().map(|shown| shown.corner).collect();
        let width = shell.apps[0].name.as_ref().unwrap().1;
        assert_eq!(corners[0], (180 - 84, 168).into());
        assert_eq!(corners[1], (180 - width / 2, 168 + 62 * 3).into());
    }

    /// A tile is opaque and shows its letter in white.
    #[test]
    fn fr22_a_tile_has_a_letter() {
        let font = std::env::var("SHEEN_TEST_FONT").unwrap();
        let mut text = Text::load(Path::new(&font)).unwrap();
        let letter = text.draw("W", (TILE_LETTER * SCALE) as f32, grid::TILE * SCALE);
        let tile = tile(letter.as_ref());
        assert!(tile.pixels.chunks(4).all(|pixel| pixel[3] == 255));
        assert!(tile.pixels.chunks(4).any(|pixel| pixel == [255; 4]));
        assert_eq!(tile.pixels[..4], TILE_COLOR);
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
        let pictures = shell.pictures();
        assert_eq!(pictures[0].corner.x, 60);
        assert_eq!(pictures[1].corner.x + shell.battery.width, 1020);
        assert!(pictures[0].corner.x + shell.time.width < pictures[1].corner.x);
    }

    /// Until it is known whether there is something to unlock, no app opens, because the
    /// prompt comes first.
    #[test]
    fn fr51_no_app_opens_before_the_prompt() {
        let mut shell = shell();
        shell.prompt = Prompt::new();
        assert_eq!(shell.touched(down(60.0, 80.0), true), None);
        assert_eq!(shell.touched(up(0), true), None);
    }

    /// The prompt takes the place of the apps. Once it is closed, the status bar offers it.
    #[test]
    fn fr51_the_status_bar_brings_the_prompt_back() {
        let mut shell = shell();
        shell.show("12:00".into(), "70%".into());
        let with_apps = shell.pictures().len();
        assert_eq!(shell.touched(down(180.0, 20.0), true), None);

        shell.prompt = Prompt::new();
        shell.prompt.learn(Some(State::Locked));
        shell.prompt_changed();
        // Time, battery, title and keys.
        assert_eq!(shell.pictures().len(), 4);

        shell.prompt.touched(down(50.0, 420.0));
        shell.prompt_changed();
        assert!(!shell.prompt.is_open());
        assert_eq!(shell.pictures().len(), with_apps + 1);
        assert_eq!(shell.touched(down(180.0, 20.0), false), None);
        assert_eq!(shell.touched(down(180.0, 20.0), true), Some(Tap::Prompt));
    }

    /// Without a font the home screen has no texts, but apps still have tiles.
    #[test]
    fn nfr07_the_shell_works_without_a_font() {
        let mut shell = shell();
        let app = parse_app("one", "name = \"First\"\nexec = [\"/bin/true\"]").unwrap();
        shell.text = None;
        shell.apps = vec![App::new(app, &mut None)];
        assert!(!shell.show("12:00".into(), "70%".into()));
        assert_eq!(shell.pictures().len(), 1);
    }
}
