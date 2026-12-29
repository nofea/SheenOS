# SheenOS architecture

Status: Approved 2026-12-07 (decisions 1–15 on 2026-12-06, 16–22 on 2026-12-07, 23 on 2026-12-21, 24–34 on 2026-12-22, 35 and 36 on 2026-12-23, 37–46 on 2026-12-29).
Related: [requirements.md](requirements.md) · [security.md](security.md) · [roadmap.md](roadmap.md) · [testing.md](testing.md)

Codes used in the specs: *FR* and *NFR* are requirements ([requirements.md](requirements.md)), *decision N* is a row in [architecture.md](architecture.md#key-decisions), *T* is a threat ([security.md](security.md#threat-model)), *M* is a milestone ([roadmap.md](roadmap.md)).
A *developer image* has SSH over USB and test tools; a *release image* has neither.

## Overview

SheenOS is a Linux-based daily-driver OS for the Google Pixel 3a (`sargo`: Snapdragon 670, Adreno 615,
4 GB RAM, 64 GB eMMC, A/B partitions). It reuses the mainline kernel, the firmware and the modem, network and
audio daemons, and owns everything from PID 1 upward: init, the service supervisor, the Wayland
compositor and shell, and the core apps.

System type: embedded plus local software. It is a single-user device with no backend service of its own.

## Key decisions

Never delete a row. Mark a replaced row *Superseded by #N*.

| # | Topic | Decision | Why |
|---|-------|----------|-----|
| 1 | OS type | Own userspace on the mainline SDM670 kernel that postmarketOS uses | Real ownership while staying achievable. A from-scratch kernel on an undocumented Qualcomm SoC is impractical |
| 2 | Goal | Daily driver: calls, SMS, mobile data | |
| 3 | Ownership | Own init and UI on a minimal base; reuse kernel, firmware, modem and audio daemons | Modem bring-up and audio routing are solved problems not worth redoing |
| 4 | Build | Yocto 6.0 "wrynose" LTS (bitbake 2.18 + openembedded-core), pinned with kas | Reproducible images, and A/B update tooling (RAUC/SWUpdate) exists as layers |
| 5 | Language | Rust for all own code | Memory safety in PID 1 and in code that parses SMS and network data |
| 6 | Graphics | Own Wayland compositor and shell on smithay, Mesa freedreno | App isolation, GPU acceleration, runs existing Wayland apps |
| 7 | Telephony | ModemManager (+ qrtr, rmtfs, tqftpserv, pd-mapper) over D-Bus via zbus | Known to do SMS and data on sargo. Call audio is an open problem (pmaports #3044). *Note 2026-12-29: the kernel has its own QRTR name server and pd-mapper, so those two programs aren't shipped* |
| 8 | Updates | Signed A/B slot images with boot-count fallback | A bad build can't leave the owner without a phone |
| 9 | Data | Read-only signed rootfs; LUKS2 (argon2id) data partition with a passphrase at boot; separate lock-screen PIN | The bootloader stays unlocked, so encryption is the only protection for a stolen phone. The data partition moved to M3 (decision 44) |
| 10 | Apps | Core apps (dialer, SMS, contacts, settings) in the OS image; everything else Flatpak on the data partition | Emergency calls never depend on a Flatpak update |
| 11 | App toolkit | GTK4 + libadwaita via gtk-rs | Adaptive mobile widgets, matches Flathub apps |
| 12 | Init | Tiny PID 1 (`sheen-init`) plus own supervisor (`sheen-supervisor`, TOML service files) | A supervisor bug restarts the supervisor instead of panicking the kernel |
| 13 | Power | s2idle suspend; wake on modem IRQ, RTC or power key; D-Bus wake locks | Full-day battery |
| 14 | Dev access | USB-network SSH, key only, in dev images only | See [security.md](security.md#pending-decisions) |
| 15 | Repo | Monorepo: `meta-sheenos/` Yocto layer + `rust/` workspace + `services/` + `docs/specs/` | One commit describes one OS state |
| 16 | Host toolchain | devenv (Nix), pinned by `devenv.lock` and `rust-toolchain.toml`; Yocto runs inside `kas-container` with podman | One tool list for every machine; Yocto's host dependencies stay off the host |
| 17 | CI | GitHub Actions runs `make check` in a podman image built from the same devenv files (`ci/Containerfile`). The full image build stays local | CI and local checks can't drift. A Yocto build (≈100 GB, hours) doesn't fit hosted runners |
| 18 | Kernel source | *Superseded by #28.* sdm670-mainline tag `sdm670-v6.11.3` with pmaports' config, pinned to the tag commit (shallow git fetch) | The exact kernel and config pmOS boots on sargo. Upgrade to the 7.x tags right after M1 exits (see Open items; trigger wording settled by the owner 2026-12-21) |
| 19 | Kernel command line | Forced in the kernel config (`CONFIG_CMDLINE_FORCE`); the boot image carries none | The Pixel bootloader appends Android's `root=`/`skip_initramfs`, and the kernel would act on the last `root=`. Delegated decision |
| 20 | Service cgroups | Each service joins `/sys/fs/cgroup/<name>` between fork and exec, through a `cgroup.procs` fd the supervisor opened | Nothing a service forks can escape its cgroup. Simpler than `clone3`, which std doesn't expose. Delegated decision |
| 21 | Distro features | `INIT_MANAGER = "sheen"` (own include in `meta-sheenos`) and `DISTRO_FEATURES_DEFAULTS = ""`; `DISTRO_FEATURES` lists every feature explicitly | oe-core wrynose defaults to systemd + usrmerge plus x11, bluetooth, ptest and more, which pulled systemd into a system that doesn't use it. Delegated decision |
| 22 | Dev rootfs mount | Read-write until M6; `sheen-init` remounts `/` read-only at shutdown. Decision 9's read-only rootfs arrives with dm-verity at M6 | dropbear must generate and keep its host key on the phone. A build-time key would put a private key in every artifact, and a per-boot key on tmpfs teaches ignoring host-key warnings. Chosen by the owner |
| 23 | Installing the rootfs | The build also makes a RAM-boot image (`-ramboot.img`: same kernel, the whole rootfs as a cpio.gz ramdisk). `fastboot boot` runs it without writing anything, and `scripts/install-system-b.sh` writes the ext4 image raw to `system_b` over SSH and reads it back to verify. The bootloader flashes only `boot_b` | The bootloader refuses to flash `system_b` ("Partition should be flashed in fastbootd", 2026-12-21), and fastbootd would write it as a logical partition, not the raw ext4 that `root=PARTLABEL=system_b` mounts. The RAM boot also tests the whole OS without flashing. Its dropbear host key changes every boot, so the installer alone skips host-key checking (link is a direct USB cable). Chosen by the owner |
| 24 | Recovery | Recovery is fastboot: RAM-boot a known-good image, then reinstall slot B from it. It doesn't depend on slot A, and postmarketOS is no longer the fallback. A tested set of images is kept outside the build output, in `~/.local/share/sheenos/known-good/<rootfs timestamp>` (steps in [testing.md](testing.md#recovery)). *Note 2026-12-29: the sets from M1 are lost; `20261229110922` is the known-good set since the M2 checks passed* | Slot A turned out to hold stock Android that doesn't boot, not postmarketOS (2026-12-22), and the owner doesn't need postmarketOS. The RAM boot and reinstall were proven the same day. Trade-off accepted by the owner: no second system boots by itself, so recovery needs the PC and a cable. Automatic fallback arrives with M9 (FR-71) |
| 25 | Shell process | The mobile shell (home screen, launcher, status bar) is a module inside the `sheen-compositor` process, drawn by the compositor itself; it is not a Wayland client | One service, the least latency for NFR-08, no privileged shell protocol to restrict, and the M6 lock screen can't be bypassed by crashing a client. Trade-off accepted by the owner: a shell bug takes down the compositor and the open apps, and the shell doesn't use GTK. Chosen by the owner 2026-12-22 |
| 26 | GPU firmware | Packaged in M2, GPU files only: the signed `a615_zap` blob from `TheMuppets/proprietary_vendor_google_sargo` at the commit pmaports pins, plus the Adreno files oe-core's `linux-firmware` packages. All other firmware stays in M3 | The Adreno 615 can't start without the signed zap shader, so FR-20 depends on it. The blob is proprietary: fetched at build time with a checksum, never committed. Sharing built images publicly needs a licensing check first. Chosen by the owner 2026-12-22 |
| 27 | Device manager | eudev (oe-core recipe) as a supervised root service: loads kernel modules, sets device permissions and feeds libinput. The display, GPU and touch drivers stay modules. `sheen-compositor` runs as its own non-root user with access only to the display and input devices | libinput needs udev, and M3 and M4 have devices to manage too. Drivers built into the kernel would ask for GPU firmware before the rootfs is mounted. Trade-off accepted by the owner: one more root daemon written in C, and some boot time. Chosen by the owner 2026-12-22 |
| 28 | Kernel source (7.x) | sdm670-mainline tag `sdm670-v7.3.7`, pinned to its commit, with the config pmaports ships for that version plus `sheen.cfg` | Same approach as decision 18, on a newer kernel: pmaports packages 7.3.7 for sargo (checked 2026-12-22). The 6.11.3 images stayed the recovery set until 7.x passed the M1 checklist (now decision 24). The owner chose the move and the tag on 2026-12-22; the config source follows decision 18 |
| 29 | App user and launching | Apps run as their own non-root user, separate from the compositor's. A small root service, the app launcher, does only this: the compositor asks it over a local socket to start an installed app by its ID, and it starts that app as the app user | A non-root compositor can't switch users, and apps sharing its user could read touch input and the screen. The supervisor stays unchanged in its role. The launcher accepts only IDs from the root-owned app list, never a command line, and only the compositor's user can reach its socket. Trade-off accepted by the owner: one more root process to maintain. Chosen by the owner 2026-12-22 |
| 30 | Marking the slot good | Once per boot, the `boot-good` service sets slot B's "successful" flag with `qbootctl` 0.2.2, pinned to its commit. A good boot means: `/` is `system_b` (so never in a RAM boot), and the services named in the service file ran for 30 s without a restart. Since 2026-12-29 those are the compositor, and dhcpd and sshd in developer images only (named after `--dev`). A service that is missing or whose file is broken counts as not running, so the slot stays unmarked. Consequence: a display fault alone now keeps a new install unmarked, and after about three boots the phone stops in fastboot, although SSH works. It can't tell a kernel from `boot_b` from the same image started with `fastboot boot`, so `-boot.img` must only be flashed, never RAM-booted. The tool is patched to look for partitions only in `/run/sheen/boot-slot`, where the script links just `boot_a` and `boot_b` | Without the flag the bootloader gives up on the slot after about three boots and stops in fastboot (seen 2026-12-22). postmarketOS uses qbootctl on sargo. The tool normally handles every `_b` entry, and has a bug that flips the "unbootable" flag on all of them if the slot is marked unbootable; the private directory keeps it to `boot_b`. Trade-off accepted by the owner: a small third-party C program that runs as root and writes the partition table. Chosen by the owner 2026-12-22; the definition of a good boot and the patch are delegated decisions |
| 31 | VM test | `make vm-test` boots the built image in QEMU (`virt` machine, emulated ARM64) before it goes on the phone. It uses the phone's own kernel and throwaway copies of the rootfs with a few files changed: a VM version of `usb-gadget.sh`, because the VM has a virtio network card and no USB, a test service, a test app, and in one VM a `boot-good` that doesn't watch the compositor (2026-12-29; list in testing.md). No display. It has a touchscreen, whose driver (`VIRTIO_INPUT`) is in the kernel only for this (2026-12-23). It runs locally after `make build`, never in CI, and QEMU sits in its own devenv profile so the CI image stays small | It finds a broken init, supervisor, service or image in minutes, without a phone session. It can't show that the bootloader, the device tree or any phone hardware works, so a VM pass never ticks an on-device check. The VM gets only disk image files, never a disk of the PC, and its SSH port listens on `127.0.0.1` only. A display in the VM is decided after the compositor's design. Chosen by the owner 2026-12-22 |
| 32 | Wayland socket | Apps connect to one shared socket, `/run/services/compositor/wayland-0`. A new service-file setting, `runtime_dir_group`, makes the supervisor create `/run/services/<service>` before every start: owned by the service's user, with the named group, mode `2750`, always empty. For the compositor the group is `app`, the app user's own; the socket has mode `0660` and gets that group from the directory. The service learns the path from `XDG_RUNTIME_DIR`. The compositor accepts only connections whose peer credentials show the app user | It's how desktops do it: every Wayland program works, and Flatpaks can use it in M8. Apps can connect without being in the compositor's group, which owns the display and input devices, and can't add, replace or delete the socket. Emptying the directory at every start removes a dead socket after a crash of the compositor or the supervisor. The path comes from the service's name, so a service file can't point anywhere else. Trade-offs accepted by the owner: anything running as the app user can connect, the compositor has to work out which app a connection belongs to, and the supervisor gets a new setting. Chosen by the owner 2026-12-22 over a private connection per app; the directory layout and modes are delegated decisions |
| 33 | Compositor library | smithay 0.7.1 from crates.io, default features off, with only `backend_drm`, `backend_gbm`, `desktop`, `renderer_gl` and `wayland_frontend` (plus `backend_libinput` and `backend_udev` for input, added 2026-12-23). It brings in about 85 crates, all of them in `sheen-core-crates.inc`. `cargo deny` ignores one advisory, RUSTSEC-2026-0196 (cgmath, unmaintained), and allows the ISC license. `backend_session` stays off: the compositor opens its devices itself, with access from udev rules. It has its own recipe, so PID 1's package doesn't depend on the graphics libraries | It's the newest release, and decision 6 already names smithay. Its next release drops cgmath; taking the unreleased code would mean allowing git sources. A session library would need a seat daemon. Trade-off accepted by the owner: one unmaintained maths crate until then (security.md *Accepted risks*). Chosen by the owner 2026-12-22; the feature list and the separate recipe are delegated decisions |
| 34 | Platforms the dependency check covers | `cargo deny` checks only the crates used on the platforms we build for: `aarch64-unknown-linux-gnu` (the phone; Yocto's own name for it is `aarch64-oe-linux-gnu`) and `x86_64-unknown-linux-gnu` (the PC and CI). A new build target must be added to `[graph]` in `rust/deny.toml` | `Cargo.lock` lists crates for every platform. `slotmap` failed the license check although only web browsers use it, and the owner didn't want a license exception for a crate that is never built. Trade-off accepted by the owner: advisories and licenses of crates used only on other platforms are no longer reported. Chosen by the owner 2026-12-22. Since 2026-12-23 the license of `slotmap`, Zlib, is on the allowed list, because `foldhash` has it and is built for the phone through decision 35 |
| 35 | Text library and font | The shell draws its texts with `parley` 0.13.0 (only the feature `std`), which places the letters, and `swash` 0.2.11 (`std` and `render`), which draws them. The font is Liberation Sans Regular 2.1.5, unmodified, from the package `liberation-sans-regular`. The shell loads this one file and never looks for other fonts. A missing or damaged font is a message in the log, and the shell runs without texts. A text is cut to 64 characters, and control characters become spaces | Owner's requirements: free to use and redistribute (NFR-09), and an unmaintained dependency isn't an option, neither directly nor through another crate. The libraries are MIT or Apache-2.0, what they pull in passes `cargo deny` without a new exception, and the font is OFL 1.1 with its license text in the image. They handle mixed-direction text, complex scripts and several fonts (tried on the PC); showing more scripts means adding fonts, and colour emoji also needs a change in `text.rs`. `cosmic-text`, chosen earlier that day, was dropped before it was committed: it needs `ttf-parser`, which is unmaintained (RUSTSEC-2026-0192). Trade-offs accepted by the owner: 42 new crates in a process that must not crash, and staying on parley 0.13.0 until Yocto's Rust reaches 1.96, which 0.14.0 needs. Chosen by the owner 2026-12-23 |
| 36 | App list | Each app has one TOML file in `/etc/sheen/apps`, owned by root, with the name to show and the exact program to run. The file name is the app's ID. It is parsed as strictly as the service files, with the same library, and `make apps-check` validates it. The compositor reads the names, the launcher the programs | The launcher runs as root (decision 29), so it should interpret as little as possible. The files can't name a user: every app runs as the app user. Trade-off accepted by the owner: Flatpak apps come with `.desktop` files, so M8 needs an extra step to read those. Chosen by the owner 2026-12-23 over `.desktop` files for all apps |
| 37 | Keeping the time | `make set-clock` sends the PC's time over SSH. `clock.sh` sets the clock and stores one line in `/var/lib/sheen/clock`, owned by root: the time, and what the RTC read then. The line is written to a new file and renamed, so a power loss never leaves half of one. Setting the clock deletes the old line first: if storing the new one fails, the clock is unset at the next boot instead of wrong. At boot the run-once root service `clock` adds what the RTC has counted since, sets the clock and stores the new pair. If the RTC reads less than the stored value, it lost power: the file is deleted and the clock stays unset | Linux can read the phone's RTC but not set it, so without this the clock starts in 1970 at every boot. A service of its own can't hold up the screen when it fails. Trade-offs accepted by the owner: a reset of the RTC goes unnoticed if it has already counted past the stored value by the next boot, which gives a wrong time, and the time must be set again after each `make install-b`, which replaces the root filesystem. Network time (M3) corrects the clock later. It relies on the RTC counting while the phone is off, which it does (2026-12-29, testing.md). It loses about 3.5 s a day, and the phone's time with it. For the VM test the kernel gets the driver of QEMU's clock chip (`RTC_DRV_PL031`), which the phone doesn't have. Chosen by the owner 2026-12-29 over doing it in `devices` and over waiting for M3 |
| 38 | D-Bus daemon | One system bus: `dbus-daemon`, from oe-core's `dbus` recipe, as a supervised service with its own user. Only the supervisor starts services: the files with which `dbus-daemon` would start programs by itself aren't installed. Every user can connect, but the policy denies by default, in both directions: a user that isn't named can neither call a service nor receive its signals. Our policy files replace the ones that come with the packages, and `traditional-activation` (a setuid helper) is off. A session bus for apps is decided in M5 | The specs named dbus-broker before, but its launcher needs systemd 230 or newer and its recipe requires the `systemd` distro feature, which decision 21 rules out. Both use the same policy files, so changing later is cheap. A program started by the bus would have no cgroup of its own and could start before the firewall. ZeroMQ was considered and can't do this job: ModemManager and the Flatpak portals only offer D-Bus interfaces, and it has no central policy. Trade-off: older C code, slower than dbus-broker, which doesn't matter at a phone's message rates. Chosen by the owner 2026-12-29; the rules for starting and access are delegated decisions (tightened after the spec review) |
| 39 | Network management | NetworkManager manages Wi-Fi and mobile data: addresses, routes, DNS, the choice between the two, and saved networks. `wpa_supplicant` is its Wi-Fi backend, ModemManager its modem backend, `mobile-broadband-provider-info` its APN list. Built without systemd, polkit, ppp and Bluetooth, with `auth-polkit=root-only`, so only root may use it until M5 decides about the settings app. It never manages `usb0`. The recipes come from meta-openembedded (`meta-oe`, `meta-python`, `meta-networking`), pinned in `kas/sargo.yml` | ModemManager connects the modem but doesn't set addresses or DNS, so something has to. NetworkManager has a D-Bus interface that the settings app can use. Its documentation calls the iwd backend experimental, and the phone's Wi-Fi driver has reported association failures of its own. `usb-gadget.sh` sets up `usb0`, and SSH over it is the way in when something breaks. Trade-off accepted by the owner: two more C daemons with network privileges. Chosen by the owner 2026-12-29 over iwd as backend and over iwd with a service of our own; the build options, layers and access rule are delegated decisions |
| 40 | Network time | chrony with NTS (authenticated NTP), four public servers, of which three must agree within a second. One root service, `network-time`, runs `chronyd -Q`, which only measures; `chronyd` drops to its own user by itself. The service checks the result and passes it to `clock.sh`, which sets and stores the time as in decision 37. It looks for a default route every minute, measures within 5 minutes after one appears, waits longer after each failure (up to an hour; a new connection ends the wait), and then measures once a day. It refuses a time before the image's build date (a file made by the build) or more than 20 years after it. While the clock is unset, the certificate date check is skipped for that measurement (`nocerttimecheck`); otherwise never. *Unset* means what it means for the status bar: the clock reads a year before 2026. A clock so wrong that the certificates look invalid stays wrong until `make set-clock` | Network time is untrusted input that is stored and restored at every boot. Plain NTP can be forged by anyone on the same Wi-Fi, and the operator's time isn't authenticated. chrony can only limit how far one update moves the clock, not to which date, so the limits need a step of our own; that step then applies every rule. The clock drifts about 3.5 s a day, so once a day is enough. `make set-clock` and the stored time keep their own limit (not before 2026). Trade-offs: the servers see the phone's IP address, and while the clock is unset, someone with an expired certificate and its key could give a wrong time within the limits. chrony with NTS was chosen by the owner 2026-12-29; measuring only, the numbers and the schedule are delegated decisions |
| 41 | Modem and Wi-Fi firmware | Packaged in `firmware-google-sargo` from the sources and commits pmaports pins (`TheMuppets/proprietary_vendor_google_sargo` and `flamingradian/firmware-google-sargo-modem`), fetched at build time with checksums, never committed. The partitions `modem_a` and `modem_b` aren't used. `rmtfs`, which serves the EFS data to the modem, always runs read-only (`-r`), and a step before it sets the four EFS partitions (`modemst1`, `modemst2`, `fsg`, `fsc`) read-only in the kernel; if that fails, no modem service starts (NFR-01). `make save-phone` copies the four to the PC, with checksums, before any M3 image runs | Every build has a known firmware version. The specs disagreed: this file said the firmware is read from the partitions, the roadmap said it is packaged. Trade-off accepted by the owner: more proprietary files in the image, so whether they may be redistributed must be settled before a public release (M9, NFR-09). The copy holds the phone's identity, so it stays private, and writing it back would need a procedure of its own, approved by the owner. Chosen by the owner 2026-12-29 |
| 42 | Firewall | A fixed nftables ruleset, loaded before any network but USB starts. Incoming packets are dropped on every interface except loopback and, in developer images, `usb0`; replies and what address setup needs (DHCP, ICMPv6 neighbour discovery and router advertisements) are allowed. Nothing is forwarded. If the rules can't be loaded, Wi-Fi and mobile data don't start | Linux accepts packets for the USB address 172.16.42.1 on other interfaces too, so SSH in a developer image could be reached from the same Wi-Fi. Mobile data can give the phone a public IPv6 address. A service that listens by mistake must not be exposed (T15). Chosen by the owner 2026-12-29 over stricter settings without a firewall |
| 43 | Signal for the status bar | A small Rust service, `sheen-telephony`, with its own user, is the only program of ours that uses ModemManager in M3. It turns the modem on and selects the SIM as the place for SMS, each time ModemManager starts, and passes the signal level and the registration state, nothing else, to the compositor over a local socket in its runtime directory (decision 32). The compositor may use no service on the bus | D-Bus policy can't tell which property is read, and ModemManager offers the signal, the IMEI, the phone's numbers and SMS texts through the same call. The compositor handles input from every app (T11), and a fault in a bus library there would close them all. ModemManager leaves a modem off until a client turns it on; NetworkManager would, but only starts after the passphrase. Trade-off accepted by the owner: one more process and a small protocol. Chosen by the owner 2026-12-29 over reading the bus in the compositor; turning the modem on there is a delegated decision |
| 44 | Encrypted data partition | `userdata` becomes a LUKS2 (argon2id) partition with ext4, and moves from M6 to the start of M3. The compositor's shell asks for the passphrase with a small keyboard of its own and sends it over a local socket to a root service, `data`, which opens the partition with cryptsetup and mounts it at `/data` (`nosuid,nodev`). Everything else, including the modem and SSH, starts without it; services that need saved data start after `data`. In a RAM boot `userdata` is never opened and `/data` is empty and in RAM. `make setup-data`, run by the owner, erases and encrypts `userdata`, after a confirmation, on the installed system only. There is no recovery key: a forgotten passphrase means the data is lost | From M3 the phone stores Wi-Fi passwords, and anyone who holds it can boot their own code. The owner didn't want them unencrypted until M6. The prompt is in the shell so that no app can cover it, read it or get around it (decision 25), and it needs no initramfs. The old postmarketOS install in `userdata` is given up. Trade-offs: M3 grows, and `userdata` is the third partition SheenOS writes (NFR-01). Chosen by the owner 2026-12-29 over accepting the risk until M6, over a passphrase typed over SSH, and over moving all of M6. The owner also chose that the prompt can be closed (*The passphrase prompt*). The socket, `/data` and the RAM-boot rule are delegated decisions |
| 45 | Known flaws in the C packages | `make build` has oe-core's `sbom-cve-check` write a report on the image, and a step of our own reads it and fails: on a flaw with a CVSS score of 7.0 or higher in a package that handles radio or network data (the kernel's network and Wi-Fi code included), on 9.0 or higher in any other, and on an unscored flaw in the first group. An exception list in the layer can name a flaw with a reason and a date. The rest is in the report, which the agent sums up for the owner before each phone install. `make keep-images` refuses images that failed. The flaw databases are the one source that isn't pinned: each build takes the newest, at most 7 days old. The layer pins, the kernel, the firmware and our own recipes' sources are refreshed at the start of every milestone, and earlier when the check fails | `cargo deny` sees only Rust crates, and pinned sources don't get fixes by themselves. oe-core's class only warns, and its pinned databases would age. An attack from the same Wi-Fi typically scores 8.8, so one limit of 9.0 would miss what M3 adds. Trade-offs accepted by the owner: an exception list to maintain, above all for the kernel, and that the same commit can pass today and fail later (package versions stay the same, NFR-05). Chosen by the owner 2026-12-29 over a report that doesn't fail; the limits and the exception for the databases are delegated decisions |
| 46 | Service privileges | A fixed floor for every service, root ones included: `no_new_privs`; no capability except those its file lists in `capabilities`; no QRTR socket (`AF_QIPCRTR`, a small seccomp filter that also refuses every system-call table but arm64's) unless its file has `modem_socket = true`; no start without its cgroup. `write_paths` lists the folders a service may write to, enforced with Landlock; `make services-check` demands it for every service that reads radio or network data and runs as root. The limits pass on to child processes, so apps have the launcher's and an SSH session has `sshd`'s; neither of the two may have `modem_socket`. `capabilities = ["all"]` is accepted only for developer services. The kernel is built without io_uring, which would get around the filter. A udev rule gives all disk nodes to an account of their own, mode `0600`, so that only services with `dac_override` (`data`, `efs-guard`, `boot-good`, the developer's shell) and `rmtfs`, for its four partitions, can open them | The M3 daemons are C programs that parse radio data, and until now a service was either full root or an ordinary user. The kernel lets any program talk to the modem over QRTR, which gets around the D-Bus policy (T17). Until M6 the rootfs is writable, so without folder limits a hijacked root daemon could change service files and be full root at the next start. Trade-off accepted by the owner: the folder lists take trial and error on the phone and can break with an update. Chosen by the owner 2026-12-29: first the floor without folder limits, then with them, once the spec review had shown what is left without; the names of the settings, io_uring and the disk rule are delegated decisions |

## Components

```mermaid
flowchart TB
  subgraph Device["Pixel 3a (trust boundary: physical device)"]
    BL["Android bootloader (unlocked, not ours)"]
    K["Linux 7.3 sdm670-mainline"]
    subgraph RootFS["Rootfs (system_b), read-only from M6"]
      INIT["sheen-init (PID 1)"]
      SUP["sheen-supervisor"]
      subgraph Services["Supervised services (one cgroup each)"]
        UDEV["eudev (M2)"]
        LAUNCH["sheen-launcher (M2)"]
        GAD["usb-gadget (dev)"]
        DHCP["udhcpd (dev)"]
        SSH["dropbear (dev)"]
        GOOD["boot-good (once per boot, M2)"]
        CLOCK["clock (once per boot, M2)"]
        DBUS["dbus-daemon (M3)"]
        MM["ModemManager (M3)"]
        QC["efs-guard, rmtfs, tqftpserv (M3)"]
        TEL["sheen-telephony (M3)"]
        UNLOCK["data (M3)"]
        NM["NetworkManager + wpa_supplicant (M3)"]
        FW["firewall (once per boot, M3)"]
        TIME["network-time: chrony (M3)"]
        PW["PipeWire + WirePlumber (M4)"]
        COMP["sheen-compositor + shell (M2)"]
      end
      APPS["Core apps: dialer, messages, contacts, settings (M5)"]
    end
    DATA[("userdata: LUKS2 (M3): saved networks; home (M5), Flatpaks (M8)")]
  end
  PC["Developer PC (dev images only)"]
  NET(["Cellular / Wi-Fi networks (untrusted)"])

  BL --> K --> INIT --> SUP --> Services
  COMP -- "app ID, local socket" --> LAUNCH --> APPS
  APPS -- Wayland --> COMP
  MM -- D-Bus --> DBUS
  NM -- D-Bus --> DBUS
  TEL -- D-Bus --> DBUS
  COMP -- "signal, local socket" --> TEL
  COMP -- "passphrase, local socket" --> UNLOCK --> DATA
  NM --> DATA
  MM --- QC
  MM -- QRTR/QMI --> NET
  NM -- Wi-Fi --> NET
  TIME -- NTS --> NET
  PC -- "USB NCM 172.16.42.0/24, SSH key only" --> SSH
  APPS --> DATA
```

| Component | Where | Responsibility |
|-----------|-------|----------------|
| `sheen-telephony` (M3) | `rust/sheen-telephony` | Turns the modem on, reads its signal and registration from ModemManager and passes them to the compositor (decision 43) |
| `sheen-data` (M3) | `rust/sheen-data` | The `data` service, which opens and mounts the encrypted data partition with the passphrase from the shell, and the phone's side of `make setup-data` (decision 44) |
| Third-party daemons (M3) | recipes from the pinned layers, or in `meta-sheenos/` | `dbus-daemon`, ModemManager, NetworkManager, wpa_supplicant, chrony, rmtfs, tqftpserv: *Networking, modem and data* |
| `firewall`, `network-time` (M3) | `services/base`, `meta-sheenos/` | The fixed nftables rules (decision 42); measures, checks and sets the time (decision 40) |
| `sheen-init` | `rust/sheen-init` | PID 1: early mounts, start and restart the supervisor, reap orphans, reboot and power-off. No parsing and no config, because a crash here panics the kernel |
| `sheen-service-spec` | `rust/sheen-service-spec` | Library: typed, validated TOML definitions of services and apps, and dependency ordering |
| `sheen-process` | `rust/sheen-process` | Library: cgroups and output of child processes, for the supervisor and the launcher |
| `sheen-launcher` | `rust/sheen-launcher` | Root service that starts listed apps as the app user when the compositor asks (decisions 29 and 36), `--check` mode for the build host |
| `sheen-supervisor` | `rust/sheen-supervisor` | Takes a single-instance lock (`/run/sheen/supervisor.lock`), loads service files, kills what a crashed supervisor left in the services' cgroups, starts services in order, restarts by policy, cgroups, log capture, `--check` mode for the build host |
| `boot-good` | `meta-sheenos/recipes-sheenos/sheen-boot-good`, `recipes-support/qbootctl` | Marks slot B as successfully booted after a good boot (decision 30) |
| Service files | `services/base`, `services/dev` | One TOML file per service, validated by `make check` and installed to `/etc/sheen/services`. `base` is for every image, `dev` for dev images only; a `base` service never depends on a `dev` one |
| App files | `apps/dev` | One TOML file per app, validated by `make check` and installed to `/etc/sheen/apps` by the app's own package |
| `clock` | `services/base`, `meta-sheenos/recipes-sheenos/sheen-services` | Sets the clock at boot from the RTC and the stored time (decision 37) |
| `udevd`, `devices` | `services/base`, `meta-sheenos/recipes-sheenos/sheen-services` | eudev, and the run-once service that waits until all devices are set up. Services that use a device start after `devices` (decision 27) |
| Yocto layer | `meta-sheenos/` | Machine `sargo`, distro `sheenos`, kernel, boot image class, images, packaging of the Rust workspace |

### Service file format (stored format, versioned by the crate)

```toml
exec = ["/usr/sbin/dropbear", "-F", "-E", "-R", "-s", "-g", "-p", "172.16.42.1:22"]
user = "root"                 # account to run as
after = ["usb-gadget"]        # start once these are ready
restart = "always"            # never | on-failure | always
runtime_dir_group = "app"     # optional: make /run/services/<service> and let this group in
# From M3 (decision 46):
capabilities = ["net_admin"]  # optional: the only root privileges the service keeps
modem_socket = true           # optional: may open QRTR sockets
write_paths = ["/run/example"] # optional: the only folders the service may write to
```
The file name is the service name. Unknown keys are rejected. Limits: name ≤ 32 chars, ≤ 64 exec args,
args ≤ 4 KiB, files ≤ 64 KiB. An `always` dependency counts as ready while it is running. A
`never` or `on-failure` one counts as ready when it has exited successfully, so a daemon that others start after
needs `always`. `devices` also succeeds, with a message in the log, when a device isn't ready after 30 s: one stuck driver
must not keep the screen off.

`runtime_dir_group` is for a service that shares a socket with another account (decision 32). It takes a group name,
checked like `user`, never a path. The directory is emptied and made again before each start, and the service doesn't start
if that fails or the group doesn't exist. The service is not a member of the group.

### App file format (stored format, versioned by the crate)

```toml
name = "Touch test"                  # shown on the home screen
exec = ["/usr/bin/sheen-test-app"]   # the program and its arguments
```
The file name is the app's ID, with the same rule as a service name. Unknown keys are rejected. Limits: name 1 to 64 characters
without control characters, `exec` and file size as for services, 256 files. A bad file is skipped with a message in the log.

### How apps are started

- The compositor connects to `/run/services/launcher/socket` and sends app IDs, one per line of at most 33 bytes. Each answer
  is a line with the app's process ID, or `0` if it can't be started; the log says why.
- The socket belongs to the compositor's group, and the launcher also checks the peer's user. It serves one connection at a time.
- An app runs at most once. Asking for a running app returns its process ID, and the compositor brings its window to the front.
- The app runs as `app` without other groups, in `/`, with only `PATH` and `WAYLAND_DISPLAY` in its environment, and can't
  gain rights through setuid programs (`no_new_privs`). M5 decides what GTK apps need besides that.
- Each app has a cgroup inside the launcher's, `/sys/fs/cgroup/launcher/<ID>`. Without one it isn't started, because it couldn't be
  ended reliably.
- When the compositor's connection ends, the launcher kills all apps: their windows are gone. A launcher that starts kills
  the apps of the one before it, so a crash of either closes the open apps.
- What an app prints goes to the log as `launcher: <ID>: ...`.

### How the compositor shows apps

- Every window covers the whole panel, and the newest one is on top. Only that one is told to draw, so hidden apps use
  no GPU time.
- One layout unit is 3 pixels: apps see a 360 x 740 screen and can draw all 1080 x 2220 pixels of it.
- Apps are told which device draws (the GPU's render node). Mesa needs that, or apps draw with the CPU.
- The GPU draws every frame, and only when something changed. Handing windows straight to the display hardware could
  save power; that is left for M9.
- At most 32 connections are open at once, because running out of file descriptors would take the screen down (T11).
- Popups are closed at once for now. Apps with menus need them in M5.
- A swipe up from the bottom edge goes home; the app stays open behind the home screen. The swipe starts in the lowest
  24 units (about 4 mm) and is complete after 60 units. Apps never get a touch that starts in that strip, and lose all
  other touches when the home screen appears.
- The power key turns the panel off and on. While it is off nothing is drawn, and touches and volume keys do nothing.
- The volume level has 15 steps and is shown for 2 seconds after a key press. It isn't kept across a restart; M4 connects it to the sound.
- The home screen shows when no app does. Its status bar has the time (24-hour clock) on the left and the battery level on
  the right. It looks for changes every 5 seconds while the screen is on. The time is `--:--` while the clock says a year
  before 2026, and the level `--%` when the battery doesn't report one.
- Below the status bar are the apps, four in a row and at most 24, ordered by ID. Each has a tile with the first letter of its name
  (icons can come with the M5 apps) and its name. The tile fades while a finger is on it; lifting the finger there opens the app,
  sliding away doesn't. The list is read once, when the compositor starts.
- Without a touchscreen the compositor still runs, and the log says that none was found.
- If the display fails, the compositor ends with a message and the supervisor starts it again.

### What the compositor knows about a client

The kernel tells it the user, group and process ID of whoever connected (`SO_PEERCRED`). Only the app user is accepted;
root is refused too, so programs started over SSH for a test must run as the app user (testing.md).
The process ID matches the one the launcher reported if the app itself connected. What can't be known:
- **Which app a child process belongs to.** An app may start another program that connects. It counts as unidentified.
- **Whether the connection was passed on.** A process can hand its connection to another one of the same user.
- **Whether the name is true.** The `app_id` and title that a client sends are only claims.

All apps share one user, so they could interfere with each other anyway (decision 29). No security decision may
depend on which app it is: every client gets the same protocols, and none of them is privileged (T11).

## Networking, modem and data (M3)

This is the design for M3. It isn't built yet; the roadmap shows what is.

**Start order.** By service file name:

| Service | Kind | After | User |
|---------|------|-------|------|
| `bus-dir` | once | | root: makes `/run/dbus` for the bus user |
| `dbus` | always | `bus-dir` | its own |
| `bus-ready` | once | `dbus` | its own; waits, with a time limit, until the bus answers |
| `efs-guard` | once | `devices` | root: sets the EFS partitions read-only in the kernel |
| `tqftpserv` | always | `efs-guard` | its own, modem socket |
| `rmtfs` | always | `efs-guard`, `tqftpserv` | its own if that works, modem socket |
| `modemmanager` | always | `rmtfs`, `bus-ready` | its own if that works, modem socket, few capabilities |
| `telephony` | always | `bus-ready` | its own |
| `firewall` | once | `devices` | root |
| `data` | once | `devices` | root |
| `wpa-supplicant`, `networkmanager` | always | `firewall`, `bus-ready`, `data` | their own if that works, few capabilities |
| `network-time` | always | `networkmanager`, `clock` | root; chrony drops to its own user |

`after` is checked only before a service's first start under a supervisor. A run-once service that fails holds back everything after it, which is
how the firewall rule of decision 42 is enforced. A restart doesn't wait again, and a service that stops doesn't stop the ones after it. **When
the bus restarts,** its clients must therefore connect again or end, so that the supervisor starts them again. After a supervisor crash
every service starts again, so each run-once service must be safe to run twice; the firewall replaces its rules in one step. `clock` ends with success also when the clock stays unset, with
the reason in the log, or `network-time` could never repair it.

So before the passphrase is entered the home screen, SSH, the modem and its signal work, but Wi-Fi and mobile data don't: both keep their
settings in `/data`. `boot-good` doesn't wait for `data`, the modem or a network.

**The modem** is a processor of its own that talks to Linux over QRTR, a local message protocol. Its driver doesn't start it by itself.
`rmtfs -r -P -s` does that (`-s`) and serves it the EFS data, which is its identity, calibration and settings, from the partitions (`-P`), without ever writing
them (`-r`). What the modem writes stays in the memory of `rmtfs` and is lost when `rmtfs` ends. A killed `rmtfs` leaves the modem
running, and a new one would then serve it old data. So a start step of the service stops the modem first, every time, and waits until the kernel reports it `offline`. `tqftpserv` serves
firmware files, among them the one for Wi-Fi. The other two programs that such a phone needs, the QRTR name server and `pd-mapper`, are in our kernel
already, so SheenOS doesn't ship them (decision 7 names them). The first M3 session on the phone has to confirm all this.
Mobile data is turned off by ending its connection, never with `nmcli radio wwan off`, which would turn the whole modem off.

**The signal.** `sheen-telephony` sends the compositor one line per change: `none`, or a level from 0 to 4. The socket works as for the launcher: the
compositor's group, and a check of the peer's user. A closed connection means `none`, and the compositor connects again. The status bar shows five
levels and a separate sign for `none`, left of the battery, at most 10 s after a change.

**The passphrase prompt.** It appears by itself at the start, before an app can be opened. *Later* closes it, and *Unlock* in the status bar brings it back; it
never opens in another way. No app window is drawn above it, and apps get no input while it is open. The home swipe does nothing there. The power key turns the screen off and clears what was typed. An app can still draw a
copy inside its own window (T19).

**The passphrase** has 12 to 128 printable ASCII characters. One rule in one place, used by the shell's keyboard, the service and the setup; a host test proves that every
allowed character has a key. It is never an argument, never in a file, never logged, and is wiped from memory after use.

**The `data` service** takes the passphrase on its local socket (the compositor's group, and a check of the peer's user), one attempt at a time. It answers each
attempt with `open`, `wrong` or `failed`. Its state is in a file that only root can write, `/run/sheen/data`, so a restarted shell knows it too:

| State | Meaning | The service | The shell |
|-------|---------|-------------|-----------|
| `locked` | waits for a passphrase | keeps running | prompt |
| `open` | `/data` is mounted | ends with success; also at once if it finds the right mount already there, after a crash | no prompt |
| `ram` | RAM boot: `/data` is empty and in RAM | ends with success | no prompt |
| `not-set-up` | `userdata` has no LUKS header | keeps running, looks again every few seconds | says so |
| `failed` | the partition opens but can't be mounted, or its header is damaged | keeps running; names the cause in the log | says so |

At shutdown, once all processes are gone, `sheen-init` unmounts the fixed path `/data` before it remounts `/` read-only; if it isn't mounted, that is no error.

**`make setup-data`** erases and encrypts `userdata`. It talks only to the installed system, with the host key checked, and refuses a RAM boot, any other partition and an
open `/data`. The passphrase is typed twice on the PC without echo and goes straight to the program on the phone that uses it. argon2id uses at least 512 MiB
and takes about 2 s on the phone. There is no recovery key and no copy of the header; M5 decides about both, before messages are stored.

**`make verify-phone`** (T2) boots the kept images that are installed, from RAM, and compares:
- the partition tables with the saved ones, where only slot flags and checksums may differ, and slot B must be the active one;
- `boot_b` with the kept image, and `boot_a` with its saved copy;
- `system_b`, mounted read-only without journal recovery, with the kept rootfs, in both directions: path, type, owner, mode, link target, attributes and content.

A short fixed list names what may differ, such as the SSH host key and the stored time. Anything else means: don't type the passphrase. Then, by kind:
- a partition table that differs: write nothing, don't reboot, ask the agent;
- `boot_a`: ask the agent;
- `boot_b` or `system_b`, or an active slot other than B: reinstall slot B (`make install-b`, `make flash-b`).

**What is kept, and where.** A new item needs a line here. Until M6 the rootfs is writable, unencrypted and replaced by `make install-b`.

| State | Place | Must be there before the passphrase | Survives `make install-b` |
|-------|-------|------------------------------|---------------------------|
| Saved networks, and NetworkManager's own state (leases, seen access points, its key) | `/data/system`, root only | No | Yes |
| Runtime files (`resolv.conf`, sockets, wpa_supplicant) | `/run` | Yes | No |
| Stored time (decision 37) | `/var/lib/sheen/clock` on the rootfs; not secret, checked when read | Yes | No |
| SSH host key, developer images (decision 22) | rootfs | Yes | No |
| SMS | on the SIM until M5, because the modem's own memory is lost at a reboot; not encrypted, and a full SIM takes no more | No | Yes |

User IDs aren't fixed yet, so only root's files go to `/data` until M5 decides about that.

## Boot chain (M1 and M2 services; M3 above)

```
Android bootloader (unlocked)
  -> boot_b: Android boot image v0, Image.gz with sdm670-google-sargo.dtb appended, empty ramdisk
  -> kernel, forced cmdline: root=PARTLABEL=system_b rootfstype=ext4 rootwait rw init=/sbin/init
     console=ttyAMA0 (only the VM has it) console=tty0
     (the empty ramdisk has no /init, so the kernel mounts root=. RAM boot, decision 23: the ramdisk
      holds the rootfs and the kernel runs its /init -> /sbin/init instead)
  -> /sbin/init = sheen-init (PID 1): mounts /proc /sys /dev /run /tmp, cgroup2
  -> /usr/sbin/sheen-supervisor -> /etc/sheen/services/*.toml
       usb-gadget (runs once) -> udhcpd, dropbear (key only)
       udevd -> devices (runs once) -> clock (runs once, decision 37)
                                 -> sheen-compositor -> boot-good (runs once, decision 30)
       sheen-launcher (waits for the compositor's requests, decision 29)
```
Boot image layout comes from pmaports `device-google-sargo/deviceinfo`: page size 4096, base 0,
kernel offset 0x8000, ramdisk offset 0x1000000, tags offset 0x100, appended DTB. The bootloader needs a
ramdisk: given an image without one, it silently boots the other slot instead (2026-12-21), so `boot.img`
carries an empty cpio archive.

## Partition layout

| Partition | Use now | Use later |
|-----------|---------|-----------|
| `boot_a`, `system_a` | Stock Android 12 that no longer boots; unused, and not a fallback (decision 24) | SheenOS slot A (M9) |
| `boot_b`, `system_b` | SheenOS dev image (ext4 rootfs) | SheenOS slot B |
| `userdata` | An old postmarketOS install, unused | Encrypted data partition from M3, once the owner runs `make setup-data`, which erases it (decision 44) |
| `vbmeta_*`, `modem_*`, `persist`, EFS, bootloader | never written | never written (NFR-01). `rmtfs` reads the EFS partitions, read-only (M3); the modem firmware comes from a package (decision 41) |

`system_a`/`system_b` are the retrofit dynamic-partition "super" halves (`mmcblk0p68/69`). The bootloader's
fastboot refuses to write them (verified 2026-12-21), so `system_b` is written raw from a RAM-booted
SheenOS (decision 23). That overwrites slot B's dynamic-partition metadata, which only Android uses.

Slot A, checked on the phone 2026-12-22: `boot_a` holds stock Android 12 (2022-05 patch level). Selecting
slot A ends in Android recovery ("No command"), likely because `system_b`, half of Android's shared super
partition, was overwritten. postmarketOS is installed in `userdata`, with its own boot and root partitions.
Its boot image was probably in `boot_b` and replaced on 2026-12-21 (inferred, not proven). An earlier version
of this section wrongly said that postmarketOS was on `boot_a`.

## Data flow

- **Logs:** service stdout/stderr and lifecycle events go to the logbook thread, then `/run/sheen/log`
  (tmpfs, rotated at 1 MiB with one older copy). The supervisor also copies the kernel's own messages of level "error"
  or worse from `/dev/kmsg`, as `kernel: [<kernel time>] ...`, because only the kernel knows, for example, that the GPU's
  firmware is missing. After a supervisor crash they appear a second time, with the same kernel time. At most 100 are copied at
  once and then one a minute, so a driver that repeats an error can't push the rest out of the log; a line says when the limit is
  reached. From M9 settings can export them (NFR-07).
- **Time:** the PC's time goes to the clock and to `/var/lib/sheen/clock`; at boot, that file and the RTC give the time
  (decision 37). The time zone is `DEFAULT_TIMEZONE` in `sheenos.conf`, by default `Asia/Kolkata`; a name that isn't a zone
  fails the build (`tzdata.bbappend`). The data comes from oe-core's package `tzdata-core`, to which the same file adds the chosen zone.
- **Network time (M3):** chrony measures; the `network-time` service checks the result, sets the clock and stores it for the next boot (decision 40).
- **Telephony (M3+):** `sheen-telephony` reads ModemManager over D-Bus, which talks QMI over QRTR to the modem DSP. How the apps
  of M5 reach it is open (security.md *Pending decisions*).
  SMS and network data are untrusted input (see [security.md](security.md)).

## Development and delivery

```
devenv shell  ──► make check (fmt, clippy, tests, service and app files, shellcheck, actionlint, source pins, cargo-deny, gitleaks)
make ci       ──► the same, inside the podman image ci/Containerfile   ◄── GitHub Actions on every push
make build    ──► kas-container (podman) ──► build/tmp/deploy/images/sargo/{boot.img, rootfs.ext4}
make boot-ram ──► fastboot boot (whole OS in RAM) ──► make install-b (system_b over SSH)
make flash-b  ──► fastboot flash boot_b, set_active b
make setup-data ─► erases and encrypts userdata, run by the owner (decision 44)
make verify-phone ► compares the phone with the kept images, from a RAM boot (T2)
(make keep-images and make save-phone come before the first write. For M3, make save-phone runs from the M2 known-good image,
before any M3 image is booted, also from RAM: testing.md, *M3*)
make set-clock ─► the PC's time to the phone over SSH (decision 37)
```

## Assumptions

| Assumption | Revisit when |
|------------|--------------|
| ~~The bootloader accepts a header-v0 boot image with an appended DTB on slot B~~ Verified 2026-12-21, but only with a ramdisk (see *Boot chain*) | — |
| ~~The unlocked bootloader boots slot B with a stock `vbmeta_b`~~ Verified 2026-12-21 | — |
| ~~No initramfs is needed: eMMC, ext4, USB gadget are built into the kernel~~ Verified 2026-12-21 (empty ramdisk, root from `system_b`) | — |
| ~~`fastboot boot` runs a header-v0 image with the rootfs as its ramdisk~~ Verified 2026-12-21 | — |

## Open items and risks

- **What a hijacked modem or Wi-Fi processor can reach (M3).** Firmware is pinned, but nobody has checked yet whether the kernel and the device tree keep these
  processors out of main memory on sargo. M3 finds out, and the owner decides about the rest (T12).
- **State on a read-only rootfs (M6).** The stored time and the SSH host key are on the rootfs, are needed before the passphrase, and M9 switches
  slots. M6 decides where they go.
- **The kernel always mounts `system_b` (M9).** The root partition is fixed in the kernel (decision 19) and `boot-good` accepts only `system_b`, so
  slot A can't run an update yet.
- **A good boot says nothing about calls (M9).** `boot-good` doesn't look at ModemManager, so automatic fallback would keep an update that breaks
  the phone function. Never require a SIM or a network for it.
- **Kernel compiler.** pmaports builds 7.3.7 with clang; Yocto uses GCC. The options that need clang, Rust or
  pahole drop out of the config, most notably the kernel's control-flow integrity (`CONFIG_CFI`). 6.11.3 never
  had it, so nothing is lost against M1. `sheen.cfg` also keeps `DRM_MSM` and the display clocks
  (`SDM_DISPCC_845`) modules, which pmaports now builds in: without the panel module they would only blank the
  boot console.
- **No pstore.** The sargo device tree reserves the debug region but has no `ramoops` node, so failed
  boots leave no log. If M1 fails silently, add a `ramoops` node to the DT.
- **cmdline force.** It also drops `androidboot.*` arguments, which nothing uses yet. Revisit if a
  driver needs a bootloader-provided argument (for example a panel or serial number).
- **Display clock warnings at boot.** When `msm` loads, the kernel logs "DSI PLL(0) lock failed" and two warnings about
  `dsi0_phy_pll_out_dsiclk` (`clk.c`). Harmless as far as we can tell (kernel source and the 2026-12-22 run): registering
  the display clocks takes over one that the bootloader left on, and that tries to start the PLL before the display PHY is
  set up. The real start later works, and the display runs. The "lock failed" lines are also in `/run/sheen/log`. Look again if the screen fails to come back (it did in M2 check 7).
- **Idle clocks stay on.** The kernel keeps some bus and power clocks up ("sync_state() pending") until the modem, video
  and camera drivers load. No harm in M2; it matters for battery life (M7, NFR-03).
- **`poweroff` on USB power.** With the cable plugged in, the phone shuts down cleanly but is running SheenOS
  again about 15 s later. Probable cause, not proven: USB power wakes it. `androidboot.bootreason` is `reboot`
  either way, so it can't tell the cases apart. Accepted for M1 by the owner (2026-12-22); M7 fixes it.
- **Slot B was never marked successful (fixed by decision 30).** Confirmed as a problem on 2026-12-22: after `make flash-b`, a reboot and a
  power-off, the next power-on stopped in fastboot with `slot-retry-count:b 0`, `slot-unbootable:b yes` and
  `slot-successful:b no`. So about three boots, on any kernel. `fastboot set_active b` resets the counter.
  Decision 30 fixes it: on 2026-12-22 the phone rebooted five times in a row without the count going down. `make flash-b` runs `set_active b`, which clears
  the flag (seen on the phone 2026-12-29), so a newly installed build has to
  prove itself again. Once a build is marked good, a later failure of the same build no
  longer ends in fastboot by itself: use the buttons. Automatic fallback is M9 (FR-71).
- **Backup partition table.** The phone's backup GPT header points at the primary entries (LBA 2), not at the backup
  copy just before it (read 2026-12-22, before SheenOS ever wrote the table). qbootctl follows the header, so that
  copy doesn't get the new flag and no longer matches the header's checksum. Nothing that follows the header notices.
  The bootloader itself does keep that copy in step when it writes the table (seen 2026-12-22).
  Copies of both tables from 2026-12-29, before and after the M2 install, are on the PC in `~/.local/share/sheenos/phone`. They are for comparison only.
- **Without its firmware the GPU is replaced by the CPU.** Mesa falls back to `softpipe` and the compositor keeps running (M2 check 17), so
  `boot-good` would mark such a build as good. The log names both the missing file and the renderer.
- **Touch controller errors.** postmarketOS reloads `rmi_i2c` after I2C errors on sargo. Kernel 7.3.7 showed none in M2, but no boot that was
  checked ran longer than about 9.5 minutes. If touch stops working, look for `rmi4` and `i2c` in `dmesg`, and consider the same reload
  (`reload-rmi-touch` in pmaports). Look again when the phone runs for hours or suspends (M7).
- **License** not chosen yet. Recipes say `CLOSED` and crates are `publish = false` (NFR-09).
- **Firmware** (`firmware-google-sargo`, sources pinned in pmaports) is packaged at M3 (decision 41), except the GPU files (M2, decision 26).
- **Wi-Fi association failures.** A report from March 2025 on the ath10k mailing list has the Pixel 3a refused by an access
  point with code 18 (pmaports #3134). Not checked on our kernel yet; if the phone doesn't join a network, start there.
