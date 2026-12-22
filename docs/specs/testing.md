# SheenOS testing and verification

Status: Approved 2026-12-07. Related: [requirements.md](requirements.md) · [roadmap.md](roadmap.md)

## Test layers

| Layer | What | Where it runs | Command |
|-------|------|---------------|---------|
| 1. Unit tests | Pure logic: service-file parsing and limits, dependency ordering, when the runner starts a service (FR-03), restart policy and back-off (FR-04, `fr04_*`), killing what a previous supervisor left in a cgroup (FR-02, `fr02_*`, on fake cgroup files), the exit status of `--check` (FR-07, `fr07_*`), user lookup and a service's environment (FR-05, `fr05_*`, which spawns `env` as the test's own user), log rotation, path builders. Written test-first for new logic | Host, CI | `make test` |
| 2. Static checks | rustfmt, taplo, clippy `-D warnings` plus `undocumented_unsafe_blocks` (NFR-04, workspace `[lints]`), shellcheck, actionlint | Host, CI | `make fmt-check lint script-check` |
| 3. Config validation | Every shipped service file parses, and the set can be ordered | Host, CI | `make services-check` |
| 4. Supply chain | RustSec advisories, licenses, sources (`cargo deny`); secrets in history (`gitleaks`) | Host, CI | `make security` |
| 4b. Source pins | Every kas repo with a `url:` has a full 40-hex `commit:`, and nothing under `kas/` or `meta-sheenos/` uses `AUTOREV` (NFR-05) | Host, CI | `make pins-check` (first runs `scripts/check-pins-test.sh`, which proves that it rejects bad input) |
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

Preparation (every milestone): phone in fastboot mode, plugged **directly** into the PC, not through a hub.
Unplug the cable first, because on USB power the phone turns itself back on. Hold **Power + Volume Down** until
fastboot appears, then plug in. `fastboot devices` lists it.

### Recovery

SheenOS has no second system to fall back to (NFR-01, decision 24). If an installed build is broken, put the
phone in fastboot and reinstall the last known-good images. Copies are kept outside the build output, in
`~/.local/share/sheenos/known-good/<rootfs timestamp>`, each with a `SHA256SUMS`:

```sh
GOOD=~/.local/share/sheenos/known-good/20261222005817
(cd "$GOOD" && sha256sum -c SHA256SUMS)
make boot-ram DEPLOY="$GOOD"    # SheenOS from RAM, with SSH; writes nothing
make install-b DEPLOY="$GOOD"   # rootfs to system_b
make flash-b DEPLOY="$GOOD"     # back in fastboot: boot_b, then boots slot B
```

If the images are fine but slot B is no longer chosen, try `fastboot set_active b` first.

### M1

Boot from RAM first, then install slot B. Only `boot_b` and `system_b` are written.

1. `export SHEEN_DEV_AUTHORIZED_KEYS=~/.ssh/id_ed25519.pub && make build`
2. `make boot-ram` boots the whole OS from RAM and writes nothing. Run checks 1–12 here first
   (closing run: check 4 only).
3. `make install-b` writes the rootfs to `system_b` over SSH and verifies it (the bootloader refuses
   to flash `system_b`, decision 23).
4. Put the phone back in fastboot, then `make flash-b` (flashes `boot_b`, sets slot B active, reboots).
   On the installed system run checks 1–12, then 15 (before the reboot, which would clear any zombies),
   then 13. Steps 2–4 are themselves check 14.

**Host keys:** every RAM boot has a new SSH host key, and `make install-b` replaces the installed one.
For a RAM boot use `ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null root@172.16.42.1`.
After `make flash-b`, run `ssh-keygen -R 172.16.42.1` once and accept the new key. It must not change again
across the reboot in check 13 (decision 22).

**Closing run (2026-12-22):** the results below are for rootfs `20261222005817`, built from `28ebe9f` plus
the then uncommitted M1 changes, on slot B after a RAM boot that gave SSH. The 2026-12-21 image, which
predates the supervisor changes in `7ffe0f3`, had passed checks 1–12.

