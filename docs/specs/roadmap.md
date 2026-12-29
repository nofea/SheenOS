# SheenOS roadmap

Status: Approved 2026-12-07. Each milestone ends with its on-device checklist in
[testing.md](testing.md) passing on the phone. Milestones run in order, which is
the owner's choice. The task list of a milestone is written when it starts; until then its section holds the scope and what must not be forgotten.

Codes used in the specs: *FR* and *NFR* are requirements ([requirements.md](requirements.md)), *decision N* is a row in [architecture.md](architecture.md#key-decisions), *T* is a threat ([security.md](security.md#threat-model)), *M* is a milestone ([roadmap.md](roadmap.md)).
A *developer image* has SSH over USB and test tools; a *release image* has neither.

| Milestone | Status |
|-----------|--------|
| M1 Boot to own init + USB SSH | **Done 2026-12-22.** All 15 on-device checks pass on rootfs `20261222005817`; check 14 was changed by the owner (decision 24) |
| M2 Display, compositor, touch | **Done 2026-12-29.** All 18 on-device checks pass on rootfs `20261229110922`; the owner confirmed 30 s for the boot and changed the touch target to 80 ms |
| M3 Encrypted data, D-Bus, modem: SMS and data, Wi-Fi | In progress since 2026-12-29 |
| M4 Audio and voice calls | Not started |
| M5 Core apps (GTK4) | Not started |
| M6 Read-only rootfs, lock screen | Not started |
| M7 Power management | Not started |
| M8 Flatpak and portals | Not started |
| M9 Signed A/B updates, release image | Not started |

## M1: Boot to own init + USB SSH

**Scope:** `sheen-init`, `sheen-service-spec`, `sheen-supervisor`; kernel + boot image for sargo;
`sheenos-image-dev` with USB NCM, udhcpd and key-only dropbear; devenv, podman CI, specs.
**Requirements:** FR-01…FR-08, FR-10, FR-11, NFR-01, NFR-04…NFR-07.
**Exit criteria:** `make check` and `make ci` pass; `make build` produces the boot, RAM-boot and
`rootfs.ext4` images (names in the Makefile); the M1 on-device checklist passes.
**Closing tasks** (decided by the owner 2026-12-22):
- [x] Pin check in `make check`: fails if a kas repo with a `url:` has no full 40-hex `commit:`, or a
  file under `kas/` or `meta-sheenos/` uses `AUTOREV` (NFR-05). Prove it fails on a bad input.
- [x] Crash recovery: at start-up the supervisor kills whatever a crashed supervisor left in its services'
  cgroups, then starts services normally (FR-02).
- [x] Host test: `sheen-supervisor --check` exits with failure on a malformed and on a cyclic set (FR-07).
- [x] Rebuild with `make build` and diff the package manifest against the 2026-12-21 image: same packages
  and versions (NFR-05). Identical on 2026-12-22 (rootfs `20261222005817`).
- [x] Discovered while working: the image had no `poweroff` command, because oe-core's BusyBox leaves it off.
  `busybox_%.bbappend` enables it (FR-08).
- [x] Discovered while working: `usb-gadget.sh` can resume a half-configured gadget, and the supervisor refuses
  to start when run directly from a shell, because its start-up now kills what runs in the services' cgroups (FR-02).
- [x] Run all 15 on-device checks on the rebuilt image, because the 2026-12-21 image predates the
  supervisor changes in `7ffe0f3`: a RAM boot to confirm SSH, then the full list on slot B. Passed 2026-12-22.
  `poweroff` is accepted for M1 with the cable unplugged only (M7), and check 14 now tests recovery from
  fastboot instead of postmarketOS on slot A (testing.md).

**Follow-ups right after exit** (owner, 2026-12-22: done first, as the opening step of the M2 run, with the M1 checklist
re-run on the phone before any display work):
- [x] Move the kernel to sdm670-mainline 7.x (security.md; tag `sdm670-v7.3.7`, the newest non-beta tag on
  2026-12-22) and pin the pmaports config for that version (decision 28). Check that the `sheen.cfg` options and the
  display, touch, battery, charger and RTC drivers survive. Update the "Linux 6.11" diagram label, the open item in
  architecture.md and the accepted risk in security.md. In the same change,
  correct the comment in `sheen.cfg` that says slot A keeps postmarketOS; editing it alone would only force a
  kernel rebuild.
- [x] In the same image, close the gap in the supervisor's start guard (FR-02, accepted risk in security.md).
  The guard only checks that the parent is PID 1, which is also true for an orphan: a supervisor that root starts
  in the background, and whose shell has exited, passes it, kills the running services and competes with the
  real one. Fix: a single-instance lock, an exclusive `flock` on a file under `/run/sheen`, taken before the
  logbook starts and before leftovers are killed, so a second supervisor never touches the live log or services.
  If the lock is held, the second supervisor prints why and exits with failure. Verified by a host test for a held
  lock and M1 check 16. The kernel releases it when a supervisor dies, so crash recovery still works. Services
  must not inherit the lock's file descriptor.
  Both passed M1 checks 1–16 on the phone on 2026-12-22 (rootfs `20261222142327`).
- [x] Mark slot B as successfully booted after a good boot (NFR-01, decision 30, T14; owner, 2026-12-22). Blocked M2
  display work. Host test `scripts/mark-boot-good-test.sh`, M1 checks 17–19
  passed 2026-12-22. Automatic fallback stays in M9 (FR-71).
- Moved to M9: a `ramoops` DT node for boot debugging.

## M2: Display, compositor, touch

**Scope** (owner, 2026-12-22): eudev for modules and device permissions (decision 27); GPU firmware (decision 26);
Mesa freedreno; `sheen-compositor` on smithay (DRM/KMS, libinput) with the shell inside it (decision 25): home screen
with an app grid, status bar with time and battery, swipe up to go home, screen off and on with the power key,
on-screen volume level. A small GPU-drawn, touch-reactive Wayland test app, in dev images only, proves launching.
**Not in M2:** signal indicator (M3), notifications (M5), on-screen keyboard (no requirement yet, see M5).
**Requirements:** FR-20, FR-21, FR-22 (part), NFR-02, NFR-08.
**Tasks** (start after the M1 follow-ups above pass on the phone):
- [x] VM test, first task (owner, 2026-12-22; decision 31, NFR-01): `make vm-test` boots the built image in QEMU and runs
  the M1 checks that need no phone hardware. Passes on rootfs `20261222145810`, fails on two deliberately broken copies
  (testing.md *VM test*).
- [x] Kernel serial console for the VM: `console=ttyAMA0` in `sheen.cfg`, before `console=tty0`, which stays last so
  `/dev/console` doesn't change on the phone. Works in the VM, and M1 check 1 passed on the phone in a RAM boot (2026-12-22).
- [x] A directory and package for services that every image ships (`services/base`, `sheen-services`), separate from
  `services/dev`. `make services-check` validates `base` alone, because it must work without the dev services, and then
  both as one set (FR-07, FR-12). `boot-good` moved here on 2026-12-29, once it also watched the
  compositor.
- [x] eudev as a supervised service, plus a run-once service that runs `udevadm trigger` and `udevadm settle`.
  **Passed on the installed image (2026-12-29).** The
  compositor starts after that one, because a running eudev doesn't mean the devices are ready. Add the needed
  kernel module packages to the image: display, GPU, touch, battery, charger, RTC, the display clocks
  (`SDM_DISPCC_845`) and `evdev` (built in on 6.11.3, a module on 7.x; without it there is no `/dev/input/event*`). The supervisor gives a service
  only its primary group, so the udev rules must fit that (FR-20, FR-21, decision 27). Update the "no udev" comments
  in `init-manager-sheen.inc` and `install-system-b.sh`. Verified by `make services-check` and M2 checks 1–2.
- [x] GPU firmware recipe `firmware-google-sargo`, pinned by commit and checksum (FR-20, NFR-05, decision 26), plus
  `a630_sqe.fw` and `a630_gmu.bin` from oe-core's `linux-firmware-qcom-adreno-a630` (the same names on 7.3.7).
  **Passed on the installed image (2026-12-29).**
  The device tree asks for `qcom/sdm670/sargo/a615_zap.mbn`. The kernel also loads it in the split form that Google ships, so pmaports' extra join step isn't needed. Verified by bitbake's checksum check
  in `make build` and M2 check 3.
- [x] Mesa with freedreno, EGL, GLES and GBM, and only the distro features they need, `opengl` and `wayland` (FR-20,
  decision 21). **Passed on the installed image (2026-12-29).** `kmscube` (`bitbake kmscube`, copied to the phone by hand, never in an image) tests the GPU without a compositor. M2 check 3.
- [x] RAM-boot image size: installing and recovery both depend on it (decisions 23, 24), and modules, Mesa and firmware
  make it bigger. The bootloader's `max-download-size` is 256 MiB (`0x10000000`, read on 2026-12-22; with Mesa,
  modules and firmware the image is 23 MB). A RAM boot of this image worked on 2026-12-22, and the build now fails
  above the limit (`SHEEN_BOOTIMG_MAX_SIZE`, NFR-01).
