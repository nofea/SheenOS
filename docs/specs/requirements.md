# SheenOS requirements

Status: Approved 2026-12-07. Scope: the whole OS. [roadmap.md](roadmap.md) maps each requirement
to a milestone, and [testing.md](testing.md) says how each one is checked.

SheenOS is a Linux-based daily-driver OS for one device, the Google Pixel 3a (`sargo`). Its one
user is the phone's owner.

IDs are stable. Never renumber them. Mark a dropped requirement *Withdrawn* instead of deleting it.

## Functional requirements

### Boot and system services

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-01 | The phone boots the SheenOS kernel and runs `sheen-init` as PID 1. | `ps` shows `/sbin/init` (sheen-init) as PID 1. | M1 |
| FR-02 | PID 1 mounts the early filesystems (`/proc`, `/sys`, `/dev`, `/run`, `/tmp`, cgroup2), starts the supervisor, restarts it if it dies, and reaps orphans. | Killing `sheen-supervisor`, with `SIGTERM` or `SIGKILL`, restarts it within 10 s with exactly one supervised instance of each long-running service, and no zombies pile up. | M1 |
| FR-03 | The supervisor starts services from `/etc/sheen/services/*.toml` in dependency order (`after`). | Services start in an order that respects every `after`; a dependency cycle is reported and nothing starts. | M1 |
| FR-04 | The supervisor restarts services by policy (`never`, `on-failure`, `always`) with exponential back-off from 1 s up to 30 s. | Killing `dropbear` restarts it; a crash-looping service waits up to 30 s between restarts. | M1 |
| FR-05 | Each service runs in its own cgroup as its configured user, with an empty environment except `PATH`. A service whose file sets `runtime_dir_group` also gets an empty directory `/run/services/<service>` at every start, named in `XDG_RUNTIME_DIR` (decision 32). | `/sys/fs/cgroup/<service>/cgroup.procs` lists the service and every child it forks. In a runtime directory, the named group can use the service's files but not add, replace or delete any, other users have no access, and nothing is left from an earlier run. | M1, M2 |
| FR-06 | Service output and lifecycle events go to `/run/sheen/log`, size-limited with rotation. | The log shows start/exit lines and service output, and it never grows past 2 × 1 MiB. | M1 |
| FR-07 | `sheen-supervisor --check <dir>...` validates service files on the build host. Several directories count as one set, so an `after` can cross them. | `make check` fails on a malformed or cyclic service file, and on a service that two directories define. | M1 |
| FR-08 | Reboot and power-off are orderly: services get `SIGTERM` and a grace period before `SIGKILL`, then filesystems are synced and `/` is remounted read-only. | `reboot` over SSH reboots, `poweroff` powers off with the USB cable unplugged (M7 covers USB power, see [roadmap.md](roadmap.md)), and the next boot after each logs no ext4 journal recovery. | M1 |

