# SheenOS roadmap

Status: Approved 2026-12-07. Each milestone ends with its on-device checklist in
[testing.md](testing.md) passing on the phone. Milestones run in order, because each one needs
the one before it to boot.

| Milestone | Status |
|-----------|--------|
| M1 Boot to own init + USB SSH | **Done 2026-12-22.** All 15 on-device checks pass on rootfs `20261222005817`; check 14 was changed by the owner (decision 24) |
| M2 Display, compositor, touch | Not started |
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

**Follow-ups right after exit:**
- [ ] Move the kernel to sdm670-mainline 7.x (security.md) and pin a fresh kernel config. In the same change,
  correct the comment in `sheen.cfg` that says slot A keeps postmarketOS; editing it alone would only force a
  kernel rebuild.
- [ ] In the same image, close the gap in the supervisor's start guard (FR-02, accepted risk in security.md).
  The guard only checks that the parent is PID 1, which is also true for an orphan: a supervisor that root starts
  in the background, and whose shell has exited, passes it, kills the running services and competes with the
  real one. Proposed: a single-instance lock, an exclusive `flock` on a file under `/run/sheen`, taken before
  leftovers are killed. The kernel releases it when a supervisor dies, so crash recovery still works. Services
  must not inherit the lock's file descriptor.
- [ ] Add a `ramoops` DT node if boot debugging needs it.

## M2: Display, compositor, touch

**Scope:** load kernel modules (`DRM_MSM` is `=m`); Mesa freedreno; `sheen-compositor` on smithay
(DRM/KMS, libinput); minimal shell (home screen, launcher, status bar).
**Requirements:** FR-20, FR-21, FR-22 (part), NFR-02, NFR-08.
**Exit:** a Wayland client renders GPU-accelerated; touch and the buttons work; boot to home ≤ 30 s.

## M3: D-Bus, modem, Wi-Fi

**Scope:** dbus-broker as a supervised service; firmware package (`firmware-google-sargo` sources as
pmaports pins them); qrtr, rmtfs, tqftpserv, pd-mapper; ModemManager; a `sheen-telephony` D-Bus client
library on zbus; Wi-Fi (ath10k firmware, iwd or wpa_supplicant: decision card at M3 start).
**Requirements:** FR-30, FR-31, FR-35.
**Exit:** SMS round-trip; cellular data with Wi-Fi off; Wi-Fi joins WPA2.

## M4: Audio and voice calls

**Scope:** PipeWire + WirePlumber; ALSA UCM for sdm670 (`alsa-ucm-conf-qcom-sdm670`); call-audio
routing (open upstream problem, pmaports #3044).
**Requirements:** FR-32, FR-34.
**Exit:** 2-minute call with audio both ways; media playback.

## M5: Core apps

**Scope:** GTK4 + libadwaita (gtk-rs) dialer, messages, contacts, settings; shell notifications.
**Requirements:** FR-22, FR-40.
**Exit:** all four apps work without any Flatpak installed.

## M6: Data protection

**Scope:** read-only rootfs (dm-verity: format decision card at M6 start); LUKS2 argon2id `userdata`;
passphrase prompt at boot (needs an initramfs or an early unlock step); lock screen with PIN and rate
limiting; emergency call from the lock screen.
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
- [ ] Investigate slot B's boot status for FR-71: SheenOS never marks its slot successful, and the retry count
  has been seen to change (architecture.md *Open items*). Until then, if slot B stops being chosen, try
  `fastboot set_active b`.

**Requirements:** FR-12, FR-50, FR-70, FR-71, FR-72, NFR-07.
**Exit:** an update installs to the inactive slot; a broken update rolls back by itself; a tampered bundle is rejected.