- [x] Build setup for the compositor (NFR-05, decision 33): smithay 0.7.1, host libraries in `devenv.nix`, and a recipe
  of its own. Builds with Rust 1.100.1 (`make check`, `make ci`) and Yocto's 1.94.1 (2026-12-22). `cargo deny` still
  fails on another unmaintained crate and on another license, tried in throwaway copies.
- Moved to M3: the next smithay release, which drops the `cgmath` exception from `rust/deny.toml` (decision 33).
- [x] Shared directory for the Wayland socket (decision 32, FR-05): the `runtime_dir_group` setting in the supervisor, and
  the accounts `compositor` and `app`. Host tests `fr05_*` and `make vm-test`; with the real socket in M2 check 16.
- [x] `sheen-compositor`: DRM/KMS output at the panel's native resolution, Wayland clients, own non-root user
  (FR-20, T9, T11). **Passed on the installed image (2026-12-29).** In the
  VM, which has no display, it names the cause and is retried. `boot-good` is in `services/base` and watches the compositor
  too; it marked the slot on the phone (M1 check 18, 2026-12-29). A udev rule gives the display card and the input event nodes to the compositor's own group, because
  they are in two groups by default and a service gets only one. Host tests for logic, M2 checks 3–5.
- [x] Input: touch, gestures, power and volume keys (FR-21). **Passed on the installed
  image (2026-12-29).** Host tests for gesture and key logic, M2 checks 6–8.
