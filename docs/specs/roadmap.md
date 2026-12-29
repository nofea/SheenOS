# SheenOS roadmap

Status: Approved 2026-12-07. Each milestone ends with its on-device checklist in
[testing.md](testing.md) passing on the phone. Milestones run in order, because each one needs
the one before it to boot.

| Milestone | Status |
|-----------|--------|
| M1 Boot to own init + USB SSH | **Done 2026-12-22.** All 15 on-device checks pass on rootfs `20261222005817`; check 14 was changed by the owner (decision 24) |
| M2 Display, compositor, touch | **Done 2026-12-29.** All 18 on-device checks pass on rootfs `20261229110922`; the owner confirmed 30 s for the boot and changed the touch target to 80 ms |
| M3 D-Bus, modem: SMS and data, Wi-Fi | Not started |
| M4 Audio and voice calls | Not started |
| M5 Core apps (GTK4) | Not started |
| M6 Encrypted data partition, read-only rootfs, lock screen | Not started |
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
- [ ] Add a `ramoops` DT node if boot debugging needs it (optional; doesn't block M2).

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
- [ ] At the next smithay release: update, and remove the `cgmath` exception from `rust/deny.toml` (owner, 2026-12-22;
  decision 33). Doesn't block M2.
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

## M3: D-Bus, modem, Wi-Fi

**Scope:** dbus-broker as a supervised service; firmware package (`firmware-google-sargo` sources as
pmaports pins them); qrtr, rmtfs, tqftpserv, pd-mapper; ModemManager; a `sheen-telephony` D-Bus client
library on zbus; Wi-Fi (ath10k firmware, iwd or wpa_supplicant: decision card at M3 start).
**Decide at the start:** network time is untrusted input that ends up in a stored file and is restored at every boot. Decide its source
and how it is authenticated, the limits for a value that is accepted, which process may write `/var/lib/sheen/clock` (only root can
now), and an acceptance criterion in FR-22.
**Tasks carried over:**
- [ ] Network time. It has to correct the clock that `make set-clock` and the `clock` service set, and store the new time in
  `/var/lib/sheen/clock`, so that the restore at boot stays right (decision 37).

**Requirements:** FR-22 (signal indicator), FR-30, FR-31, FR-35.
**Exit:** SMS round-trip; cellular data with Wi-Fi off; Wi-Fi joins WPA2.

## M4: Audio and voice calls

**Scope:** PipeWire + WirePlumber; ALSA UCM for sdm670 (`alsa-ucm-conf-qcom-sdm670`); call-audio
routing (open upstream problem, pmaports #3044).
**Requirements:** FR-32, FR-34.
**Exit:** 2-minute call with audio both ways; media playback.

## M5: Core apps

**Scope:** GTK4 + libadwaita (gtk-rs) dialer, messages, contacts, settings; shell notifications.
**Requirements:** FR-22, FR-40.
**Open at M5 start:** no requirement covers an on-screen keyboard, which messages and contacts need. The compositor closes
pop-ups at once (M2), and apps with menus need them: decide how they work before the first app is built.
**First independent clients:** until now only our own test app has used the compositor, so a mistake that both share stays
hidden. The GTK apps are the first clients we didn't write. Expect protocol bugs to show up here (accepted by the owner,
2026-12-22).
**Exit:** all four apps work without any Flatpak installed.

## M6: Data protection

**Scope:** read-only rootfs (dm-verity: format decision card at M6 start); LUKS2 argon2id `userdata`;
passphrase prompt at boot (needs an initramfs or an early unlock step); lock screen with PIN and rate
limiting; emergency call from the lock screen.
**Note:** `boot-good` compares `/` with `system_b`. Under dm-verity `/` is a mapped device, so that check must change,
or the slot is never marked good (decision 30).
**Requirements:** FR-33, FR-50, FR-51, FR-52.
**Exit:** data unreadable without the passphrase; `/` read-only; emergency (test) number dialable while locked.

## M7: Power

**Scope:** s2idle; wake sources (modem IRQ, RTC, power key); D-Bus wake-lock service.
**Tasks carried over:**
- [ ] `poweroff` with the USB cable plugged in: stay off, or show a charging screen, instead of starting
  SheenOS again after about 15 s (found in M1, architecture.md *Open items*).

**Requirements:** FR-60, FR-61, FR-62, NFR-03.
**Exit:** a full day of light use on one charge; an incoming call wakes the phone within 5 s.

## M8: Flatpak

**Scope:** Flatpak + bubblewrap on the data partition; xdg-desktop-portal with a SheenOS backend
(file chooser, notifications); D-Bus policy.
**Requirements:** FR-41.
**Exit:** a Flathub app installs and is confined to portal-granted files.

## M9: Signed A/B updates and release image

**Scope:** RAUC or SWUpdate (decision card at M9 start); bundle signing outside the repo; boot-count
fallback; `sheenos-image` release recipe without `sheen-dev-access`; log export in settings.
**Tasks carried over:**
- [ ] Shorter touch delay (NFR-08; owner, 2026-12-29): let apps draw later in each screen refresh, so that they use fresher touches. Estimated from
  the code, not measured: about 8 ms less than the 70 ms of M2. Look at it together with handing windows straight to the display
  hardware (architecture.md *How the compositor shows apps*).
- [ ] Automatic fallback (FR-71): SheenOS marks slot B good (decision 30), but nothing clears that flag when the same
  build later stops booting, and slot A holds nothing bootable. Decide how the update tool and `boot-good` share this.

- [ ] License texts in release images (NFR-09): the images don't have them now. Add those of the Yocto packages and of the
  Rust crates, which Yocto doesn't see because our own recipes say `CLOSED`. Check whether the GPU firmware, a proprietary blob
  (decision 26), may be redistributed at all.

**Requirements:** FR-12, FR-50, FR-70, FR-71, FR-72, NFR-07, NFR-09.
**Exit:** an update installs to the inactive slot; a broken update rolls back by itself; a tampered bundle is rejected.
