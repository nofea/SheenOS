//! Tries what most services and apps must not be able to do, and prints what came of it.
//! `make vm-test` runs it as a service and as an app (decision 46). Developer images only.
//!
//! `sheen-probe <disk> <file>` tries to open a QRTR socket, which leads to the modem, to
//! open the disk, and to write the file. Then it waits, so that it can be looked at.

use std::fs::{File, OpenOptions};
use std::io;
use std::time::Duration;

use nix::libc;

/// Address family of the sockets that lead to the modem.
const AF_QIPCRTR: i32 = 42;

/// Opens a QRTR socket and closes it again.
///
/// # Errors
///
/// If the kernel refuses.
fn modem_socket() -> io::Result<()> {
    // SAFETY: the call takes three numbers and touches no memory.
    let socket = unsafe { libc::socket(AF_QIPCRTR, libc::SOCK_DGRAM, 0) };

    if socket < 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: the socket was just opened, and nothing else knows it.
    unsafe { libc::close(socket) };
    Ok(())
}

/// Prints one result.
///
/// # Arguments
///
/// * `what` - What was tried.
/// * `result` - What came of it.
fn report<T>(what: &str, result: io::Result<T>) {
    match result {
        Ok(_) => println!("probe: {what}: allowed"),
        Err(error) => println!("probe: {what}: {error}"),
    }
}

/// Entry point.
///
/// # Panics
///
/// If an argument is missing.
fn main() {
    let mut arguments = std::env::args().skip(1);
    let disk = arguments.next().expect("the first argument is a disk");
    let file = arguments.next().expect("the second argument is a file");

    report("modem socket", modem_socket());
    report("disk", File::open(disk));
    report("file", OpenOptions::new().create(true).append(true).open(file));

    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}
