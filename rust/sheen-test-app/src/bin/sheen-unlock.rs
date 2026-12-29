//! Sends a passphrase to the `data` service, as the shell does. Developer images only.
//!
//! Reads one passphrase per line from standard input and prints each answer. Only the
//! `compositor` user is answered.

use std::error::Error;
use std::io::stdin;
use std::os::unix::net::UnixStream;

use sheen_data::{ask, read_passphrase, SOCKET_PATH};

/// Entry point.
///
/// # Returns
///
/// Success if every passphrase was answered.
///
/// # Errors
///
/// If the service can't be reached, or a line can't be a passphrase.
fn main() -> Result<(), Box<dyn Error>> {
    let stream = UnixStream::connect(SOCKET_PATH)?;

    while let Some(passphrase) = read_passphrase(stdin().lock())? {
        println!("{}", ask(&stream, &passphrase)?.as_str());
    }

    Ok(())
}
