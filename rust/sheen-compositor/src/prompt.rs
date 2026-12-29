//! The passphrase prompt (decision 44, T19). While it is open, apps are covered and get
//! no input. It opens by itself when there is a partition to unlock, and otherwise only
//! from the status bar.

use std::io;

use sheen_data::{Answer, Passphrase, PassphraseError, State};
use smithay::backend::input::TouchSlot;
use smithay::utils::{Logical, Rectangle};

use crate::input::Touch;
use crate::keyboard::{self, Key, Page};

/// Most dots that are shown for typed characters. Their number stands next to them.
const MAX_DOTS: usize = 20;

/// What a touch led to.
pub enum Action {
    /// The prompt looks as before.
    Nothing,
    /// It has to be drawn again, or was closed.
    Changed,
    /// This passphrase has to be tried. `answered` takes the result.
    Try(Passphrase),
}

/// The prompt.
pub struct Prompt {
    /// What the `data` service has reported last. Nothing right after the start.
    state: Option<State>,
    open: bool,
    typed: Passphrase,
    page: Page,
    /// Set while the service tries a passphrase. The keys do nothing then.
    trying: bool,
    /// What came of the last passphrase.
    result: &'static str,
    /// The fingers on the keys, and where to show it.
    pressed: Vec<(TouchSlot, Rectangle<i32, Logical>)>,
}

/// The texts of the prompt, from top to bottom.
#[derive(Debug, PartialEq, Eq)]
pub struct Texts {
    pub title: &'static str,
    pub message: &'static str,
    /// Stands for the typed characters, never shows them.
    pub typed: String,
}

impl Prompt {
    /// Creates a closed prompt that knows nothing yet.
    ///
    /// # Returns
    ///
    /// The prompt.
    pub fn new() -> Self {
        Self {
            state: None,
            open: false,
            typed: Passphrase::new(),
            page: Page::Small,
            trying: false,
            result: "",
            pressed: Vec::new(),
        }
    }

    /// Takes in what the `data` service reports, and opens or closes the prompt.
    ///
    /// It opens at the start, and when the partition has just been set up. A service that
    /// reports the same again doesn't bring back a prompt that was closed.
    ///
    /// # Arguments
    ///
    /// * `state` - The state, or nothing if there is none to read.
    ///
    /// # Returns
    ///
    /// True if something changed.
    pub fn learn(&mut self, state: Option<State>) -> bool {
        let Some(state) = state.filter(|state| self.state != Some(*state)) else {
            return false;
        };

        let is_first = self.state.replace(state).is_none();

        match state {
            State::Open | State::Ram => self.close(),
            State::Locked => self.open(),
            State::NotSetUp | State::Failed if is_first => self.open(),
            State::NotSetUp | State::Failed => {}
        }

        true
    }

    /// Tells whether the service has reported anything. Until then no app may be opened,
    /// because the prompt has to come first.
    ///
    /// # Returns
    ///
    /// True once a state is known.
    pub fn is_ready(&self) -> bool {
        self.state.is_some()
    }

    /// Tells whether the prompt covers the screen.
    ///
    /// # Returns
    ///
    /// True if it does.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the prompt, empty.
    pub fn open(&mut self) {
        self.clear();
        self.result = "";
        self.open = true;
    }

    /// Closes the prompt and wipes what was typed.
    fn close(&mut self) {
        self.clear();
        self.open = false;
    }

    /// Wipes what was typed and lets go of the keys, for example when the screen is
    /// turned off.
    pub fn clear(&mut self) {
        self.typed.clear();
        self.pressed.clear();
        self.page = Page::Small;
    }

