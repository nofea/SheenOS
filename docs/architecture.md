# SheenOS architecture

SheenOS is a Linux-based daily-driver OS for the Google Pixel 3a (`sargo`,
Snapdragon 670, Adreno 615). It reuses the mainline kernel, firmware and the
modem/audio daemons, and owns everything from PID 1 upward.

## Decisions (agreed 2026-12-06)

| # | Topic | Decision | Why |
|---|-------|----------|-----|
| 1 | OS type | Own userspace on the mainline/postmarketOS SDM670 kernel | Real ownership while staying achievable; from-scratch kernel on undocumented Qualcomm SoC is impractical |
| 2 | Goal | Daily driver: calls, SMS, mobile data | |
| 3 | Ownership | Own init + UI on a minimal base; reuse kernel, firmware, modem and audio daemons | Modem bring-up and audio routing are solved problems not worth redoing |
| 4 | Build | Yocto (Wrynose LTS), layers pinned with kas | Reproducible images, A/B tooling (RAUC/SWUpdate) available as layers |
| 5 | Language | Rust for all own code | Memory safety in PID 1 and in code that parses SMS/network data |
| 6 | Graphics | Own Wayland compositor and shell on smithay, Mesa freedreno | App isolation, GPU acceleration, can run existing Wayland apps |
| 7 | Telephony | ModemManager (+ qrtr, rmtfs, tqftpserv, pd-mapper) over D-Bus via zbus | Known to do SMS and data on sargo. Call audio is an open problem (pmaports #3044) |
| 8 | Updates | Signed A/B slot images with boot-count fallback | A bad build can't leave you without a phone |
| 9 | Data | Read-only signed rootfs; LUKS2 (argon2id) data partition, passphrase at boot; separate lock-screen PIN | Bootloader stays unlocked, so encryption is the only protection for a stolen phone |
| 10 | Apps | Core apps (dialer, SMS, contacts, settings) in the OS image; everything else Flatpak on the data partition | Emergency calls never depend on a Flatpak update |
| 11 | App toolkit | GTK4 + libadwaita via gtk-rs | Adaptive mobile widgets, matches Flathub apps |
| 12 | Init | Tiny PID 1 (`sheen-init`) + own supervisor (`sheen-supervisor`, TOML service files) | A supervisor bug restarts the supervisor instead of panicking the kernel |
| 13 | Power | s2idle suspend, wake on modem IRQ / RTC / power key, D-Bus wake locks | Full-day battery |
| 14 | Dev access | USB-network SSH, key only, in dev images only | See accepted risks |
| 15 | Repo | Monorepo: `meta-sheenos/` Yocto layer + `rust/` workspace | |

D-Bus (dbus-broker) follows from 7, 10 and PipeWire; it will be a supervised service.

## Boot chain (milestone 1)

```
Android bootloader (unlocked) -> boot_b: kernel + DTB (no initramfs)
  -> root=PARTLABEL=system_b (ext4) -> /sbin/init = sheen-init (PID 1)
  -> sheen-supervisor -> /etc/sheen/services/*.toml
       usb-gadget (run once) -> dhcpd, sshd (dropbear, key only)
```
Slot A keeps postmarketOS as a working fallback (`fastboot set_active a`).

## Open items and risks

- **Unverified device values.** The boot image offsets in `meta-sheenos/conf/machine/sargo.conf`
  and the kernel repo/branch in `linux-sdm670_git.bb` came from memory. The pmaports GitLab
  redirected to an unknown host during research, so they were not checked. Verify them against
  pmaports `device-google-sargo/deviceinfo` and `linux-postmarketos-qcom-sdm670/APKBUILD`
  before the first flash.
- **Bootloader cmdline.** The Pixel bootloader may add its own `root=` arguments. If the kernel
  ignores ours, milestone 1 needs a minimal initramfs.
- **Unpinned sources.** The kernel, mkbootimg and poky are tracked by branch/AUTOREV until the
  first successful build, then must be pinned to commits.
- **cgroup race.** The supervisor moves a service into its cgroup right after spawning it.
  Anything the service forks first escapes the cgroup until `clone3(CLONE_INTO_CGROUP)` is used.
- **License** not chosen yet; recipes say `CLOSED` as a placeholder.

## Accepted risks

- *Pending decision:* decision 14 also suggested a settings switch that turns SSH on in **release**
  images. Under the secure-coding baseline, production builds get no remote shell unless that risk
  is explicitly waived. Until someone accepts it by name, release images ship with no SSH at all,
  and diagnosis uses exported logs.
