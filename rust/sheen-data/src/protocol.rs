//! How the shell sends a passphrase to the `data` service, and what it can learn about
//! the partition without asking.

use std::io::{self, BufRead, BufReader, Read, Write};

use crate::passphrase::{wipe, Passphrase, MAX_LENGTH};

/// The service's socket (decision 32).
pub const SOCKET_PATH: &str = "/run/services/data/socket";

/// The file with the service's state. Everyone may read it, only root can write it.
pub const STATE_PATH: &str = "/run/sheen/data";

/// Longest answer, with its line end.
const MAX_ANSWER: u64 = 16;

/// What came of one passphrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The data is mounted.
    Open,
    /// It isn't the right passphrase.
    Wrong,
    /// Something else went wrong. The service's log says what.
    Failed,
}

/// Every answer with the word that stands for it.
const ANSWERS: [(Answer, &str); 3] = [
    (Answer::Open, "open"),
    (Answer::Wrong, "wrong"),
    (Answer::Failed, "failed"),
];

impl Answer {
    /// Returns the word that is sent.
    ///
    /// # Returns
    ///
    /// One word without a line end.
    pub fn as_str(self) -> &'static str {
        word(&ANSWERS, self)
    }
}

/// What the service has found, or done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Waits for a passphrase.
    Locked,
    /// The data is mounted.
    Open,
    /// The system runs from RAM, and `/data` is empty and in RAM, too.
    Ram,
    /// The partition has never been encrypted.
    NotSetUp,
    /// The partition is damaged.
    Failed,
}

/// Every state with the word that stands for it.
const STATES: [(State, &str); 5] = [
    (State::Locked, "locked"),
    (State::Open, "open"),
    (State::Ram, "ram"),
    (State::NotSetUp, "not-set-up"),
    (State::Failed, "failed"),
];

impl State {
    /// Returns the word in the state file.
    ///
    /// # Returns
    ///
    /// One word without a line end.
    pub fn as_str(self) -> &'static str {
        word(&STATES, self)
    }

    /// Reads the content of the state file.
    ///
    /// # Arguments
    ///
    /// * `text` - The file's content.
    ///
    /// # Returns
    ///
    /// The state, or `None` if the text isn't one.
    pub fn parse(text: &str) -> Option<Self> {
        value(&STATES, text.trim_end())
    }
}

