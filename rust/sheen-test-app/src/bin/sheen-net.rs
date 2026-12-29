//! Tries whether one device can reach another over the network, for the firewall's checks
//! (FR-36). Developer images only.
//!
//! `sheen-net listen <port>` answers TCP and UDP on every address, like a service that
//! listens by mistake. `sheen-net try <port> <address>...` prints who answers.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::thread;
use std::time::Duration;

/// How long to wait for an answer.
const WAIT: Duration = Duration::from_secs(2);

/// What a listener answers.
const ANSWER: &[u8] = b"hello";

/// Answers TCP and UDP forever.
///
/// # Arguments
///
/// * `port` - The port.
///
/// # Errors
///
/// If the port is taken.
fn listen(port: u16) -> io::Result<()> {
    // On Linux this takes IPv4, too.
    let tcp = TcpListener::bind((Ipv6Addr::UNSPECIFIED, port))?;
    let udp = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, port))?;
    println!("listening");

    thread::spawn(move || loop {
        let mut request = [0; 16];

        if let Ok((_, peer)) = udp.recv_from(&mut request) {
            let _ = udp.send_to(ANSWER, peer);
        }
    });

    for stream in tcp.incoming() {
        let _ = stream.and_then(|mut stream| stream.write_all(ANSWER));
    }

    Ok(())
}

/// Connects over TCP and waits for the answer.
///
/// # Arguments
///
/// * `peer` - Where to.
///
/// # Errors
///
/// If nobody answers.
fn try_tcp(peer: SocketAddr) -> io::Result<()> {
    let mut stream = TcpStream::connect_timeout(&peer, WAIT)?;
    stream.set_read_timeout(Some(WAIT))?;
    stream.read_exact(&mut [0; ANSWER.len()])
}

/// Sends a UDP packet and waits for the answer.
///
/// # Arguments
///
/// * `peer` - Where to.
///
/// # Errors
///
/// If nobody answers.
fn try_udp(peer: SocketAddr) -> io::Result<()> {
    let socket = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).or_else(|_| UdpSocket::bind("0.0.0.0:0"))?;
    let peer = match peer.ip() {
        // The socket is one for IPv6, which has a form for IPv4 addresses.
        IpAddr::V4(address) => SocketAddr::from((address.to_ipv6_mapped(), peer.port())),
        IpAddr::V6(_) => peer,
    };
    socket.set_read_timeout(Some(WAIT))?;
    socket.send_to(b"?", peer)?;
    socket.recv_from(&mut [0; 16]).map(|_| ())
}

/// Entry point.
///
/// # Returns
///
/// Success, whoever answers.
///
/// # Errors
///
/// If the arguments are wrong or the port is taken.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: sheen-net listen <port> | try <port> <address>...";

    match arguments.as_slice() {
        [mode, port] if mode == "listen" => listen(port.parse()?)?,
        [mode, port, addresses @ ..] if mode == "try" => {
            for address in addresses {
                let peer = SocketAddr::new(address.parse()?, port.parse()?);
                let result = |result: io::Result<()>| if result.is_ok() { "answer" } else { "nothing" };
                println!("tcp {address}: {}", result(try_tcp(peer)));
                println!("udp {address}: {}", result(try_udp(peer)));
            }
        }
        _ => return Err(usage.into()),
    }

    Ok(())
}