- [x] Shell: app grid and launcher, status bar, volume level (FR-22, M2 part). **Passed on the installed
  image (2026-12-29).** Host tests for layout, app list and
  battery parsing, M2 checks 9–11.
- [x] App launcher service: starts an app from the root-owned app list as the app user, on request from the compositor
  only (FR-22, T11, T13, decisions 29 and 36; design in architecture.md *How apps are started*). **Passed on
  the installed image (2026-12-29).** M2 checks 9, 14 and 16.
- [x] Clock (owner, 2026-12-22): a make command sets the phone's time from the PC over SSH; the time zone is a build
  setting, by default `Asia/Kolkata` (owner, 2026-12-23), and must stay easy to change. The kernel reads the phone's RTC at boot, but the RTC can't be set: the device tree gives the driver no
  place to store an offset, so the clock starts in January 1970 (seen 2026-12-22). SheenOS has to store the offset in a
  root-owned file when the time is set, and apply it at boot. The RTC keeps counting across a reboot (2026-12-23) and
  a power-off (2026-12-29). Built as decision 37: `make set-clock`, the `clock` service and `DEFAULT_TIMEZONE`. **Passed on the installed image
  (2026-12-29).** Network time follows in M3, a time zone setting in M5 (FR-22).
  M2 check 10.