    /// Says what the status bar offers while the data isn't open.
    ///
    /// # Returns
    ///
    /// The text to tap, or nothing if there is nothing to do.
    pub fn offer(&self) -> &'static str {
        match self.state {
            Some(State::Locked) => "Unlock",
            Some(State::NotSetUp | State::Failed) => "No data",
            Some(State::Open | State::Ram) | None => "",
        }
    }

    /// Tells which keys are shown.
    ///
    /// # Returns
    ///
    /// The page, or nothing if there is only the button that closes the prompt.
    pub fn page(&self) -> Option<Page> {
        (self.state == Some(State::Locked)).then_some(self.page)
    }

    /// Lists the keys that a finger is on.
    ///
    /// # Returns
    ///
    /// Their areas.
    pub fn pressed(&self) -> impl Iterator<Item = Rectangle<i32, Logical>> + '_ {
        self.pressed.iter().map(|(_, area)| *area)
    }

    /// Says what to write above the keys.
    ///
    /// # Returns
    ///
    /// The texts.
    pub fn texts(&self) -> Texts {
        let (title, message) = match self.state {
            Some(State::NotSetUp) => ("Nothing can be saved yet", "Run \"make setup-data\" on the PC."),
            Some(State::Failed) => ("The saved data can't be opened", "The phone's log says why."),
            _ if self.trying => ("Enter your passphrase", "Checking…"),
            _ => ("Enter your passphrase", self.result),
        };
        let count = self.typed.len();
        let typed = if count == 0 {
            String::new()
        } else {
            format!("{}  {count}", "•".repeat(count.min(MAX_DOTS)))
        };

        Texts { title, message, typed }
    }

    /// Handles a touch. Keys act at once when a finger lands on them, so that fast typing
    /// with two thumbs works.
    ///
    /// # Arguments
    ///
    /// * `touch` - What a finger did.
    ///
    /// # Returns
    ///
    /// What it led to.
    pub fn touched(&mut self, touch: Touch) -> Action {
        match touch {
            Touch::Down { slot, at, .. } => {
                let Some((key, area)) = keyboard::hit(self.page, at) else {
                    return Action::Nothing;
                };

                // Without a partition to unlock, only this button is there.
                if key != Key::Later && (self.trying || self.page().is_none()) {
                    return Action::Nothing;
                }

                self.pressed.retain(|(finger, _)| *finger != slot);
                self.pressed.push((slot, area));
                self.act(key)
            }
            Touch::Up { slot, .. } => {
                self.pressed.retain(|(finger, _)| *finger != slot);
                Action::Changed
            }
            Touch::Cancelled => {
                self.pressed.clear();
                Action::Changed
            }
            Touch::Moved { .. } | Touch::Frame => Action::Nothing,
        }
    }

    /// Does what a key is for.
    ///
    /// # Arguments
    ///
    /// * `key` - The key.
    ///
    /// # Returns
    ///
    /// What it led to.
    fn act(&mut self, key: Key) -> Action {
        self.result = "";

        match key {
            Key::Character(character) => {
                if let Err(PassphraseError::TooLong) = self.typed.push(character) {
                    self.result = "That is the longest passphrase there can be";
                }

                // Like on other phones, a capital letter is followed by small ones.
                if self.page == Page::Capital && character.is_ascii_uppercase() {
                    self.page = Page::Small;
                }
            }
            Key::Delete => self.typed.pop(),
            Key::Show(page) => self.page = page,
            Key::Later => self.close(),
            Key::Unlock if self.typed.complete().is_err() => {
                self.result = "A passphrase has at least 12 characters";
            }
            Key::Unlock => {
                self.trying = true;
                self.page = Page::Small;
                return Action::Try(std::mem::take(&mut self.typed));
            }
        }

        Action::Changed
    }

    /// Takes in what came of a passphrase.
    ///
    /// # Arguments
    ///
    /// * `answer` - The service's answer, or why there is none.
    pub fn answered(&mut self, answer: io::Result<Answer>) {
        self.trying = false;
        self.result = match answer {
            Ok(Answer::Open) => {
                self.learn(Some(State::Open));
                ""
            }
            Ok(Answer::Wrong) => "Wrong passphrase. Try again.",
            Ok(Answer::Failed) => "It didn't work. The phone's log says why.",
            Err(error) => {
                eprintln!("sheen-compositor: can't unlock the data: {error}");
                "It didn't work. The phone's log says why."
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A passphrase with characters from every page.
    const PASSPHRASE: &str = "Ab1 ~z.,Q\\\"9";

    /// Puts a finger on a key.
    ///
    /// # Arguments
    ///
    /// * `prompt` - The prompt.
    /// * `key` - The key, which has to be on the page that is shown.
    ///
    /// # Returns
    ///
    /// What it led to.
    fn tap(prompt: &mut Prompt, key: Key) -> Action {
        let keys = keyboard::keys(prompt.page);
        let (_, area) = keys
            .into_iter()
            .find(|(other, _)| *other == key)
            .unwrap_or_else(|| panic!("no key for {key:?}"));
        let slot = Some(0).into();
        let at = (
            f64::from(area.loc.x + area.size.w / 2),
            f64::from(area.loc.y + area.size.h / 2),
        );
        let action = prompt.touched(Touch::Down {
            slot,
            at: at.into(),
            time: 1,
        });
        prompt.touched(Touch::Up { slot, time: 2 });
        action
    }

    /// Types a text, changing pages as needed.
    ///
    /// # Arguments
    ///
    /// * `prompt` - The prompt.
    /// * `text` - The text.
    fn enter(prompt: &mut Prompt, text: &str) {
        for character in text.chars() {
            let key = Key::Character(character);
            let has_key = |page| keyboard::keys(page).iter().any(|(other, _)| *other == key);

            if !has_key(prompt.page) {
                if prompt.page == Page::Signs {
                    tap(prompt, Key::Show(Page::Small));
                }

                if has_key(Page::Capital) && !has_key(prompt.page) {
                    tap(prompt, Key::Show(Page::Capital));
                } else if !has_key(prompt.page) {
                    tap(prompt, Key::Show(Page::Signs));
                }
            }

            tap(prompt, key);
        }
    }

    /// Makes a prompt that waits for a passphrase.
    fn locked() -> Prompt {
        let mut prompt = Prompt::new();
        assert!(prompt.learn(Some(State::Locked)));
        prompt
    }

    #[test]
    fn fr51_the_prompt_opens_by_itself_only_at_the_start() {
        let mut prompt = Prompt::new();
        assert!(!prompt.is_open() && !prompt.is_ready());
        assert!(!prompt.learn(None));
        assert!(prompt.learn(Some(State::Locked)));
        assert!(prompt.is_open() && prompt.is_ready());

        tap(&mut prompt, Key::Later);
        assert!(!prompt.is_open());
        assert_eq!(prompt.offer(), "Unlock");
        assert!(!prompt.learn(Some(State::Locked)));
        assert!(!prompt.learn(None));
        assert!(!prompt.is_open());

        prompt.open();
        assert!(prompt.is_open());
    }

    #[test]
    fn fr51_there_is_no_prompt_for_open_data() {
        for state in [State::Open, State::Ram] {
            let mut prompt = Prompt::new();
            assert!(prompt.learn(Some(state)));
            assert!(prompt.is_ready() && !prompt.is_open());
            assert_eq!(prompt.offer(), "");
        }
    }

    /// The prompt appears without a restart once the owner has set up the partition.
    #[test]
    fn fr51_the_setup_brings_the_prompt() {
        let mut prompt = Prompt::new();
        prompt.learn(Some(State::NotSetUp));
        assert!(prompt.is_open() && prompt.page().is_none());
        assert_eq!(prompt.texts().title, "Nothing can be saved yet");
        assert!(matches!(tap(&mut prompt, Key::Unlock), Action::Nothing));
        assert!(matches!(tap(&mut prompt, Key::Character('a')), Action::Nothing));

        tap(&mut prompt, Key::Later);
        assert!(!prompt.is_open());
        assert_eq!(prompt.offer(), "No data");
        prompt.learn(Some(State::Locked));
        assert!(prompt.is_open() && prompt.page().is_some());
    }

    #[test]
    fn fr51_the_typed_passphrase_is_tried() {
        let mut prompt = locked();
        enter(&mut prompt, "x");
        tap(&mut prompt, Key::Delete);
        enter(&mut prompt, PASSPHRASE);

        let Action::Try(passphrase) = tap(&mut prompt, Key::Unlock) else {
            panic!("nothing is tried");
        };

        assert_eq!(passphrase.complete(), Ok(PASSPHRASE.as_bytes()));
        assert_eq!(prompt.texts().message, "Checking…");
        assert_eq!(prompt.texts().typed, "");
        assert!(matches!(tap(&mut prompt, Key::Character('a')), Action::Nothing));

        prompt.answered(Ok(Answer::Open));
        assert!(!prompt.is_open());
        assert_eq!(prompt.offer(), "");
    }

    #[test]
    fn fr51_a_wrong_passphrase_gives_another_try() {
        let mut prompt = locked();
        enter(&mut prompt, PASSPHRASE);
        tap(&mut prompt, Key::Unlock);
        prompt.answered(Ok(Answer::Wrong));
        assert!(prompt.is_open());
        assert_eq!(prompt.texts().message, "Wrong passphrase. Try again.");

        enter(&mut prompt, PASSPHRASE);
        assert_eq!(prompt.texts().message, "");
        assert!(matches!(tap(&mut prompt, Key::Unlock), Action::Try(_)));
        prompt.answered(Err(io::Error::other("no service")));
        assert!(prompt.is_open());
        assert!(!prompt.texts().message.is_empty());
    }

    #[test]
    fn fr51_a_short_passphrase_is_not_tried() {
        let mut prompt = locked();
        enter(&mut prompt, "elevenchars");
        assert!(matches!(tap(&mut prompt, Key::Unlock), Action::Changed));
        assert!(prompt.texts().message.contains("12"));
        assert_eq!(prompt.typed.len(), 11);
    }

    /// Closing the prompt, opening it and turning the screen off all wipe the text.
    #[test]
    fn t19_the_typed_text_does_not_stay() {
        let mut prompt = locked();
        enter(&mut prompt, "secret");
        prompt.clear();
        assert!(prompt.typed.is_empty() && prompt.is_open());

        enter(&mut prompt, "secret");
        tap(&mut prompt, Key::Later);
        assert!(prompt.typed.is_empty());

        prompt.open();
        enter(&mut prompt, "secret");
        prompt.learn(Some(State::Open));
        assert!(prompt.typed.is_empty() && !prompt.is_open());
    }

    /// The screen shows how much was typed, never what.
    #[test]
    fn t19_the_text_is_never_shown() {
        let mut prompt = locked();
        enter(&mut prompt, "abc");
        assert_eq!(prompt.texts().typed, "•••  3");
        enter(&mut prompt, &"x".repeat(200));
        assert_eq!(prompt.texts().typed, format!("{}  128", "•".repeat(20)));
        assert!(prompt.texts().message.contains("longest"));
    }

    /// Two thumbs can overlap, and a key looks pressed until its finger is gone.
    #[test]
    fn fr51_two_fingers_can_type() {
        let mut prompt = locked();
        let down = |slot: u32, x: f64| Touch::Down {
            slot: Some(slot).into(),
            at: (x, 520.0).into(),
            time: 1,
        };
        prompt.touched(down(0, 10.0));
        prompt.touched(down(1, 350.0));
        assert_eq!(prompt.pressed().count(), 2);
        prompt.touched(Touch::Up {
            slot: Some(0).into(),
            time: 2,
        });
        assert_eq!(prompt.pressed().count(), 1);
        assert_eq!(prompt.typed.len(), 2);
        prompt.touched(Touch::Cancelled);
        assert_eq!(prompt.pressed().count(), 0);
    }

    #[test]
    fn fr51_a_capital_letter_is_followed_by_small_ones() {
        let mut prompt = locked();
        tap(&mut prompt, Key::Show(Page::Capital));
        tap(&mut prompt, Key::Character('1'));
        assert_eq!(prompt.page(), Some(Page::Capital));
        tap(&mut prompt, Key::Character('A'));
        assert_eq!(prompt.page(), Some(Page::Small));
    }
}
