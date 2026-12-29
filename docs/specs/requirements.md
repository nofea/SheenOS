# SheenOS requirements

Status: Approved 2026-12-07 (FR-36 to FR-38, the M3 criteria and FR-51 on 2026-12-29). Scope: the whole OS. [roadmap.md](roadmap.md) maps each requirement
to a milestone, and [testing.md](testing.md) says how each one is checked.

SheenOS is a Linux-based daily-driver OS for one device, the Google Pixel 3a (`sargo`). Its one
user is the phone's owner.

Codes used in the specs: *FR* and *NFR* are requirements ([requirements.md](requirements.md)), *decision N* is a row in [architecture.md](architecture.md#key-decisions), *T* is a threat ([security.md](security.md#threat-model)), *M* is a milestone ([roadmap.md](roadmap.md)).
A *developer image* has SSH over USB and test tools; a *release image* has neither.

IDs are stable. Never renumber them. Mark a dropped requirement *Withdrawn* instead of deleting it.

## Functional requirements

### Boot and system services

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-01 | The phone boots the SheenOS kernel and runs `sheen-init` as PID 1. | `ps` shows `/sbin/init` (sheen-init) as PID 1. | M1 |
| FR-02 | PID 1 mounts the early filesystems (`/proc`, `/sys`, `/dev`, `/run`, `/tmp`, cgroup2), starts the supervisor, restarts it if it dies, and reaps orphans. | Killing `sheen-supervisor`, with `SIGTERM` or `SIGKILL`, restarts it within 10 s with exactly one supervised instance of each long-running service, and no zombies pile up. | M1 |
| FR-03 | The supervisor starts services from `/etc/sheen/services/*.toml` in dependency order (`after`). | Services start in an order that respects every `after`; a dependency cycle is reported and nothing starts. | M1 |
| FR-04 | The supervisor restarts services by policy (`never`, `on-failure`, `always`) with exponential back-off from 1 s up to 30 s. | Killing `dropbear` restarts it; a crash-looping service waits up to 30 s between restarts. | M1 |
| FR-05 | Each service runs in its own cgroup as its configured user, with an empty environment except `PATH`. A service whose file sets `runtime_dir_group` also gets an empty directory `/run/services/<service>` at every start, named in `XDG_RUNTIME_DIR` (decision 32). | `/sys/fs/cgroup/<service>/cgroup.procs` lists the service and every child it forks. In a runtime directory, the named group can use the service's files but not add, replace or delete any, other users have no access, and nothing is left from an earlier run. From M3 a service has no root privilege and no modem socket that its file doesn't list, and doesn't start without its cgroup (decision 46): the kernel's status of each process shows it, and a started app and an unlisted service can't open a QRTR socket. A service with `write_paths` can't write anywhere else, and a root service without `dac_override` can't open a disk. | M1, M2, M3 |
| FR-06 | Service output and lifecycle events go to `/run/sheen/log`, size-limited with rotation. | The log shows start/exit lines and service output, and it never grows past 2 × 1 MiB. | M1 |
| FR-07 | `sheen-supervisor --check <dir>...` validates service files on the build host. Several directories count as one set, so an `after` can cross them. | `make check` fails on a malformed or cyclic service file, and on a service that two directories define. | M1 |
| FR-08 | Reboot and power-off are orderly: services get `SIGTERM` and a grace period before `SIGKILL`, then filesystems are synced, `/data` is unmounted (M3) and `/` is remounted read-only. | `reboot` over SSH reboots, `poweroff` powers off with the USB cable unplugged (M7 covers USB power, see [roadmap.md](roadmap.md)), and the next boot after each logs no ext4 journal recovery, from M3 also not for `/data` after the passphrase. | M1, M3 |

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
| FR-22 | A mobile shell: home screen and app launcher, status bar (time, battery, signal), notifications. | **M2:** tapping an app in the home screen's grid launches it; swiping up from the bottom edge returns home; the status bar's time and battery level update without a restart; until the clock has been set, the bar shows `--:--`, never a wrong time; the time is right again after a reboot (decision 37). **M3:** the status bar shows the cellular signal in five levels, follows a change within 10 s, and shows a separate sign for no signal when the modem is missing, not registered or ModemManager has stopped. **M5:** a notification appears in the shell. | M2, M3, M5 |

### Telephony and audio

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-30 | Send and receive SMS. | An SMS round-trip with another phone works, with text that isn't only ASCII, and a received SMS is still there after a reboot. Receiving works before the passphrase is entered. In M3 the messages are sent and read with `mmcli` over SSH; the app comes in M5. | M3 |
| FR-31 | Mobile data. | `curl` over the cellular link works with Wi-Fi off, and again after a reboot and the passphrase, without a command. Only in the home network: roaming is off until M5 has a setting. When Wi-Fi is connected, traffic uses Wi-Fi; when the Wi-Fi link is lost, traffic moves to mobile data within 60 s without a command, and back within 60 s after Wi-Fi is connected again. | M3 |
| FR-32 | Place and receive voice calls with working audio in both directions. | A 2-minute call has audio both ways through the earpiece and the speaker. In M4 the call is placed and answered over SSH; the dialer comes in M5. | M4 |
| FR-33 | Emergency calls work from the lock screen without unlocking. | Dialing the emergency number from the lock screen starts a call (tested against a test number, never a real emergency line). M6 decides whether it also works at the passphrase prompt. | M6 |
| FR-34 | Media audio playback through the speaker and headphones. | **M4:** a player in the developer image plays sound through the speaker and through headphones, and the volume keys change its volume. **M8:** a Flatpak media player plays sound. | M4, M8 |
| FR-35 | Wi-Fi client connections (WPA2/WPA3). In M3 a network is joined with `nmcli` over SSH; the settings app comes in M5. | The phone joins a WPA2 network and gets an address, and after a reboot joins it again by itself once the passphrase is entered (FR-51). With a wrong password `nmcli` reports an error and there is no connection. The password is stored only on the encrypted partition; while the phone runs it may also be in RAM, readable by root and the network services only. The same holds for the names of the networks the phone has seen. A WPA3 network is tried in M3; if the driver can't do it, that becomes an open item and M3 can still finish. | M3 |
| FR-36 | No unsolicited connection reaches the phone from Wi-Fi or the mobile network (decision 42, T15). | On every interface except loopback and, in developer images, `usb0`, incoming packets over IPv4 and IPv6 are dropped, also when something listens, except replies to what the phone started, DHCP and ICMPv6 address setup. A ping isn't answered. This includes SSH: a device on the same Wi-Fi that sends packets for 172.16.42.1 to the phone's Wi-Fi address gets no answer. SSH over USB still works. If the firewall rules can't be loaded, Wi-Fi and mobile data don't start. | M3 |
| FR-37 | Network time (decision 40, T16). | Within 5 minutes after a connection comes up over which the time servers answer, and once a day while connected, a measurement sets the clock to within 2 s. After a reboot the time is right again. A time before the image's build date, one more than 20 years after it, one that isn't authenticated, and fewer than three servers that agree each change neither the clock nor the stored time. Two exceptions, both in decision 40: while the clock is unset, the dates of the certificates aren't checked; and a clock so wrong that certificates look invalid needs `make set-clock`. | M3 |
| FR-38 | The modem's EFS data is never changed by SheenOS (decision 41, T18). | The first copy of `modemst1`, `modemst2`, `fsg` and `fsc`, made before any M3 image ran, is the reference and is never replaced. Their checksums on the phone are the same after each phone session from M3 on. `make services-check` fails if `rmtfs` lacks `-r`, and no modem service starts if the partitions can't be set read-only. | M3 |

### Apps

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-40 | Core apps are in the OS image: dialer, messages, contacts, settings. | All four apps work with no Flatpak installed. M5 decides which task each app must do. | M5 |
| FR-41 | Third-party apps install from Flathub as Flatpaks on the data partition, sandboxed through portals. | A Flathub app installs, runs, and can only reach files the user picked in a portal dialog. M8 decides about file permissions that a Flatpak asks for without a portal. | M8 |

### Data protection

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-50 | The rootfs is read-only and integrity-checked. | **M6:** writing to `/` fails, and a modified rootfs block fails verification. **M9:** what the rootfs is checked against comes from the signed update. | M6, M9 |
| FR-51 | User data and saved networks live on a LUKS2 (argon2id) partition, unlocked with a passphrase that is typed on the phone after boot (decision 44). | Without the passphrase, the data partition reads as ciphertext, and the home screen, SSH in a developer image and the modem's signal work. The prompt appears by itself at the start; *Later* closes it, apps then open, and *Unlock* in the status bar brings it back. A wrong passphrase gives a message and another try; the right one mounts the data without a restart. After a crash of the compositor or the supervisor the prompt returns if the data is locked, and doesn't if it is open, and the network comes back. The passphrase is in no log, file or process argument, and every character that the setup accepts can be typed on the phone. The data survives a reboot and `make install-b`. `make setup-data` erases nothing without a typed confirmation, and refuses any partition but `userdata`. | M3 |
| FR-52 | A lock screen with a PIN separate from the disk passphrase, and rate limiting on wrong attempts. | Wrong PINs add an increasing delay, and the session stays locked. | M6 |
| FR-53 | The owner can check that the installed system wasn't changed (T2). | `make verify-phone` reports no difference on an untouched phone except those on its fixed list. It names a changed, an added and a removed file, a changed mode, a changed `boot_b`, and, until M9, a phone whose active slot isn't B. It writes nothing. | M3 |

### Power

| ID | Requirement | Acceptance criterion | Milestone |
|----|-------------|----------------------|-----------|
| FR-60 | Suspend to idle (s2idle) when the screen is off and no wake lock is held. | With the screen off and no wake lock held, the phone suspends within 30 s. | M7 |
| FR-61 | Wake on an incoming call or SMS, the RTC alarm, and the power key. | While suspended, an incoming call rings within 5 s, and an SMS, the RTC alarm and the power key each wake the phone. | M7 |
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
| NFR-01 | Recovery: every build can be undone from the bootloader. | From fastboot, a known-good image boots from RAM with SSH, and can be reinstalled to slot B and boots (decision 24). Recovery doesn't depend on slot A. Nothing ever overwrites the bootloader, `persist`, `modem` or the EFS partitions. SheenOS writes only `boot_b`, `system_b` and, from M3, `userdata` (decision 44). In the partition table, SheenOS changes only `boot_b`'s slot flags and the checksums that cover them (decision 30). The only other change is the bootloader's own: `fastboot set_active b`, which the owner runs in `make flash-b`, may change the slot flags of other A and B entries. M9 has to revise the limit to slot B, because A/B updates also need slot A. A build that boots well keeps booting: the bootloader doesn't give up on slot B. | All |
| NFR-02 | Boot time from power key to home screen. | ≤ 30 s (confirmed by the owner 2026-12-29; measured: 16 to 17 s). The home screen counts when it or the passphrase prompt on it is shown; the time to type and check the passphrase doesn't count. | M2, M3 |
| NFR-03 | Battery life in light daily use. | ≥ 1 day; ≤ 3 %/h with the screen off and suspended (assumption, revisit at M7). | M7 |
| NFR-04 | Memory safety: all own code is Rust; `unsafe` only with a `// SAFETY:` comment. | `make check` passes; every `unsafe` block has a SAFETY comment. | All |
| NFR-05 | Reproducible builds: every upstream source is pinned, except the flaw databases of decision 45, which don't go into the image (layer commits, kernel commit, `Cargo.lock`, `devenv.lock`). | Two builds from the same commit give the same package versions. | All |
| NFR-06 | Supply chain: dependency advisories, licenses and secrets are checked on every push, and the image's C packages at every image build. | CI runs `cargo deny` for every platform we build for (decision 34) and `gitleaks`, and a finding fails the build. `make build` checks the image's C packages for known flaws, and one above the limits of decision 45 without a listed exception fails it (M3). | All |
| NFR-07 | Diagnosability without a shell: the logs explain failures on release images. | `/run/sheen/log`, plus pstore once the device tree supports it, is exportable from settings (M9). From M3: without the modem's firmware, a SIM or a modem the phone boots, SSH works and the log names the cause; and the log holds no phone number, SMS text, IMEI, network name, network password or passphrase. | M1, M3, M9 |
| NFR-08 | Responsiveness: touch to visible response. | Median ≤ 80 ms at 60 Hz (owner, 2026-12-29, changed from the assumed 50 ms; measured: about 70 ms, testing.md check 13). | M2 |
| NFR-09 | Licensing: own code gets a license before any public release; dependencies must be permissive or LGPL/GPL compatible with it. Everything shipped must be free to use and redistribute (owner, 2026-12-23). | `cargo deny check licenses` passes. Release images contain the license texts of what they ship. | Before first release |