- [x] Failure behaviour of the display stack (GPU firmware, panel or touch missing; compositor crash loop): SSH stays up
  and the log names the cause (NFR-07). **The supervisor copies the kernel's errors into the log, because only the kernel names
  missing firmware. Passed on the phone (2026-12-29); a missing display is covered by the VM test.** M2 checks 17 and 18 (touchscreen).
- [x] Wayland test app of our own in Rust, dev images only (owner, 2026-12-22; FR-20, FR-22, FR-12). It draws with the GPU,
  animates, shows where it is touched and logs the GL renderer. A touch changes the brightness of a large area, so
  a slow-motion video shows the response (NFR-08). It has its own package, and the build fails
  if an image without `SHEEN_DEV_IMAGE` contains it (`sheen-dev-only.bbclass`, tried on 2026-12-22). It follows the Wayland protocol strictly: neither it nor the compositor may be
  adapted to a mistake of the other. **Passed on
  the installed image (2026-12-29).** M2 checks 4 and 9.
- [x] Measure boot-to-home time and touch latency, and have the owner confirm or change both targets
  (NFR-02, NFR-08). M2 checks 12–13. **2026-12-29: 16 to 17 s, target 30 s confirmed; about 70 ms, target changed from 50 to 80 ms.**
- [x] Touch controller recovery, only if it's needed: postmarketOS reloads the `rmi_i2c` driver after I2C errors on
  sargo (`reload-rmi-touch` in pmaports). Check whether kernel 7.x still shows those errors first (FR-21).
  **Not needed as far as seen (2026-12-29):** no such error in any boot that was checked, on 2026-12-22, 12-23 and 12-29. That is thin
  evidence, because the longest of those boots ran for about 9.5 minutes, so it stays on the watch list (architecture.md *Open items*).

**Exit:** a Wayland client renders GPU-accelerated; touch and the buttons work; boot time and touch latency are measured
and meet the targets the owner confirmed; the M2 on-device checklist passes.

## M3: Encrypted data, D-Bus, modem, Wi-Fi

**Scope** (owner, 2026-12-29). The design is in architecture.md, *Networking, modem and data (M3)*.
- **Preparation:** newer pins, the check for known flaws (decision 45), a copy of the EFS partitions (decision 41).
- **Encrypted data partition** (decision 44), moved here from M6, with the passphrase prompt and its keyboard in the shell; `make verify-phone` (T2).
- **Service privileges** (decision 46).
- **Network and modem:** `dbus-daemon` (38), modem and Wi-Fi firmware (41), `efs-guard`, `rmtfs`, `tqftpserv`, ModemManager, NetworkManager with wpa_supplicant (39),
  firewall (42), network time (40), `sheen-telephony` and the signal indicator (43).

**Not in M3:** apps for messages and settings (M5), so SMS and Wi-Fi are used with `mmcli` and `nmcli` over SSH; SIM PIN entry (M6, with the lock
screen; the owner tests with a SIM without a PIN); calls (M4); waking on SMS (M7); roaming (M5).
**Requirements:** FR-05 (privileges), FR-08 (`/data`), FR-22 (signal indicator), FR-30, FR-31, FR-35 to FR-38, FR-51, FR-53, NFR-01, NFR-02, NFR-05, NFR-06 (C packages), NFR-07.
**Tasks**, in this order; each is built test-first. A task is *built* when its host, build and VM checks pass (note the commit), and ticked after the phone session that runs its M3 checks,
because some of those need later tasks too.

