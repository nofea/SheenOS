//! SheenOS data partition (decision 44).
//!
//! Without arguments this is the `data` service. The supervisor starts it as root. It
//! waits for the passphrase from the shell, opens the encrypted partition, mounts it at
//! `/data` and ends with success, so that the services after it start.
//!
//! `make setup-data` uses the other two over SSH:
//! `sheen-data show` prints the partition that would be erased, as kernel name, sectors
//! and state. `sheen-data setup <device> <sectors>` erases and encrypts it, if it is the
//! one that was shown, with the passphrase from a line on standard input.

mod system;
mod volume;

use std::error::Error;
use std::io::{self, Write};
use std::os::unix::net::UnixStream;
use std::process::ExitCode;

use nix::unistd::User;
use sheen_data::{read_passphrase, Answer, Passphrase, State};
use sheen_process::socket;

use crate::system::{look, Partition, Situation};

/// The only account whose passphrases are tried.
const COMPOSITOR_USER: &str = "compositor";

/// Entry point.
///
/// # Returns
///
/// Success once the data is mounted, or once the setup is complete.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let result = match args.as_slice() {
        [] => serve(),
        ["show"] => show(),
        ["setup", device, sectors] => setup(device, sectors),
        _ => Err("usage: sheen-data [show | setup <device> <sectors>]".into()),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sheen-data: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Runs the service until the data is mounted.
///
/// # Errors
///
/// Whatever keeps it from working at all. A wrong passphrase or a damaged partition
/// isn't that.
fn serve() -> Result<(), Box<dyn Error>> {
    let partition = match look()? {
        Situation::Ram { mounted } => {
            if !mounted {
                volume::mount_ram()?;
            }

            return Ok(volume::publish(State::Ram)?);
        }
        Situation::Mounted => return Ok(volume::publish(State::Open)?),
        Situation::Closed {
            partition,
            mapping_left,
        } => {
            // A service that was killed between the two steps left the partition open.
            if mapping_left {
                volume::close()?;
            }

            partition
        }
    };

    let compositor = User::from_name(COMPOSITOR_USER)?.ok_or("the compositor user doesn't exist")?;
    let listener = socket::listen()?;
    volume::publish(volume::inspect(&partition)?)?;

    loop {
        let stream = socket::accept_from(&listener, compositor.uid.as_raw())?;

        match answer(&stream, |passphrase| attempt(&partition, passphrase)) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(error) => eprintln!("a passphrase was refused: {error}"),
        }
    }
}

/// Tries one passphrase, unless the setup is running.
///
/// # Arguments
///
/// * `partition` - The partition.
/// * `passphrase` - The passphrase.
///
/// # Returns
///
/// What came of it. The state is published before the shell gets the answer.
fn attempt(partition: &Partition, passphrase: &Passphrase) -> Answer {
    let _lock = match volume::lock() {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("{error}");
            return Answer::Failed;
        }
    };

    let answer = volume::unlock(partition, passphrase);

    if answer == Answer::Open {
        if let Err(error) = volume::publish(State::Open) {
            eprintln!("can't write the state: {error}");
        }
    }

    answer
}

/// Answers the passphrases of one connection.
///
/// # Arguments
///
/// * `stream` - The connection to the shell.
/// * `attempt` - Tries a passphrase.
///
/// # Returns
///
/// `true` once the data is open, `false` if the shell hung up before that.
///
/// # Errors
///
/// If the connection fails, or something is sent that can't be a passphrase.
fn answer(mut stream: &UnixStream, mut attempt: impl FnMut(&Passphrase) -> Answer) -> io::Result<bool> {
    while let Some(passphrase) = read_passphrase(stream)? {
        let answer = attempt(&passphrase);
        // The data stays open if the shell has crashed meanwhile.
        let sent = writeln!(stream, "{}", answer.as_str());

        if answer == Answer::Open {
            return Ok(true);
        }

        sent?;
    }

    Ok(false)
}

/// Prints which partition the setup would erase.
///
/// # Errors
///
/// If the setup would refuse to run.
fn show() -> Result<(), Box<dyn Error>> {
    let partition = closed_partition()?;
    let state = volume::inspect(&partition)?;
    println!("{} {} {}", partition.device, partition.sectors, state.as_str());
    Ok(())
}

/// Erases and encrypts the partition.
///
/// # Arguments
///
/// * `device` - The kernel name that `show` printed and the owner confirmed.
/// * `sectors` - The size, likewise.
///
/// # Errors
///
/// If it isn't the same partition, the system isn't the installed one, the data is open,
/// the passphrase isn't allowed, or a step fails. Only the last one changes anything.
fn setup(device: &str, sectors: &str) -> Result<(), Box<dyn Error>> {
    let _lock = volume::lock()?;
    let partition = closed_partition()?;

    if partition.device != device || partition.sectors.to_string() != sectors {
        return Err(format!("{device} with {sectors} sectors isn't the data partition").into());
    }

    let passphrase = read_passphrase(io::stdin().lock())?.ok_or("no passphrase was given")?;
    volume::set_up(&partition, &passphrase)?;
    volume::publish(State::Locked)?;
    Ok(())
}

/// Finds the data partition for the setup.
///
/// # Returns
///
/// The partition, which nothing uses.
///
/// # Errors
///
/// If the system runs from RAM, or the data is open.
fn closed_partition() -> Result<Partition, Box<dyn Error>> {
    match look()? {
        Situation::Closed {
            partition,
            mapping_left: false,
        } => Ok(partition),
        Situation::Closed { .. } | Situation::Mounted => Err("the data is open: restart the phone first".into()),
        Situation::Ram { .. } => Err("this isn't the installed system".into()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::net::Shutdown;

    use super::*;

    /// Sends bytes as the shell would and hangs up.
    ///
    /// # Arguments
    ///
    /// * `sent` - What to send.
    ///
    /// # Returns
    ///
    /// How many passphrases were tried, the answers, and how it ended. The right
    /// passphrase is `the right one`.
    fn exchange(sent: &[u8]) -> (usize, String, io::Result<bool>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        (&theirs).write_all(sent).unwrap();
        theirs.shutdown(Shutdown::Write).unwrap();
        let mut attempts = 0;

        let end = answer(&ours, |passphrase| {
            attempts += 1;

            if passphrase.complete() == Ok(b"the right one") {
                Answer::Open
            } else {
                Answer::Wrong
            }
        });

        drop(ours);
        let mut answers = String::new();
        let _ = (&theirs).read_to_string(&mut answers);
        (attempts, answers, end)
    }

    #[test]
    fn fr51_a_wrong_passphrase_can_be_tried_again() {
        let (attempts, answers, end) = exchange(b"a wrong one!\nanother wrong\nthe right one\nnever tried!\n");
        assert_eq!(attempts, 3);
        assert_eq!(answers, "wrong\nwrong\nopen\n");
        assert!(end.unwrap());
    }

    #[test]
    fn fr51_hanging_up_is_no_attempt() {
        let (attempts, answers, end) = exchange(b"");
        assert_eq!((attempts, answers.as_str()), (0, ""));
        assert!(!end.unwrap());
    }

    #[test]
    fn t19_what_can_not_be_a_passphrase_is_not_tried() {
        for bad in [&b"short\n"[..], b"cut off in the middle", b"\xff\xfe\xfd bytes here\n"] {
            let (attempts, answers, end) = exchange(bad);
            assert_eq!((attempts, answers.as_str()), (0, ""));
            assert!(end.is_err());
        }
    }
}
