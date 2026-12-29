//! What the supervisor and the app launcher share about the processes they start.

pub mod cgroup;
pub mod limits;
pub mod socket;

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::Command;

/// Longest line kept from a program; the rest is split into further lines,
/// so a runaway process cannot exhaust memory.
const MAX_LINE: u64 = 4096;

/// Makes the child move itself into a cgroup between fork and exec, so
/// nothing the program forks can escape it.
///
/// The write happens after std has dropped to the program's user. That still
/// works because, since Linux 5.16, cgroup migration checks the credentials
/// of whoever opened `cgroup.procs`, which is the caller (root).
///
/// # Arguments
///
/// * `command` - The command to adjust.
/// * `procs` - The target cgroup's `cgroup.procs`, opened for writing.
pub fn join_cgroup_before_exec(command: &mut Command, procs: File) {
    // SAFETY: the closure runs in the forked child of a multi-threaded
    // process, so it must not allocate or take locks. It only issues one
    // write(2) of a static buffer on an fd opened before the fork.
    unsafe {
        command.pre_exec(move || {
            // Writing "0" moves the writing process itself.
            (&procs).write_all(b"0")
        });
    }
}

/// Reads a program's output line by line until it ends.
///
/// # Arguments
///
/// * `pipe` - The program's stdout or stderr.
/// * `handle` - Gets each line without its end. Bytes that aren't UTF-8 are replaced.
pub fn for_each_line(pipe: impl Read, mut handle: impl FnMut(&str)) {
    let mut reader = BufReader::new(pipe);
    let mut buffer = Vec::new();

    loop {
        buffer.clear();

        match reader.by_ref().take(MAX_LINE).read_until(b'\n', &mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(_) => handle(String::from_utf8_lossy(&buffer).trim_end()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Output is handed over by line, and a line without an end can't grow forever.
    #[test]
    fn t9_long_lines_are_split() {
        let output = format!("first\n{}\nlast", "x".repeat(MAX_LINE as usize + 1));
        let mut lengths = Vec::new();
        for_each_line(output.as_bytes(), |line| lengths.push(line.len()));

        assert_eq!(lengths, [5, MAX_LINE as usize, 1, 4]);
    }
}