**Where it stands (2026-12-29, end of the day). No M3 image has been fully built or VM-tested, so no task below counts as built except the EFS copy (`61d08fd`).** Only host checks ran.
- Written and host-tested: the pins, both flaw tasks, `sheen-data`, the unmount in `sheen-init`, the prompt, `make verify-phone`, the service privileges, the bus, the firewall, the modem
  firmware and helpers. Not started: ModemManager, `sheen-telephony`, the signal indicator, NetworkManager, network time.
- **Next step:** `make crates` if `Cargo.lock` gained crates from outside, then `make build` (about half done, its finished work is reused), `make check-flaws` with the first triage for the owner, `make vm-test`. The pins were
  meant to be tested alone first; that didn't happen, so for a strange failure build `9d32f62` to compare.
- **Expect to correct:** the rights in the service files (a missing one can keep the screen off), the new VM checks (never run), the rules for the bus and the firewall (never loaded), the udev rules for the modem.
- **Compare the kernel's `.config`** with the one before: `CONFIG_EXPERT` is new, needed to leave io_uring out.
- **Disk:** the flaw databases take 8.4 GB in `build/flaw-data`. bitbake stops below 8 GB free. On this PC build with `KAS_FILE=kas/sargo.yml:build/rm-work.yml`.
- **Differs from architecture.md, to be settled there:** the `data` service doesn't look for a new header every few seconds; `make setup-data` writes the new state itself.
- [ ] Refresh all pins, add the meta-openembedded layers to `kas/sargo.yml`, and update smithay if a release without `cgmath` is out (M2). (NFR-05, decisions 39 and
  45.) `make pins-check`, `make build` and `make vm-test` before anything else changes.
- [ ] Known flaws, the data (NFR-06, T7, decision 45): newest databases at each build, as the one exception to the pin check; only flaws in kernel code that we compile; then a first
  triage, with the exceptions shown to the owner.
- [ ] Known flaws, the gate: our own step that reads the report, applies the limits and the exception list, and fails; `make keep-images` refuses images that failed. Host
  test on sample reports, one for each rule.
- [ ] `make save-phone` also copies the EFS partitions and `boot_a`, and `make check-efs` compares the four checksums with the first copy (FR-38, T18). It only
  reads, and works in a RAM boot and on the installed system. Host test `scripts/phone-copies-test.sh`. **The owner makes the first copy from the M2 known-good image
  before any M3 image goes on the phone, also from RAM.** *Built 2026-12-29:* the oldest folder with EFS copies is the reference.
- [ ] `sheen-data`: the `data` service with its states, and `make setup-data` (FR-51, T1, T19, decision 44). Host tests for the protocol, the character set, the limits and the
  choice of partition. `make vm-test` gets a `userdata` partition and a dev-only program that sends the passphrase, as `sheen-launch` does for the launcher: set up, unlock,
  wrong passphrase, reboot, a refusal of every other partition, and a killed supervisor before and after the unlock.
- [ ] `sheen-init` unmounts `/data` at shutdown (FR-08). `make vm-test`: unlock, write, reboot, unlock, no journal recovery.
- [ ] Passphrase prompt and keyboard in the shell (FR-51, T19). Host tests for layout, keys and every allowed character, M3 checks 1 to 4. M5 decides whether apps get the same keyboard.
- [ ] `make verify-phone` (FR-53, T2). Host test on throwaway images for every kind of change in FR-53; M3 check 22.
- [ ] Service privileges in the supervisor, the settings in every existing service file, the udev rule for disks, and io_uring off in `sheen.cfg` (FR-05, T4, T9, T17, T18, decision 46). It adds the
  `qrtr` module, or every attempt would fail for the wrong reason. Host tests, and `make vm-test` on real processes, not over SSH, whose limits are `sshd`'s: each service's capabilities; a
  QRTR socket opens in a dev-only service with `modem_socket` and is refused in one without and in an app that the launcher started; a root service can't write outside `write_paths` or open a disk.
- [ ] `bus-dir`, `dbus` and `bus-ready`, and a policy that denies by default (decision 38, T17). `make vm-test` with stand-in services: own cgroup, refused calls, no signals to
  users that aren't named.
