# SheenOS testing and verification

Status: Approved 2026-12-07. Related: [requirements.md](requirements.md) · [roadmap.md](roadmap.md)

## Test layers

| Layer | What | Where it runs | Command |
|-------|------|---------------|---------|
| 1. Unit tests | Pure logic: service-file parsing and limits, dependency ordering, when the runner starts a service (FR-03), restart policy and back-off (FR-04, `fr04_*`), user lookup and a service's environment (FR-05, `fr05_*`, which spawns `env` as the test's own user), log rotation, path builders. Written test-first for new logic | Host, CI | `make test` |
| 2. Static checks | rustfmt, taplo, clippy `-D warnings` plus `undocumented_unsafe_blocks` (NFR-04, workspace `[lints]`), shellcheck, actionlint | Host, CI | `make fmt-check lint script-check` |
| 3. Config validation | Every shipped service file parses, and the set can be ordered | Host, CI | `make services-check` |
| 4. Supply chain | RustSec advisories, licenses, sources (`cargo deny`); secrets in history (`gitleaks`) | Host, CI | `make security` |
| 5. Image build | bitbake parse, then the full image with checksummed sources | Host (kas-container) | `make parse`, `make build` |
| 6. On device | The milestone checklists below | Phone over USB | manual, scripted where practical |

`make check` runs layers 1–4 and is what CI runs. `make ci` runs it inside the podman CI image
(`ci/Containerfile`), exactly as GitHub Actions does.

### Rules

- Code that can be split from I/O gets unit tests on the host. Code that only makes sense on the
  device (mounts, reboot, cgroups) is kept thin and covered by the device checklist.
- A bug found on the device gets a host test first, if its logic can run on the host.
- Tests never need root, network or the phone.
- Each checklist item names the requirement it verifies.

## On-device checklists

Preparation (every milestone): phone in fastboot mode (power off, then hold **Power + Volume Down**),
plugged **directly** into the PC, not through a hub. `fastboot devices` lists it.

### M1

Boot from RAM first, then install slot B. Only `boot_b` and `system_b` are written.

1. `export SHEEN_DEV_AUTHORIZED_KEYS=~/.ssh/id_ed25519.pub && make build`
2. `make boot-ram` boots the whole OS from RAM and writes nothing. Run checks 1–12 here first.
3. `make install-b` writes the rootfs to `system_b` over SSH and verifies it (the bootloader refuses
   to flash `system_b`, decision 23).
4. Put the phone back in fastboot, then `make flash-b` (flashes `boot_b`, sets slot B active, reboots).
   Run checks 1–13 and 15 again on the installed system, then check 14 last: it switches to slot A.

| # | Check | Expected | Req | Result |
|---|-------|----------|-----|--------|
| 1 | Screen during boot | Kernel console text on the framebuffer | FR-01 | Pass 2026-12-21 (RAM + slot B) |
| 2 | `ip link` on the PC | A new USB network interface appears; it gets `172.16.42.x` over DHCP | FR-10 | Pass 2026-12-21 (RAM + slot B) |
| 3 | `ping 172.16.42.1` | Replies | FR-10 | Pass 2026-12-21 (RAM + slot B) |
| 4 | `ssh root@172.16.42.1` | Logs in with the key | FR-11 | Pass 2026-12-21 (RAM + slot B) |
| 5 | `ssh -o PubkeyAuthentication=no root@172.16.42.1` | Refused, with no password prompt accepted | FR-11 | Pass 2026-12-21 (RAM + slot B) |
| 6 | `cat /proc/1/cmdline` | `/sbin/init` (sheen-init) | FR-01 | Pass 2026-12-21 (RAM + slot B) |
| 7 | `ps` | `sheen-supervisor`, `udhcpd`, `dropbear` running | FR-03 | Pass 2026-12-21 (RAM + slot B) |
| 8 | `cat /sys/fs/cgroup/sshd/cgroup.procs` | dropbear's PID and the PIDs of its session children | FR-05 | Pass 2026-12-21 (RAM + slot B) |
| 9 | `kill <dropbear pid>`, wait 2 s, reconnect | Works again; the log shows the exit and the restart | FR-04, FR-06 | Pass 2026-12-21 (RAM + slot B) |
| 10 | `kill <sheen-supervisor pid>` | A new supervisor starts within 10 s | FR-02 | Pass 2026-12-21 (RAM + slot B) |
| 11 | `cat /run/sheen/log` | Start, exit and restart lines with timestamps | FR-06, NFR-07 | Pass 2026-12-21 (RAM + slot B) |
| 12 | `cat /etc/sheen/dev-image` | The developer-image marker | T3 | Pass 2026-12-21 (RAM + slot B) |
| 13 | `reboot`, reconnect, then `dmesg \| grep -iE 'EXT4-fs.*(recover\|error)'` | Comes back with SSH; the grep prints nothing (no journal recovery, no ext4 errors) | FR-08 | To do (reworded 2026-12-21; the earlier pass checked only for errors) |
| 14 | In fastboot: `fastboot set_active a && fastboot reboot` | postmarketOS boots | NFR-01 |  |
| 15 | After check 10: `grep -l '^State:.*Z' /proc/[0-9]*/status` | Prints nothing: no zombie processes (works with BusyBox, whose `ps -o` support depends on its build options) | FR-02 | To do |

**If it doesn't come up:** go back to slot A (check 14) and read `dmesg`/`journalctl` there, look at the
on-screen kernel output, and check the risks in architecture.md (bootloader and AVB, cmdline, no pstore).
Nothing outside `boot_b` and `system_b` was written, so every failure can be undone.

### M2–M9

Each milestone adds its checklist here before it starts, built from the acceptance criteria in
requirements.md.
