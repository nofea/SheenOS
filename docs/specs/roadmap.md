# SheenOS roadmap

Status: Approved 2026-12-07. Each milestone ends with its on-device checklist in
[testing.md](testing.md) passing on the phone. Milestones run in order, because each one needs
the one before it to boot.

| Milestone | Status |
|-----------|--------|
| M1 Boot to own init + USB SSH | **In progress.** First boot on the phone 2026-12-21, from RAM and from slot B; checks 1–12 pass; check 13 (reworded for FR-08's no-journal-recovery), check 15 (FR-02, no zombies) and check 14 (slot A fallback, run last) still to run |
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
**Exit criteria:** `make check` and `make ci` pass; `make build` produces `boot.img` and `rootfs.ext4`;
the M1 on-device checklist passes.
**Open (2026-12-21):** how to verify NFR-05 is undecided. Proposed: a second `make build` with a manifest
diff against the 2026-12-21 image, plus a pin check in `make check` (every kas repo has a `commit:`, no
`AUTOREV`). The 2026-12-21 image predates this run's Rust changes, so decide whether checks 1–15 rerun on a
rebuilt image. Then run checks 13, 15 and 14 (14 last) on the phone.
**Follow-ups right after exit:** move the kernel to sdm670-mainline 7.x (security.md), pin a fresh
kernel config; add a `ramoops` DT node if boot debugging needs it.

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
**Requirements:** FR-12, FR-50, FR-70, FR-71, FR-72, NFR-07.
**Exit:** an update installs to the inactive slot; a broken update rolls back by itself; a tampered bundle is rejected.
