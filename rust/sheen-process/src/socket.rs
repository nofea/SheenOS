//! A service's socket in its runtime directory, answered for one account only.

use std::fs::{set_permissions, Permissions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;

use nix::libc;

/// Name of the socket in the runtime directory.
const SOCKET: &str = "socket";

/// Makes the service's socket in the directory that the supervisor gave it. The
/// directory's group may connect, and nobody else (decision 32).
///
/// # Returns
///
/// The listening socket.
///
/// # Errors
///
/// If the service file sets no `runtime_dir_group`, or the socket can't be made.
pub fn listen() -> io::Result<UnixListener> {
    let directory = std::env::var_os("XDG_RUNTIME_DIR")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "XDG_RUNTIME_DIR is not set"))?;
    let path = Path::new(&directory).join(SOCKET);
    let listener = UnixListener::bind(&path)?;
    // Connecting takes write permission. The directory gave the socket its group.
    set_permissions(&path, Permissions::from_mode(0o660))?;

    Ok(listener)
}

/// Waits for a connection from one account. Others are refused with a message in the log.
///
/// # Arguments
///
/// * `listener` - The service's socket.
/// * `uid` - The account that is answered.
///
/// # Returns
///
/// The connection.
///
/// # Errors
///
/// If waiting fails, or the kernel can't tell who connected.
pub fn accept_from(listener: &UnixListener, uid: u32) -> io::Result<UnixStream> {
    loop {
        let (stream, _) = listener.accept()?;
        let peer = peer_of(&stream)?;

        if peer.uid == uid {
            return Ok(stream);
        }

        eprintln!("refused process {} of user {}", peer.pid, peer.uid);
    }
}

/// Asks the kernel who opened a connection.
///
/// # Arguments
///
/// * `stream` - The connection.
///
/// # Returns
///
/// The process, user and group at the moment it connected.
///
/// # Errors
///
/// If the kernel can't tell.
fn peer_of(stream: &UnixStream) -> io::Result<libc::ucred> {
    let mut peer = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;

    // SAFETY: the socket is open for the whole call, `peer` is a plain structure that
    // the kernel fills with this option, and `size` says how much it may write.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut peer).cast(),
            &mut size,
        )
    };

    if result == 0 && size as usize == size_of::<libc::ucred>() {
        Ok(peer)
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::time::Duration;

    use super::*;

    /// The kernel's answer is about whoever connected.
    #[test]
    fn t13_the_peer_is_known() {
        let (ours, _theirs) = UnixStream::pair().unwrap();
        let peer = peer_of(&ours).unwrap();
        assert_eq!(peer.uid, nix::unistd::getuid().as_raw());
        assert_eq!(peer.pid as u32, std::process::id());
    }

    /// A wrong account gets no connection, and the next one is still served.
    #[test]
    fn t13_only_the_named_account_is_answered() {
        let path = std::env::temp_dir().join(format!("sheen-socket-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        let me = nix::unistd::getuid().as_raw();

        assert!(UnixStream::connect(&path).is_ok());
        assert!(accept_from(&listener, me).is_ok());

        let mut refused = UnixStream::connect(&path).unwrap();
        refused.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        listener.set_nonblocking(true).unwrap();
        // The refused connection is dropped, and nobody else is waiting.
        assert!(accept_from(&listener, me + 1).is_err());
        assert_eq!(refused.read(&mut [0]).unwrap(), 0);
        std::fs::remove_file(&path).unwrap();
    }
}