/// Finds the word for a value.
///
/// # Arguments
///
/// * `words` - Every value with its word.
/// * `wanted` - The value.
///
/// # Returns
///
/// The word.
///
/// # Panics
///
/// If the table lacks the value, which a test rules out.
fn word<T: Copy + PartialEq>(words: &[(T, &'static str)], wanted: T) -> &'static str {
    let (_, word) = words
        .iter()
        .find(|(value, _)| *value == wanted)
        .expect("every value has a word");
    word
}

/// Finds the value for a word.
///
/// # Arguments
///
/// * `words` - Every value with its word.
/// * `wanted` - The word.
///
/// # Returns
///
/// The value, or `None` if no value has this word.
fn value<T: Copy + PartialEq>(words: &[(T, &'static str)], wanted: &str) -> Option<T> {
    words.iter().find(|(_, word)| *word == wanted).map(|(value, _)| *value)
}

/// Sends one passphrase to the service and waits for the answer, which takes about two
/// seconds.
///
/// # Arguments
///
/// * `stream` - The connection to the service.
/// * `passphrase` - The passphrase.
///
/// # Returns
///
/// The answer.
///
/// # Errors
///
/// If the passphrase is too short, or the connection fails.
pub fn ask(mut stream: impl Read + Write, passphrase: &Passphrase) -> io::Result<Answer> {
    let text = passphrase.complete().map_err(io::Error::other)?;
    // Written in two parts, so that no copy is made of it.
    stream.write_all(text)?;
    stream.write_all(b"\n")?;

    let mut answer = String::new();
    BufReader::new(stream.take(MAX_ANSWER)).read_line(&mut answer)?;
    value(&ANSWERS, answer.trim_end()).ok_or_else(|| io::Error::other("the service hung up"))
}

/// Reads one passphrase that ends with a line end, as `ask` sends it.
///
/// Reads byte by byte, because a buffered reader would keep a copy in memory.
///
/// # Arguments
///
/// * `stream` - The connection, or standard input.
///
/// # Returns
///
/// The passphrase, or `None` if the other side hung up without sending one.
///
/// # Errors
///
/// If the connection fails, or what came can't be a passphrase. What was read is wiped.
pub fn read_passphrase(mut stream: impl Read) -> io::Result<Option<Passphrase>> {
    let mut passphrase = Passphrase::new();
    let mut byte = [0];

    for _ in 0..=MAX_LENGTH {
        if stream.read(&mut byte)? == 0 {
            return if passphrase.is_empty() {
                Ok(None)
            } else {
                Err(io::Error::other("the passphrase is cut off"))
            };
        }

        let character = char::from(byte[0]);
        wipe(&mut byte);

        if character == '\n' {
            passphrase.complete().map_err(io::Error::other)?;
            return Ok(Some(passphrase));
        }

        passphrase.push(character).map_err(io::Error::other)?;
    }

    Err(io::Error::other("the passphrase is too long"))
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::thread;

    use super::*;

    /// Answers one passphrase as the service would.
    ///
    /// # Arguments
    ///
    /// * `answer` - What to send back.
    ///
    /// # Returns
    ///
    /// What `ask` made of it, and whether the passphrase arrived unchanged.
    fn exchange(answer: &'static str) -> (io::Result<Answer>, bool) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let service = thread::spawn(move || {
            let received = read_passphrase(&theirs).unwrap().unwrap();
            (&theirs).write_all(answer.as_bytes()).unwrap();
            received.complete() == Ok(b"correct horse ~!".as_slice())
        });
        let mut passphrase = Passphrase::new();
        "correct horse ~!".chars().for_each(|c| passphrase.push(c).unwrap());

        (ask(ours, &passphrase), service.join().unwrap())
    }

    #[test]
    fn fr51_a_passphrase_is_sent_and_answered() {
        for (answer, word) in [
            (Answer::Open, "open\n"),
            (Answer::Wrong, "wrong\n"),
            (Answer::Failed, "failed\n"),
        ] {
            let (received, unchanged) = exchange(word);
            assert_eq!(received.unwrap(), answer);
            assert!(unchanged);
        }
    }

    #[test]
    fn fr51_an_answer_that_is_none_is_an_error() {
        for bad in ["", "\n", "opened\n", "a very long answer that never ends"] {
            assert!(exchange(bad).0.is_err(), "{bad:?}");
        }
    }

    #[test]
    fn fr51_a_short_passphrase_is_not_sent() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let mut passphrase = Passphrase::new();
        passphrase.push('x').unwrap();

        assert!(ask(ours, &passphrase).is_err());
        assert!(read_passphrase(theirs).unwrap().is_none());
    }

    #[test]
    fn t19_received_passphrases_are_limited() {
        assert!(read_passphrase(&b"exactly 12 c\n"[..]).unwrap().is_some());
        assert!(read_passphrase(format!("{}\n", "x".repeat(128)).as_bytes())
            .unwrap()
            .is_some());

        for bad in [
            "too short\n".to_owned(),
            "no line end at all".to_owned(),
            format!("{}\n", "x".repeat(129)),
            "x".repeat(100_000),
            "a zero \0 in the middle\n".to_owned(),
            "not ascii: é, really\n".to_owned(),
        ] {
            assert!(
                read_passphrase(bad.as_bytes()).is_err(),
                "{} bytes were accepted",
                bad.len()
            );
        }
    }

    /// What is wrong may be shown and logged, the text itself never.
    #[test]
    fn t19_errors_do_not_repeat_the_passphrase() {
        let error = read_passphrase(&b"hunter2\n"[..]).err().unwrap();
        assert!(!format!("{error} {error:?}").contains("hunter"));
    }

    #[test]
    fn fr51_every_answer_and_state_has_its_own_word() {
        for (state, _) in STATES {
            assert_eq!(State::parse(state.as_str()), Some(state));
            assert_eq!(State::parse(&format!("{}\n", state.as_str())), Some(state));
        }

        for (answer, _) in ANSWERS {
            assert_eq!(value(&ANSWERS, answer.as_str()), Some(answer));
        }

        assert_eq!(State::parse("opened"), None);
        assert_eq!(State::parse(""), None);
    }
}
