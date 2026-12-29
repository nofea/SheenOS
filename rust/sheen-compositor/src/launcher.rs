//! Asks the app launcher to start apps (decision 29).

use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;

/// The launcher's socket. The supervisor names its directory after the service.
const SOCKET: &str = "/run/services/launcher/socket";

/// Longest answer: a process ID and a line end.
const MAX_ANSWER: usize = 11;

/// The connection to the launcher. The apps end with it, so it stays open.
#[derive(Default)]
pub struct Launcher {
    stream: Option<UnixStream>,
}

/// The launcher's answers on one connection.
pub struct Answers {
    /// The start of an answer whose end hasn't arrived yet.
    unfinished: Vec<u8>,
}

impl Launcher {
    /// Asks for an app. The answer arrives later, so the screen never waits for it.
    ///
    /// # Arguments
    ///
    /// * `id` - The app's ID.
    ///
    /// # Returns
    ///
    /// The connection if it is new. The caller has to read the answers from it, and
    /// call [`Launcher::disconnected`] when it ends.
    ///
    /// # Errors
    ///
    /// If the launcher isn't there.
    pub fn open(&mut self, id: &str) -> io::Result<Option<UnixStream>> {
        let mut new = None;

        if self.stream.is_none() {
            let stream = UnixStream::connect(SOCKET)?;
            stream.set_nonblocking(true)?;
            new = Some(stream.try_clone()?);
            self.stream = Some(stream);
        }

        if let Some(stream) = &mut self.stream {
            // A failure means that the launcher has ended. Whoever reads the answers
            // sees that too, and the next tap connects again.
            if let Err(error) = stream.write_all(format!("{id}\n").as_bytes()) {
                eprintln!("sheen-compositor: can't ask the launcher: {error}");
            }
        }

        Ok(new)
    }

    /// Forgets the connection because it has ended.
    pub fn disconnected(&mut self) {
        self.stream = None;
    }
}

impl Answers {
    /// Prepares for a new connection.
    ///
    /// # Returns
    ///
    /// The reader.
    pub fn new() -> Self {
        Self { unfinished: Vec::new() }
    }

    /// Reads the answers that have arrived.
    ///
    /// # Arguments
    ///
    /// * `stream` - The connection, which must not block.
    ///
    /// # Returns
    ///
    /// The process ID of each app that runs now. An app that couldn't be started is
    /// left out; the launcher has logged why.
    ///
    /// # Errors
    ///
    /// If the connection has ended or the launcher sent something else.
    pub fn read(&mut self, mut stream: &UnixStream) -> io::Result<Vec<i32>> {
        let mut pids = Vec::new();
        let mut buffer = [0; 256];

        loop {
            let count = match stream.read(&mut buffer) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(pids),
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };

            for &byte in &buffer[..count] {
                if byte != b'\n' {
                    self.unfinished.push(byte);

                    if self.unfinished.len() >= MAX_ANSWER {
                        return Err(ErrorKind::InvalidData.into());
                    }

                    continue;
                }

                let answer = std::str::from_utf8(&self.unfinished).ok();
                let pid: i32 = answer
                    .and_then(|answer| answer.parse().ok())
                    .ok_or(ErrorKind::InvalidData)?;
                self.unfinished.clear();

                if pid > 0 {
                    pids.push(pid);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes a connection as the compositor has it.
    ///
    /// # Returns
    ///
    /// The compositor's end and the launcher's.
    fn connection() -> (UnixStream, UnixStream) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        (ours, theirs)
    }

    /// Answers may arrive together or in pieces, and a refusal is left out.
    #[test]
    fn fr22_answers_are_read() {
        let (ours, mut theirs) = connection();
        let mut answers = Answers::new();
        assert!(answers.read(&ours).unwrap().is_empty());

        theirs.write_all(b"12\n0\n34\n5").unwrap();
        assert_eq!(answers.read(&ours).unwrap(), [12, 34]);
        theirs.write_all(b"6\n").unwrap();
        assert_eq!(answers.read(&ours).unwrap(), [56]);
    }

    /// The end of the launcher, or nonsense from it, ends the connection.
    #[test]
    fn nfr07_a_lost_launcher_is_noticed() {
        for sent in [&b""[..], b"x\n", b"\n", b"99999999999\n", b"12345678901234567890"] {
            let (ours, mut theirs) = connection();
            theirs.write_all(sent).unwrap();
            drop(theirs);
            assert!(Answers::new().read(&ours).is_err(), "{sent:?}");
        }
    }
}
