# SheenOS architecture

Status: Approved 2026-12-07 (decisions 1–15 on 2026-12-06, 16–22 on 2026-12-07, 23 on 2026-12-21, 24–34 on 2026-12-22, 35 and 36 on 2026-12-23, 37 on 2026-12-29).
Related: [requirements.md](requirements.md) · [security.md](security.md) · [roadmap.md](roadmap.md) · [testing.md](testing.md)

## Overview

SheenOS is a Linux-based daily-driver OS for the Google Pixel 3a (`sargo`: Snapdragon 670, Adreno 615,
4 GB RAM, 64 GB eMMC, A/B partitions). It reuses the mainline kernel, the firmware and the modem and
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
| 7 | Telephony | ModemManager (+ qrtr, rmtfs, tqftpserv, pd-mapper) over D-Bus via zbus | Known to do SMS and data on sargo. Call audio is an open problem (pmaports #3044) |
| 8 | Updates | Signed A/B slot images with boot-count fallback | A bad build can't leave the owner without a phone |
| 9 | Data | Read-only signed rootfs; LUKS2 (argon2id) data partition with a passphrase at boot; separate lock-screen PIN | The bootloader stays unlocked, so encryption is the only protection for a stolen phone |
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
| 28 | Kernel source (7.x) | sdm670-mainline tag `sdm670-v7.3.7`, pinned to its commit, with the config pmaports ships for that version plus `sheen.cfg` | Same approach as decision 18, on a newer kernel: pmaports packages 7.3.7 for sargo (checked 2026-12-22). The 6.11.3 known-good images stay the recovery set until 7.x passes the M1 checklist. The owner chose the move and the tag on 2026-12-22; the config source follows decision 18 |
| 29 | App user and launching | Apps run as their own non-root user, separate from the compositor's. A small root service, the app launcher, does only this: the compositor asks it over a local socket to start an installed app by its ID, and it starts that app as the app user | A non-root compositor can't switch users, and apps sharing its user could read touch input and the screen. The supervisor stays unchanged in its role. The launcher accepts only IDs from the root-owned app list, never a command line, and only the compositor's user can reach its socket. Trade-off accepted by the owner: one more root process to maintain. Chosen by the owner 2026-12-22 |
| 30 | Marking the slot good | Once per boot, the `boot-good` service sets slot B's "successful" flag with `qbootctl` 0.2.2, pinned to its commit. A good boot means: `/` is `system_b` (so never in a RAM boot), and the services named in the service file ran for 30 s without a restart. Since 2026-12-29 those are the compositor, and dhcpd and sshd in developer images only (named after `--dev`). A service that is missing or whose file is broken counts as not running, so the slot stays unmarked. Consequence: a display fault alone now keeps a new install unmarked, and after about three boots the phone stops in fastboot, although SSH works. It can't tell a kernel from `boot_b` from the same image started with `fastboot boot`, so `-boot.img` must only be flashed, never RAM-booted. The tool is patched to look for partitions only in `/run/sheen/boot-slot`, where the script links just `boot_a` and `boot_b` | Without the flag the bootloader gives up on the slot after about three boots and stops in fastboot (seen 2026-12-22). postmarketOS uses qbootctl on sargo. The tool normally handles every `_b` entry, and has a bug that flips the "unbootable" flag on all of them if the slot is marked unbootable; the private directory keeps it to `boot_b`. Trade-off accepted by the owner: a small third-party C program that runs as root and writes the partition table. Chosen by the owner 2026-12-22; the definition of a good boot and the patch are delegated decisions |
| 31 | VM test | `make vm-test` boots the built image in QEMU (`virt` machine, emulated ARM64) before it goes on the phone. It uses the phone's own kernel and throwaway copies of the rootfs with a few files changed: a VM version of `usb-gadget.sh`, because the VM has a virtio network card and no USB, a test service, a test app, and in one VM a `boot-good` that doesn't watch the compositor (2026-12-29; list in testing.md). No display. It has a touchscreen, whose driver (`VIRTIO_INPUT`) is in the kernel only for this (2026-12-23). It runs locally after `make build`, never in CI, and QEMU sits in its own devenv profile so the CI image stays small | It finds a broken init, supervisor, service or image in minutes, without a phone session. It can't show that the bootloader, the device tree or any phone hardware works, so a VM pass never ticks an on-device check. The VM gets only disk image files, never a disk of the PC, and its SSH port listens on `127.0.0.1` only. A display in the VM is decided after the compositor's design. Chosen by the owner 2026-12-22 |
| 32 | Wayland socket | Apps connect to one shared socket, `/run/services/compositor/wayland-0`. A new service-file setting, `runtime_dir_group`, makes the supervisor create `/run/services/<service>` before every start: owned by the service's user, with the named group, mode `2750`, always empty. For the compositor the group is `app`, the app user's own; the socket has mode `0660` and gets that group from the directory. The service learns the path from `XDG_RUNTIME_DIR`. The compositor accepts only connections whose peer credentials show the app user | It's how desktops do it: every Wayland program works, and Flatpaks can use it in M8. Apps can connect without being in the compositor's group, which owns the display and input devices, and can't add, replace or delete the socket. Emptying the directory at every start removes a dead socket after a crash of the compositor or the supervisor. The path comes from the service's name, so a service file can't point anywhere else. Trade-offs accepted by the owner: anything running as the app user can connect, the compositor has to work out which app a connection belongs to, and the supervisor gets a new setting. Chosen by the owner 2026-12-22 over a private connection per app; the directory layout and modes are delegated decisions |
| 33 | Compositor library | smithay 0.7.1 from crates.io, default features off, with only `backend_drm`, `backend_gbm`, `desktop`, `renderer_gl` and `wayland_frontend` (plus `backend_libinput` and `backend_udev` for input, added 2026-12-23). It brings in about 85 crates, all of them in `sheen-core-crates.inc`. `cargo deny` ignores one advisory, RUSTSEC-2026-0196 (cgmath, unmaintained), and allows the ISC license. `backend_session` stays off: the compositor opens its devices itself, with access from udev rules. It has its own recipe, so PID 1's package doesn't depend on the graphics libraries | It's the newest release, and decision 6 already names smithay. Its next release drops cgmath; taking the unreleased code would mean allowing git sources. A session library would need a seat daemon. Trade-off accepted by the owner: one unmaintained maths crate until then (security.md *Accepted risks*). Chosen by the owner 2026-12-22; the feature list and the separate recipe are delegated decisions |
| 34 | Platforms the dependency check covers | `cargo deny` checks only the crates used on the platforms we build for: `aarch64-unknown-linux-gnu` (the phone; Yocto's own name for it is `aarch64-oe-linux-gnu`) and `x86_64-unknown-linux-gnu` (the PC and CI). A new build target must be added to `[graph]` in `rust/deny.toml` | `Cargo.lock` lists crates for every platform. `slotmap` failed the license check although only web browsers use it, and the owner didn't want a license exception for a crate that is never built. Trade-off accepted by the owner: advisories and licenses of crates used only on other platforms are no longer reported. Chosen by the owner 2026-12-22. Since 2026-12-23 the license of `slotmap`, Zlib, is on the allowed list, because `foldhash` has it and is built for the phone through decision 35 |
| 35 | Text library and font | The shell draws its texts with `parley` 0.13.0 (only the feature `std`), which places the letters, and `swash` 0.2.11 (`std` and `render`), which draws them. The font is Liberation Sans Regular 2.1.5, unmodified, from the package `liberation-sans-regular`. The shell loads this one file and never looks for other fonts. A missing or damaged font is a message in the log, and the shell runs without texts. A text is cut to 64 characters, and control characters become spaces | Owner's requirements: free to use and redistribute (NFR-09), and an unmaintained dependency isn't an option, neither directly nor through another crate. The libraries are MIT or Apache-2.0, what they pull in passes `cargo deny` without a new exception, and the font is OFL 1.1 with its license text in the image. They handle mixed-direction text, complex scripts and several fonts (tried on the PC); showing more scripts means adding fonts, and colour emoji also needs a change in `text.rs`. `cosmic-text`, chosen earlier that day, was dropped before it was committed: it needs `ttf-parser`, which is unmaintained (RUSTSEC-2026-0192). Trade-offs accepted by the owner: 42 new crates in a process that must not crash, and staying on parley 0.13.0 until Yocto's Rust reaches 1.96, which 0.14.0 needs. Chosen by the owner 2026-12-23 |
| 36 | App list | Each app has one TOML file in `/etc/sheen/apps`, owned by root, with the name to show and the exact program to run. The file name is the app's ID. It is parsed as strictly as the service files, with the same library, and `make apps-check` validates it. The compositor reads the names, the launcher the programs | The launcher runs as root (decision 29), so it should interpret as little as possible. The files can't name a user: every app runs as the app user. Trade-off accepted by the owner: Flatpak apps come with `.desktop` files, so M8 needs an extra step to read those. Chosen by the owner 2026-12-23 over `.desktop` files for all apps |
| 37 | Keeping the time | `make set-clock` sends the PC's time over SSH. `clock.sh` sets the clock and stores one line in `/var/lib/sheen/clock`, owned by root: the time, and what the RTC read then. The line is written to a new file and renamed, so a power loss never leaves half of one. Setting the clock deletes the old line first: if storing the new one fails, the clock is unset at the next boot instead of wrong. At boot the run-once root service `clock` adds what the RTC has counted since, sets the clock and stores the new pair. If the RTC reads less than the stored value, it lost power: the file is deleted and the clock stays unset | Linux can read the phone's RTC but not set it, so without this the clock starts in 1970 at every boot. A service of its own can't hold up the screen when it fails. Trade-offs accepted by the owner: a reset of the RTC goes unnoticed if it has already counted past the stored value by the next boot, which gives a wrong time, and the time must be set again after each `make install-b`, which replaces the root filesystem. Network time (M3) corrects the clock later. It relies on the RTC counting while the phone is off, which it does (2026-12-29, testing.md). It loses about 3.5 s a day, and the phone's time with it. For the VM test the kernel gets the driver of QEMU's clock chip (`RTC_DRV_PL031`), which the phone doesn't have. Chosen by the owner 2026-12-29 over doing it in `devices` and over waiting for M3 |

## Components

```mermaid
flowchart TB
  subgraph Device["Pixel 3a (trust boundary: physical device)"]
    BL["Android bootloader (unlocked, not ours)"]
    K["Linux 7.3 sdm670-mainline"]
    subgraph RootFS["Read-only rootfs (system_b)"]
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
        DBUS["dbus-broker (M3)"]
        MM["ModemManager + qrtr/rmtfs/pd-mapper (M3)"]
        PW["PipeWire + WirePlumber (M4)"]
        COMP["sheen-compositor + shell (M2)"]
      end
      APPS["Core apps: dialer, messages, contacts, settings (M5)"]
    end
    DATA[("userdata: LUKS2 (M6): home, Flatpaks")]
  end
  PC["Developer PC (dev images only)"]
  NET(["Cellular / Wi-Fi networks (untrusted)"])

  BL --> K --> INIT --> SUP --> Services
  COMP -- "app ID, local socket" --> LAUNCH --> APPS
  APPS -- Wayland --> COMP
  APPS -- D-Bus --> MM
  MM -- QRTR/QMI --> NET
  PC -- "USB NCM 172.16.42.0/24, SSH key only" --> SSH
  APPS --> DATA
```

| Component | Where | Responsibility |
|-----------|-------|----------------|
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

## Boot chain (milestone 1)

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
| `userdata` | An old postmarketOS install, unused; SheenOS doesn't write here | LUKS2 data partition (M6), which erases it |
| `vbmeta_*`, `modem_*`, `persist`, EFS, bootloader | never written | never written (NFR-01). The modem firmware is read from them (M3) |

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
- **Telephony (M3+):** apps talk D-Bus to ModemManager, which talks QMI over QRTR to the modem DSP.
  SMS and network data are untrusted input (see [security.md](security.md)).

## Development and delivery

```
devenv shell  ──► make check (fmt, clippy, tests, service and app files, shellcheck, actionlint, source pins, cargo-deny, gitleaks)
make ci       ──► the same, inside the podman image ci/Containerfile   ◄── GitHub Actions on every push
make build    ──► kas-container (podman) ──► build/tmp/deploy/images/sargo/{boot.img, rootfs.ext4}
make boot-ram ──► fastboot boot (whole OS in RAM) ──► make install-b (system_b over SSH)
make flash-b  ──► fastboot flash boot_b, set_active b
(make keep-images and make save-phone come before the first write: testing.md, *M2 phone session*)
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
- **Slot B is never marked successful.** Confirmed as a problem on 2026-12-22: after `make flash-b`, a reboot and a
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
- **Firmware** (`firmware-google-sargo`, sources pinned in pmaports) is packaged at M3, except the GPU files (M2, decision 26).