**NFR-05 check:** the rebuilt image's `.manifest` lists the same packages and versions as the
2026-12-21 one, saved as `build/manifest-20261221155359.baseline`; `diff` them. This is a proxy: the commits
differ and unchanged packages come from the build cache. Result: identical on 2026-12-22.
The pin check (layer 4b) is the lasting guard.

| # | Check | Expected | Req | Result |
|---|-------|----------|-----|--------|
| 1 | Screen during boot | Kernel console text on the framebuffer | FR-01 | Pass 2026-12-22 |
| 2 | `ip link` on the PC | A new USB network interface appears; it gets `172.16.42.x` over DHCP | FR-10 | Pass 2026-12-22 |
| 3 | `ping 172.16.42.1` | Replies | FR-10 | Pass 2026-12-22 |
| 4 | `ssh root@172.16.42.1` | Logs in with the key | FR-11 | Pass 2026-12-22 |
| 5 | `ssh -o PubkeyAuthentication=no root@172.16.42.1` | Refused, with no password prompt accepted | FR-11 | Pass 2026-12-22 |
| 6 | `cat /proc/1/cmdline` | `/sbin/init` (sheen-init) | FR-01 | Pass 2026-12-22 |
| 7 | `ps` | `sheen-supervisor`, `udhcpd`, `dropbear` running | FR-03 | Pass 2026-12-22 |
| 8 | `cat /sys/fs/cgroup/sshd/cgroup.procs` | dropbear's PID and the PIDs of its session children | FR-05 | Pass 2026-12-22 |
| 9 | `kill <dropbear pid>`, wait 2 s, reconnect | Works again; the log shows the exit and the restart | FR-04, FR-06 | Pass 2026-12-22 (back in about 2.3 s) |
| 10 | `kill <sheen-supervisor pid>`, reconnect, then the same with `kill -9` | Each time: a new supervisor within 10 s, SSH works again (open sessions drop), and `ps` shows one `udhcpd` and one `dropbear` listener, each listed in its service's `cgroup.procs` | FR-02 | Pass 2026-12-22 (back in about 1.8 s after `SIGTERM`, 2.6 s after `SIGKILL`) |
| 11 | `cat /run/sheen/log` | Timestamped `started` and `exited` lines (a restart is one after the other), and output from a service itself | FR-06, NFR-07 | Pass 2026-12-22 |
| 12 | `cat /etc/sheen/dev-image` | The developer-image marker | T3 | Pass 2026-12-22 |
| 13 | `reboot`, reconnect, then `dmesg \| grep -iE 'EXT4-fs.*(recover\|error)'`. Then `poweroff` with the cable unplugged (send it over SSH and unplug right away), power on, and the same `dmesg` check | Reboots, then powers off; each time it comes back with SSH and the grep prints nothing (no journal recovery, no ext4 errors) | FR-08 | Pass 2026-12-22 (same host key after the reboot). Known limitation: with the cable plugged in it shuts down cleanly but starts again about 15 s later (M7) |
| 14 | From fastboot: `make boot-ram`, SSH in, `make install-b`, then `make flash-b` from fastboot | The RAM boot gives SSH, `system_b` verifies, and slot B boots | NFR-01 | Pass 2026-12-22 (check changed, see below) |
| 15 | After check 10: `grep -l '^State:.*Z' /proc/[0-9]*/status` | Prints nothing: no zombie processes (works with BusyBox, whose `ps -o` support depends on its build options) | FR-02 | Pass 2026-12-22 |

**Why check 14 changed:** it used to be `fastboot set_active a && fastboot reboot`, expecting postmarketOS.
That **failed** on 2026-12-22: slot A showed Android recovery ("No command"), because it holds stock Android,
not postmarketOS. The owner dropped postmarketOS as the fallback and made recovery from fastboot the
requirement (decision 24). The same day's run had already done exactly that, so it is the result for the new check.

**If it doesn't come up:** photograph the on-screen kernel output, then use `make boot-ram` for a shell
to inspect `system_b`. Also check the risks in architecture.md (bootloader and AVB, cmdline, no pstore).
Only `boot_b` and `system_b` are ever written, so [Recovery](#recovery) can put back a working build.

### M2–M9

Each milestone adds its checklist here before it starts, built from the acceptance criteria in
requirements.md.