- [ ] Firewall and its kernel modules (nf_tables, conntrack, reject) (FR-36, T15). `make vm-test` on a second network interface, with a listener, over TCP, UDP, IPv4 and IPv6,
  and a stand-in service that must not start with broken rules.
- [ ] Firmware for the modem, the IPA and Wi-Fi in `firmware-google-sargo`, and the kernel modules in `sargo.conf`, `qrtr` and `qcom_pd_mapper` included (decision 41,
  NFR-05). Checksums in `make build`, whose size check also keeps the RAM-boot image below the bootloader's limit (NFR-01); the files and modules are in the image.
- [ ] `efs-guard`, `rmtfs` and `tqftpserv`, pinned by commit (FR-38, NFR-01, T18). `make services-check` fails without `-r`; `make vm-test` proves the guard on
  throwaway partitions, never on the phone. M3 checks 5 and 6. Find out what the modem can reach in memory (T12).
- [ ] ModemManager, its policy and log level (FR-30, NFR-07, T4, T17). It recovers after the bus is killed. M3 check 7, with the modem turned on by hand until `sheen-telephony` is there.
- [ ] `sheen-telephony`, only what decision 43 lists (FR-22, FR-30, T4, T17). Host tests against a private bus, for which `devenv.nix` gets `dbus-daemon`. M3 check 8.
- [ ] Signal indicator in the status bar; the compositor keeps running without the service or a modem (FR-22). Host tests, M3 check 16.
- [ ] NetworkManager and wpa_supplicant, their policy, log level and state in `/data` (FR-31, FR-35, NFR-07, T17). They recover after the bus is killed, and don't start
  with broken firewall rules. `curl`, `mmcli`, `nmcli` and the `dbus` tools in developer images only. M3 checks 9 to 15.
- [ ] Network time (FR-37, decisions 37 and 40, T16; carried over from M2). Host tests next to `scripts/clock-test.sh` for every refusal in FR-37,
  `make vm-test`, M3 check 17.
- [ ] Failure behaviour (NFR-02, NFR-07): M3 checks 18 to 21. `make vm-test` boots without modem and Wi-Fi hardware.

**Exit:** the M3 on-device checklist passes. Its core: the data opens only with the passphrase, an SMS round-trip, cellular data with Wi-Fi off, Wi-Fi joins WPA2,
nothing reaches the phone from outside, and the EFS data is unchanged.

## M4: Audio and voice calls

**Scope:** PipeWire + WirePlumber; ALSA UCM for sdm670 (`alsa-ucm-conf-qcom-sdm670`); call-audio
routing (open upstream problem, pmaports #3044).
**Tasks carried over:**
- [ ] Connect the volume keys to the sound (M2 only shows a level).

**Open at M4 start:** first look at the state of pmaports #3044 (no sound in calls on this phone); if it is still unsolved, the owner decides whether M5 may start before calls work. Also: what happens to a call when the compositor or the supervisor restarts.
**Requirements:** FR-32, FR-34 (without the Flatpak player, which is M8).
**Exit:** 2-minute call with audio both ways; media playback.

## M5: Core apps

**Scope:** GTK4 + libadwaita (gtk-rs) dialer, messages, contacts, settings; shell notifications.
**Requirements:** FR-22, FR-40.
**Open at M5 start:** no requirement covers an on-screen keyboard, which messages and contacts need. The compositor closes
pop-ups at once (M2), and apps with menus need them: decide how they work before the first app is built.
Also open: how the core apps reach the modem and network services although all apps share one user (security.md *Pending decisions*), what GTK
apps need in their environment, and whether they need a session bus. Decide which task each app must do for FR-40.
**Tasks carried over:**
- [ ] Time zone setting (M2).
- [ ] Joining Wi-Fi networks and a switch for roaming in the settings app (M3).
- [ ] Before messages are stored: a recovery key or a copy of the LUKS header, and fixed user IDs for `/data` (M3).

**First independent clients:** until now only our own test app has used the compositor, so a mistake that both share stays
hidden. The GTK apps are the first clients we didn't write. Expect protocol bugs to show up here (accepted by the owner,
2026-12-22).
**Exit:** all four apps work without any Flatpak installed.