### Developer access

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-10 | Dev images expose a USB network gadget (NCM) with the phone at `172.16.42.1/24`, and give the PC an address over DHCP. | Plugging the phone in creates a network interface on the PC, and `ping 172.16.42.1` answers. | M1 |
| FR-11 | Dev images run SSH on the USB link, with key login only and the key baked in at build time. | `ssh root@172.16.42.1` works with the key, and password login is refused. | M1 |
| FR-12 | Release images contain no remote shell (see [security.md](security.md#pending-decisions)). | The release image package list has no `sheen-dev-access`, `dropbear` or `sshd`. The build fails if an image that isn't a developer image contains a developer package (`sheen-dev-only.bbclass`). | M9 |

### Display and shell

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-20 | Own Wayland compositor (smithay) on DRM/KMS with GPU acceleration (freedreno). | A Wayland client renders with GPU acceleration at the panel's native resolution. | M2 |
| FR-21 | Touch input and the hardware buttons (power, volume) work in the compositor. | Tapping and swiping act on the shell; the power key turns the screen off and on again; each volume key shows an on-screen level that changes (display only until M4 adds sound). | M2 |
| FR-22 | A mobile shell: home screen and app launcher, status bar (time, battery, signal), notifications. | **M2:** tapping an app in the home screen's grid launches it; swiping up from the bottom edge returns home; the status bar's time and battery level update without a restart; until the clock has been set, the bar shows `--:--`, never a wrong time; the time is right again after a reboot (decision 37). **M3:** the status bar shows the cellular signal. **M5:** a notification appears in the shell. | M2, M3, M5 |

### Telephony and audio

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-30 | Send and receive SMS. | An SMS round-trip with another phone works. | M3 |
| FR-31 | Mobile data. | `curl` over the cellular link works with Wi-Fi off. | M3 |
| FR-32 | Place and receive voice calls with working audio in both directions. | A 2-minute call has audio both ways through the earpiece and the speaker. | M4 |
| FR-33 | Emergency calls work from the lock screen without unlocking. | Dialing the emergency number from the lock screen starts a call (tested against a test number, never a real emergency line). | M6 |
| FR-34 | Media audio playback through the speaker and headphones. | A Flatpak media player plays sound. | M4 |
| FR-35 | Wi-Fi client connections (WPA2/WPA3). | The phone joins a WPA2 network and gets an address. | M3 |

### Apps

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-40 | Core apps are in the OS image: dialer, messages, contacts, settings. | All four apps work with no Flatpak installed. | M5 |
| FR-41 | Third-party apps install from Flathub as Flatpaks on the data partition, sandboxed through portals. | A Flathub app installs, runs, and can only reach files the user picked in a portal dialog. | M8 |

### Data protection

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-50 | The rootfs is read-only and integrity-checked. | Writing to `/` fails, and a modified rootfs block fails verification. | M6, M9 |
| FR-51 | User data lives on a LUKS2 (argon2id) partition, unlocked with a passphrase at boot. | Without the passphrase, the data partition reads as ciphertext. | M6 |
| FR-52 | A lock screen with a PIN separate from the disk passphrase, and rate limiting on wrong attempts. | Wrong PINs add an increasing delay, and the session stays locked. | M6 |

### Power

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-60 | Suspend to idle (s2idle) when the screen is off and no wake lock is held. | With the screen off, the phone suspends within 30 s. | M7 |
| FR-61 | Wake on an incoming call or SMS, the RTC alarm, and the power key. | An incoming call rings within 5 s while suspended. | M7 |
| FR-62 | A D-Bus wake-lock API for services that must keep the phone awake. | Holding a lock prevents suspend, and releasing it allows suspend again. | M7 |

### Updates

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-70 | Signed A/B system updates: write the inactive slot, switch, keep the old slot. | An update installs to the inactive slot and boots. | M9 |
| FR-71 | Boot-count fallback: a slot that fails to boot N times rolls back automatically. | A deliberately broken update falls back to the previous slot with no manual action. | M9 |
| FR-72 | Updates whose signature does not verify are rejected. | A tampered update bundle is refused, and the slot stays unchanged. | M9 |

## Non-functional requirements

| ID | Requirement | Target | Milestone |
|----|-------------|--------|-----------|
| NFR-01 | Recovery: every build can be undone from the bootloader. | From fastboot, a known-good image boots from RAM with SSH, and can be reinstalled to slot B and boots (decision 24). Recovery doesn't depend on slot A. Nothing ever overwrites the bootloader, `persist`, `modem` or the EFS partitions. In the partition table, SheenOS changes only `boot_b`'s slot flags and the checksums that cover them (decision 30). The only other change is the bootloader's own: `fastboot set_active b`, which the owner runs in `make flash-b`, may change the slot flags of other A and B entries. A build that boots well keeps booting: the bootloader doesn't give up on slot B. | All |
| NFR-02 | Boot time from power key to home screen. | ≤ 30 s (confirmed by the owner 2026-12-29; measured: 16 to 17 s). | M2 |
| NFR-03 | Battery life in light daily use. | ≥ 1 day; ≤ 3 %/h with the screen off and suspended (assumption, revisit at M7). | M7 |
| NFR-04 | Memory safety: all own code is Rust; `unsafe` only with a `// SAFETY:` comment. | `make check` passes; every `unsafe` block has a SAFETY comment. | All |
| NFR-05 | Reproducible builds: every upstream source is pinned (layer commits, kernel commit, `Cargo.lock`, `devenv.lock`). | Two builds from the same commit give the same package versions. | All |
| NFR-06 | Supply chain: dependency advisories, licenses and secrets are checked on every push. | CI runs `cargo deny` for every platform we build for (decision 34) and `gitleaks`, and a finding fails the build. | All |
| NFR-07 | Diagnosability without a shell: the logs explain failures on release images. | `/run/sheen/log`, plus pstore once the device tree supports it, is exportable from settings (M9). | M1, M9 |
| NFR-08 | Responsiveness: touch to visible response. | Median ≤ 80 ms at 60 Hz (owner, 2026-12-29, changed from the assumed 50 ms; measured: about 70 ms, testing.md check 13). | M2 |
| NFR-09 | Licensing: own code gets a license before any public release; dependencies must be permissive or LGPL/GPL compatible with it. Everything shipped must be free to use and redistribute (owner, 2026-12-23). | `cargo deny check licenses` passes. Release images contain the license texts of what they ship. | Before first release |
