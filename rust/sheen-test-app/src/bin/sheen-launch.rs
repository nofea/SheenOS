//! Asks the app launcher to start apps, as the compositor does. Developer images only.
//!
//! `sheen-launch <id>...` prints each answer and then keeps the connection, and so the
//! apps, until it is killed. Only the `compositor` user is answered.

use std::error::Error;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

/// The launcher's socket.
const SOCKET: &str = "/run/services/launcher/socket";

/// Entry point.
///
/// # Returns
///
/// Success if the launcher closed the connection after answering everything.
///
/// # Errors
///
/// If the launcher can't be reached or doesn't answer.
fn main() -> Result<(), Box<dyn Error>> {
    let mut stream = UnixStream::connect(SOCKET)?;
    let mut answers = BufReader::new(stream.try_clone()?).lines();

    for id in std::env::args().skip(1) {
        writeln!(stream, "{id}")?;
        println!("{}", answers.next().ok_or("the launcher hung up")??);
    }

    for line in answers {
        println!("{}", line?);
    }

    Ok(())
}