## M6: Data protection

**Scope:** read-only rootfs (dm-verity: format decision card at M6 start); lock screen with PIN and rate limiting; SIM PIN entry (needs a requirement of its own first); emergency call
from the lock screen. The encrypted partition and its prompt moved to M3 (decision 44).
**Decide at the start:** where the stored time and the SSH host key live on a read-only rootfs (architecture.md *Open items*); whether emergency calls
work at the passphrase prompt.
**Note:** `boot-good` compares `/` with `system_b`. Under dm-verity `/` is a mapped device, so that check must change,
or the slot is never marked good (decision 30).
**Requirements:** FR-33, FR-50, FR-52.
**Exit:** `/` read-only; emergency (test) number dialable while locked.

## M7: Power

**Scope:** s2idle; wake sources (modem IRQ, RTC, power key); D-Bus wake-lock service.
**Tasks carried over:**
- [ ] Waking on an SMS, not only on a call (M3, FR-61).
- [ ] `poweroff` with the USB cable plugged in: stay off, or show a charging screen, instead of starting
  SheenOS again after about 15 s (found in M1, architecture.md *Open items*).

**Requirements:** FR-60, FR-61, FR-62, NFR-03.
**Exit:** a full day of light use on one charge; an incoming call wakes the phone within 5 s.

## M8: Flatpak

**Scope:** Flatpak + bubblewrap on the data partition; xdg-desktop-portal with a SheenOS backend
(file chooser, notifications); D-Bus policy.
**Tasks carried over:**
- [ ] Read Flatpak `.desktop` files into the app list (decision 36), and reload the list without restarting the compositor.
- [ ] Decide what happens to file permissions that a Flatpak asks for without a portal (FR-41).

**Requirements:** FR-34 (Flatpak player), FR-41.
**Exit:** a Flathub app installs and is confined to portal-granted files.

## M9: Signed A/B updates and release image

**Scope:** RAUC or SWUpdate (decision card at M9 start); bundle signing outside the repo; boot-count
fallback; `sheenos-image` release recipe without `sheen-dev-access`; log export in settings.
**Tasks carried over:**
- [ ] Shorter touch delay (NFR-08; owner, 2026-12-29): let apps draw later in each screen refresh, so that they use fresher touches. Estimated from
  the code, not measured: about 8 ms less than the 70 ms of M2. Look at it together with handing windows straight to the display
  hardware (architecture.md *How the compositor shows apps*).
- [ ] Boot from either slot: today the kernel and `boot-good` know only `system_b` (architecture.md *Open items*). Revise NFR-01, FR-53, decision 30, T2 and T14 with it.
- [ ] On a release image, which has no SSH: how to set a badly wrong clock and set up the data partition. Recovery uses a developer image.
- [ ] SSH in release images, and refusing older signed updates (security.md *Pending decisions*).
- [ ] Logs of failed boots: decide about `ramoops` (NFR-07).
- [ ] Automatic fallback (FR-71): SheenOS marks slot B good (decision 30), but nothing clears that flag when the same
  build later stops booting, and slot A holds nothing bootable. Decide how the update tool and `boot-good` share this.

- [ ] License texts in release images (NFR-09): the images don't have them now. Add those of the Yocto packages and of the
  Rust crates, which Yocto doesn't see because our own recipes say `CLOSED`. Check whether the GPU firmware, a proprietary blob
  (decision 26), may be redistributed at all.

**Requirements:** FR-12, FR-50, FR-70, FR-71, FR-72, NFR-07, NFR-09.
**Exit:** an update installs to the inactive slot; a broken update rolls back by itself; a tampered bundle is rejected.
