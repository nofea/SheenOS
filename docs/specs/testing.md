# SheenOS testing and verification

Status: Approved 2026-12-07. Related: [requirements.md](requirements.md) · [roadmap.md](roadmap.md)

Codes used in the specs: *FR* and *NFR* are requirements ([requirements.md](requirements.md)), *decision N* is a row in [architecture.md](architecture.md#key-decisions), *T* is a threat ([security.md](security.md#threat-model)), *M* is a milestone ([roadmap.md](roadmap.md)).
A *developer image* has SSH over USB and test tools; a *release image* has neither.

## Test layers

| Layer | What | Where it runs | Command |
|-------|------|---------------|---------|
| 1. Unit tests | Pure logic: service-file parsing and limits, dependency ordering, when the runner starts a service (FR-03), restart policy and back-off (FR-04, `fr04_*`), killing what a previous supervisor left in a cgroup (FR-02, `fr02_*`, on fake cgroup files), the single-instance lock (FR-02, `fr02_*`), the exit status of `--check` (FR-07, `fr07_*`), app files, requests to the launcher and what it starts (T13, `t13_*`, on fake cgroup files), when a boot counts as good (NFR-01, `scripts/mark-boot-good-test.sh`), the copies made before an install, the comparison of partition tables and that of the EFS data (NFR-01, FR-38, T14, T18, `scripts/phone-copies-test.sh`), which kernel messages go to the log (NFR-07, `nfr07_*`), setting and restoring the clock (FR-22, `scripts/clock-test.sh`), waiting for the devices without letting a stuck one block the screen (FR-03, `scripts/settle-devices-test.sh`), touches, the swipe home, buttons, the volume level, the status bar, the app grid and their texts (FR-21, FR-22, with a real Wayland client and the shipped font), user lookup, a service's environment and its runtime directory (FR-05, `fr05_*`, which spawns `env` as the test's own user), log rotation, path builders. Written test-first for new logic | Host, CI | `make test` |
| 2. Static checks | rustfmt, taplo, clippy `-D warnings` plus `undocumented_unsafe_blocks` (NFR-04, workspace `[lints]`), shellcheck, actionlint | Host, CI | `make fmt-check lint script-check` |
| 3. Config validation | Every shipped service file parses, and the set can be ordered; every shipped app file parses; the `rmtfs` service has `-r` (FR-38, M3) | Host, CI | `make services-check apps-check` |
| 4. Supply chain | RustSec advisories, licenses, sources (`cargo deny`, for the platforms we build for, decision 34); secrets in history (`gitleaks`) | Host, CI | `make security` |
| 4b. Source pins | Every kas repo with a `url:` has a full 40-hex `commit:`, and nothing under `kas/` or `meta-sheenos/` uses `AUTOREV` (NFR-05) | Host, CI | `make pins-check` (first runs `scripts/check-pins-test.sh`, which proves that it rejects bad input) |
| 5. Image build | bitbake parse, then the full image with checksummed sources; from M3 the check of the C packages for known flaws (NFR-06, decision 45) | Host (kas-container) | `make parse`, `make build` |
| 5b. VM | The built image, in QEMU (decision 31): the checks that don't need phone hardware, listed under [VM test](#vm-test). A pass never ticks an on-device check | Host, after `make build` | `make vm-test` |
| 6. On device | The milestone checklists below | Phone over USB | manual, scripted where practical |

`make check` runs layers 1–4 and is what CI runs. `make ci` runs it inside the podman CI image
(`ci/Containerfile`), exactly as GitHub Actions does.

### Rules

- Code that can be split from I/O gets unit tests on the host. Code that only makes sense on the
  device (mounts, reboot, cgroups) is kept thin and covered by the device checklist.
- A bug found on the device gets a host test first, if its logic can run on the host.
- The tests of layers 1 to 4 never need root, network or the phone.
- Each checklist item names the requirement it verifies.

### VM test

`make vm-test` boots the image from the last `make build` in three QEMU VMs at once (decision 31) and takes about
90 seconds. Run it before every phone session.

| VM | M1 checks it runs |
|----|-------------------|
| Installed: rootfs on `system_b` | 4–8, 11, 12, 13, 18 (the partition table is compared before and after). The compositor starts only after `devices` has succeeded (FR-03). Part of M2 check 1: eudev has set up the devices, and the module tables match the phone's GPU, panel and touchscreen. The compositor finds the VM's touchscreen without a touch (FR-21). Also M2 checks 4 (the test app starts and reports that it can't connect), 6 (only that the touchscreen is found), 10 (the clock starts unset, is right after it was set and after a reboot, and is unset again when the clock chip lost its time) and 17 (a missing display is named and retried) |
| Crash: the same, with processes killed | 4, 9, 10, 15, 16. `boot-good`, unchanged, refuses to mark the slot while the compositor keeps failing (NFR-01). A kernel error shows up in the log (NFR-07). Also the runtime directory (FR-05), with a small test service: what the app user and another user may do in it, and that it's fresh after a crash of the service and of the supervisor. The launcher (M2 checks 9, 14 and 16, without a window): it starts a listed app once, as the app user in its own cgroup, answers unknown IDs with `0`, refuses `app`, `nobody` and root, and the apps end when the compositor's side hangs up or the launcher is killed. `sheen-launch`, a small dev-only tool, stands in for the compositor |
| RAM: rootfs as the ramdisk | 4, 17 |

What differs from the image: all three have a VM version of `usb-gadget.sh`. The first two also get a test service (`vm-runtime-dir`) and a
test app (`vm-app`). In the first, `boot-good` doesn't watch the compositor, which can't run without a display. So **no VM runs the
case where `boot-good` marks the slot with the compositor running**; M1 check 18 on the phone is the first test of that. A missing
touchscreen isn't covered either, but by M2 check 18.

**Added in M3** (roadmap.md): the data partition on a disk image (set up, unlock, wrong passphrase, refusal of other partitions), no journal recovery on `/data` after a reboot and a power-off, the bus policy as
several users, the privileges, the folder limits and the QRTR filter, each daemon's user, rights and cgroup, a restart of the bus, the firewall on a second network interface that isn't `usb0`, with a listener and with
broken rules, refused network times, and a boot without modem or Wi-Fi hardware. The VM has no display, so a small dev-only program sends the passphrase. The guard for the EFS partitions is tried on throwaway partitions. The second network is closed off, so no test needs the internet.
Only the phone can show the prompt, the radio, SMS, Wi-Fi, mobile data and real time servers.

It can't run M1 checks 1–3, 14 and 19: they need the screen, USB, the bootloader or fastboot. It doesn't test `boot.img`, the
device tree or the phone's own `usb-gadget.sh` either. When a check fails, it also prints the end of each VM's kernel
console.

Run on 2026-12-22 with rootfs `20261222145810`: all 23 steps pass in 51 s. Two throwaway copies broken on purpose both fail
it: one with password login allowed and sshd not restarted (checks 5, 9, 10, 15, 16, 18), one with a supervisor that
doesn't start (check 4).

Run on 2026-12-29 with rootfs `20261229110922` (`5df9c2a` plus the uncommitted M2 changes, built on another PC): every step
passes in 97 s, including the new ones for `boot-good`, the clock and the kernel's errors. This is the image for the M2 phone session.
One change to a host test in `sheen-launcher` came after it, which isn't part of any program.

## On-device checklists

Preparation (every milestone): phone in fastboot mode, plugged **directly** into the PC, not through a hub.
Unplug the cable first, because on USB power the phone turns itself back on. Hold **Power + Volume Down** until
fastboot appears, then plug in. `fastboot devices` lists it.

### Recovery

SheenOS has no second system to fall back to (NFR-01, decision 24). If an installed build is broken, put the
phone in fastboot and reinstall the last known-good images. Copies are kept outside the build output, in
`~/.local/share/sheenos/known-good/<rootfs timestamp>`, each with a `SHA256SUMS`.

**The known-good set is `20261229110922`**: it passed all M2 checks on 2026-12-29, and its folder has the file `PASSED`. The sets from
M1 are lost. What was on slot B before it, by our records rootfs `20261222145810`, was read into
`~/.local/share/sheenos/phone/20261229-171940-system`. `install-b` and `flash-b` can put that back too; it has no RAM-boot image.

```sh
GOOD=~/.local/share/sheenos/known-good/20261229110922   # the newest set with a file PASSED in it
(cd "$GOOD" && sha256sum -c SHA256SUMS)
make boot-ram DEPLOY="$GOOD"    # SheenOS from RAM, with SSH; writes nothing
make install-b DEPLOY="$GOOD"   # rootfs to system_b
make flash-b DEPLOY="$GOOD"     # back in fastboot: boot_b, then boots slot B
```

If the images are fine but slot B is no longer chosen, try `fastboot set_active b` first.

### M1

Boot from RAM first, then install slot B. SheenOS and `make install-b` and `make flash-b` write only `boot_b`, `system_b` and slot flags
(NFR-01).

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

**Kernel 7.3.7 run (2026-12-22):** the results below are for rootfs `20261222142327` (kernel
`7.3.7-sdm670-g9f87d772b907`, commit `8ccd99b`), on slot B after a RAM boot.
Checks 17–19 are for rootfs `20261222145810` (commit `ad410b5`, same kernel), which adds `boot-good`.
This run also showed that slot B stops booting after about three boots (architecture.md *Open items*).

**M1 closing run (2026-12-22):** checks 1–15 also passed on rootfs `20261222005817`, built from `28ebe9f` plus
the then uncommitted M1 changes, on slot B after a RAM boot that gave SSH. The 2026-12-21 image, which
predates the supervisor changes in `7ffe0f3`, had passed checks 1–12.

**NFR-05 check:** the rebuilt image's `.manifest` lists the same packages and versions as the
2026-12-21 one, saved as `build/manifest-20261221155359.baseline`; `diff` them. This is a proxy: the commits
differ and unchanged packages come from the build cache. Result: identical on 2026-12-22.
The pin check (layer 4b) is the lasting guard.

| # | Check | Expected | Req | Result |
|---|-------|----------|-----|--------|
| 1 | Screen during boot | Kernel console text on the framebuffer | FR-01 | Pass 2026-12-22 on the RAM boot and on slot B |
| 2 | `ip link` on the PC | A new USB network interface appears; it gets `172.16.42.x` over DHCP | FR-10 | Pass 2026-12-22 |
| 3 | `ping 172.16.42.1` | Replies | FR-10 | Pass 2026-12-22 |
| 4 | `ssh root@172.16.42.1` | Logs in with the key | FR-11 | Pass 2026-12-22 |
| 5 | `ssh -o PubkeyAuthentication=no root@172.16.42.1` | Refused, with no password prompt accepted | FR-11 | Pass 2026-12-22 |
| 6 | `cat /proc/1/cmdline` | `/sbin/init` (sheen-init) | FR-01 | Pass 2026-12-22 |
| 7 | `ps` | `sheen-supervisor`, `udhcpd`, `dropbear` running | FR-03 | Pass 2026-12-22 |
| 8 | `cat /sys/fs/cgroup/sshd/cgroup.procs` | dropbear's PID and the PIDs of its session children | FR-05 | Pass 2026-12-22 |
| 9 | `kill <dropbear pid>`, wait 2 s, reconnect | Works again; the log shows the exit and the restart | FR-04, FR-06 | Pass 2026-12-22 (dropbear restarted about 1 s after it exited) |
| 10 | `kill <sheen-supervisor pid>`, reconnect, then the same with `kill -9` | Each time: a new supervisor within 10 s, SSH works again (open sessions drop), and `ps` shows one `udhcpd` and one `dropbear` listener, each listed in its service's `cgroup.procs` | FR-02 | Pass 2026-12-22 (SSH back in 2.9 s after `SIGTERM`, 4.7 s after `SIGKILL`) |
| 11 | `cat /run/sheen/log` | Timestamped `started` and `exited` lines (a restart is one after the other), and output from a service itself | FR-06, NFR-07 | Pass 2026-12-22 |
| 12 | `cat /etc/sheen/dev-image` | The developer-image marker | T3 | Pass 2026-12-22 |
| 13 | `reboot`, reconnect, then `dmesg \| grep -iE 'EXT4-fs.*(recover\|error)'`. Then `poweroff` with the cable already out: send `nohup sh -c 'sleep 30; poweroff' >/dev/null 2>&1 &` over SSH and unplug within 30 s; it must stay off. Power on, and the same `dmesg` check | Reboots, then powers off; each time it comes back with SSH and the grep prints nothing (no journal recovery, no ext4 errors) | FR-08 | Pass 2026-12-22 (reboot took 18.5 s, same host key). Known limitation: with the cable plugged in it shuts down cleanly but starts again about 15 s later (M7) |
| 14 | From fastboot: `make boot-ram`, SSH in, `make install-b`, then `make flash-b` from fastboot | The RAM boot gives SSH, `system_b` verifies, and slot B boots | NFR-01 | Pass 2026-12-22 |
| 15 | After check 10: `grep -l '^State:.*Z' /proc/[0-9]*/status` | Prints nothing: no zombie processes (works with BusyBox, whose `ps -o` support depends on its build options) | FR-02 | Pass 2026-12-22 |
| 16 | From an SSH shell: `(sh -c 'sleep 1; exec sheen-supervisor' &); sleep 3` (the wait makes it a real orphan, so its parent is PID 1), then `ps` and `tail /run/sheen/log` | The second supervisor says another one is running and exits; SSH stays up, the service PIDs don't change, and nothing is added to the log by it | FR-02 | Pass 2026-12-22 |
| 17 | In a RAM boot, a minute after it starts: `grep boot-good /run/sheen/log` | "not running from system_b", and no slot is marked | NFR-01 | Pass 2026-12-22 |
| 18 | On slot B, a minute after `make flash-b` boots it: `grep boot-good /run/sheen/log`, and compare the partition tables with the copy on the PC (commands below) | "watching for 30 s: compositor dhcpd sshd", then "Marked boot successful"; only slot flags of A and B partitions and checksums differ, and `boot_b` is marked | NFR-01, T14 | Pass 2026-12-22 (byte 2743 went from `0x17` to `0x57`; nothing but the checksums changed besides it) |
| 19 | Reboot at least five times, waiting for SSH each time. Then turn the phone off with the cable out (M2 phone session), enter fastboot with the buttons, never by holding the power key while it runs, and `fastboot getvar all`. `fastboot reboot` starts it again | It never stops in fastboot; `slot-successful:b yes`, `slot-unbootable:b no` | NFR-01 | Pass 2026-12-22 (five reboots in a row, 18–19 s each; the table didn't change again; retry count still 2) |

**Comparing the tables for check 18** (`OLD` is the folder from `make save-phone`, before the install):

```sh
make save-tables                                 # reads both tables from the installed system; prints the folder
scripts/compare-tables.sh "$OLD" THAT_FOLDER
```

- **Allowed differences:** slot flags (byte 54 of a 128-byte entry; the entries start at byte 1024 of the primary file and at byte 0 of the backup)
  and the checksums in the two headers. Only entries of A and B partitions may differ in their flags: the bootloader's `fastboot set_active b` can change those. Report every one besides entry 14. Bytes are counted
  from 0 here. `boot_b` is entry 14, so its flags are byte 2742, which `cmp` calls 2743.
- **Anything else:** the script says `STOP`. Then don't reboot and don't flash. Keep both folders and ask.
- **A new mark or an old one?** `set_active b` clears the "successful" flag on this phone (seen 2026-12-29: `yes` before, `no` right
  after), and `make flash-b` prints `slot-successful:b` just before it reboots. `boot-good` then logs "Marked boot successful"; "slot b was
  already marked successful" would mean that this boot didn't make the mark.

`boot-good` also logs `Couldn't find cmdline arg: 'slot_suffix'` and `Unable to read boot slot property`. That is
harmless: the forced command line (decision 19) hides the bootloader's argument, and the script names the slot itself.

**Why check 14 changed:** it used to be `fastboot set_active a && fastboot reboot`, expecting postmarketOS.
That **failed** on 2026-12-22: slot A showed Android recovery ("No command"), because it holds stock Android,
not postmarketOS. The owner dropped postmarketOS as the fallback and made recovery from fastboot the
requirement (decision 24). The same day's run had already done exactly that, so it is the result for the new check.

**If it doesn't come up:** photograph the on-screen kernel output, then use `make boot-ram` for a shell
to inspect `system_b`. Also check the risks in architecture.md (bootloader and AVB, cmdline, no pstore).
Only `boot_b`, `system_b`, slot flags and, from M3, `userdata` are ever written, so [Recovery](#recovery) can put back a working build.

### M2

Preparation: the M1 follow-ups (kernel 7.x, supervisor lock, marking the slot good) have passed M1 checks 1–19 first. Install as in M1.
`boot_b` and `system_b` must come from the same build, or the kernel modules won't load and the screen stays off.

#### M2 phone session

Run on 2026-12-29 (results below). The next install can follow the same steps, from the images of its own build. The owner decides about every step that
writes to the phone.

The owner runs every step that involves the phone. Each part ends at a point where the phone can be left alone, and starts only after
the one before it passed. **Parts 0 to 2 write nothing to the phone's storage.** Use one terminal per part. Run
`devenv shell` in the project folder first, and paste this block once its prompt is there:

```sh
GOOD=~/.local/share/sheenos/known-good/YYYYMMDDHHMMSS      # the folder that `make keep-images` printed
OLD=~/.local/share/sheenos/phone/YYYYMMDD-HHMMSS-system   # from part 1 on: the folder that `make save-phone` printed
# Every RAM boot has a new host key, so it isn't checked. Use this for all commands in a RAM boot.
ram() { ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR root@172.16.42.1 "$@"; }
rtc() { echo "RTC is $(( $(date +%s) - $(ram cat /sys/class/rtc/rtc0/since_epoch) )) s behind the PC"; }
```

**Turning the phone off from SSH** (with the cable in, it would start again): run the first line with `ram` or `ssh root@172.16.42.1`,
then unplug within 30 s.

```sh
ram "nohup sh -c 'sleep 30; poweroff' >/dev/null 2>&1 &"
```

**Part 0, on the PC.** `make build` from the current code, `make vm-test`, and right after it passes `make keep-images`. It copies the three images to
`known-good/<timestamp>` and checks them against `SHA256SUMS`. From here on only that folder is used, never the build output. It
counts as known-good only after part 5, and has no file `PASSED` until then.

**Part 1, first RAM boot: save what is on the phone.** The phone is in fastboot.
1. `(cd "$GOOD" && sha256sum -c SHA256SUMS)`, then `make boot-ram DEPLOY="$GOOD"`. The home screen appears, with `--:--` as the time.
2. `make save-phone`. It only reads: both partition tables, `boot_b` and the whole of `system_b`. It finds the partitions by name,
   compares checksums made on the phone and on the PC, and stops if there isn't enough space or anything else is off. It prints the
   folder, which is `OLD` from now on. The folder is private to the user, because the rootfs holds the phone's SSH host key.
3. `rtc`, and note the number. Then turn the phone off as above and leave it off for at least 5 minutes.

**Part 2, second RAM boot: the clock chip and the checks.** Enter fastboot with the buttons.
1. `make boot-ram DEPLOY="$GOOD"`, then `rtc`. The number must be within 3 s of the one from part 1. **If it isn't, stop:** the RTC
   pauses or resets while the phone is off, and the design of the clock has to be decided again (decision 37).
2. M1 checks 4 and 17, then M2 checks 1 to 11, 14, 16 and 18, with `ram` in place of `ssh root@172.16.42.1`. For check 10, set the clock with
   `ram "sh /usr/libexec/sheen/clock.sh set $(date +%s)"`; its reboot and power-off need the installed image.
3. Turn the phone off.

**Part 3, install: the first writes** (`boot_b`, `system_b`, and the slot flags through the bootloader).
1. From fastboot: `make boot-ram DEPLOY="$GOOD"`, then `make install-b DEPLOY="$GOOD"`. It must end with "system_b verified".
2. Turn the phone off, enter fastboot, then `make flash-b DEPLOY="$GOOD"`. Note the `slot-successful:b` that it prints.
3. `ssh-keygen -R 172.16.42.1`, then M1 checks 4, 18 and 7, in this order and before any reboot, because the log is in RAM.

**Part 4, checks on the installed image.** M2 checks 1 to 9, 11, 14 and 16. Then check 10 and M1 check 13 together, since both need a reboot
and a power-off. That is also M2 check 15.

**Part 5, measurements and the last checks.** M2 checks 12 and 13, then M1 check 19, and M2 check 17 last. When all have passed, the images in
`$GOOD` are the known-good set: `touch "$GOOD/PASSED"`.

**The way back** if the installed system fails in parts 3 to 5. `OLD` is the folder from part 1:

```sh
make boot-ram DEPLOY="$GOOD"    # from fastboot; this image has passed part 2
make install-b DEPLOY="$OLD"
# turn the phone off, enter fastboot
make flash-b DEPLOY="$OLD"
```

The copies of the partition tables are for comparison only. Restoring one would need a procedure of its own, approved by the owner.

#### M2 checks

**Driver run before the compositor (2026-12-22):** a RAM boot of rootfs `20261222170410` (commit `9a5069b`), with slot B
unchanged. It doesn't replace the checks below, which need the installed image and, from check 2 on, the compositor.
- **Display and GPU:** boot text stayed on the screen, `kmscube` ran at a steady 59.9 fps at 1080 × 2220 on
  freedreno's `FD615`, and the text console came back after it. No GPU fault or firmware error.
- **Touch and keys:** raw events only. Taps in the four corners and a swipe match the panel's axes, without rotation or
  scaling. The power and volume keys each give a press and a release. No I2C errors in about 150 s, which is too
  short to rule them out.
- **Services and power:** `devices` finished about 0.9 s after it started, SSH stayed up, and the battery (59%, charging)
  and charger report. The kernel console setting for the VM left the phone's console as it was (M1 check 1).

**First compositor run (2026-12-23):** a RAM boot of rootfs `20261222175705` (commit `cebeec7`), with slot B unchanged. The
checks still have to pass on the installed image.
- **Screen (owner):** plain dark blue, then the test app's green bar sweeping smoothly from left to right, then dark blue again
  once the app was stopped.
- **Checks 1–5:** the drivers are loaded; the compositor runs as its own user, and `card0` and the input nodes belong to
  its group; it draws with freedreno's `FD615` at 1080 × 2220. The test app names the same renderer and ran at a steady
  59.9 fps for about 35 s.
- **Check 16, in part:** the app runs as `app`, which was refused `/dev/input/event*`, `/dev/dri/card0` and deleting the Wayland
  socket. `nobody` couldn't reach the socket, and the compositor refused root. The launcher's socket doesn't exist yet.
- **Found:** the compositor's first start failed because `card0` wasn't there yet: the supervisor didn't wait for a run-once
  service with `on-failure` to finish. Fixed the same day (`fr03_*` host test, and a VM check that fails on that image and
  passes on the next one).
- **Known:** the display clock warnings while `msm` loads are the ones in architecture.md *Open items*, with the same call trace.

**Input run (2026-12-23):** a RAM boot of rootfs `20261223010333` (commit `cebeec7` plus uncommitted changes), slot B unchanged.
- **Touch (owner):** a red circle appeared wherever he touched, and followed his fingers when he dragged. The app's log has touches close
  to all four corners, in the middle, and two fingers at once.
- **Swipe home:** the screen went to plain dark blue, and both the app and the compositor kept running. There is no home screen
  to see yet.
- **Power key (owner):** the screen went fully dark and the moving app came back with the next press, three times; a tap on the dark
  screen did nothing. No new kernel message.
- **Volume keys (owner):** the bar near the top grew with volume up, shrank with volume down, and disappeared after about 2 seconds.
- **Start order:** `devices` finished at 2.913 s and the compositor started at 2.928 s, at the first try.
- **Frame rate:** 59.7–59.9 fps, except 44.5 and 33.7 in the two reports around the screen-off times. That adds up to about 3.5 s
  without frames, against 2.7 s of screen off. The rest fits the panel taking about 0.25 s to come back each time, which wasn't measured.
- **Clock:** the RTC kept counting across the restart into fastboot and the RAM boot (the difference from the PC's clock stayed
  1797867321 s).
- **Found:** the log said "no touchscreen found" although there was one. libinput had the devices waiting, but the event loop only
  fetched them with the first touch. Fixed the same day, not yet seen on the phone. The VM has a touchscreen now to
  check it: that check fails without the fix and passes with it (rootfs `20261223012610`). The log also names the input devices
  when the display fails.

**M2 session (2026-12-29):** rootfs `20261229110922` (`5df9c2a` plus the then uncommitted M2 changes), two RAM boots and then installed on
slot B. The commands were run from the PC on the owner's request; the owner did the buttons, cable, screen and touch, and approved the
install before the first write. Raw log: `~/.local/share/sheenos/m2-session.log`.
- **Saved first:** slot B and both partition tables, in `phone/20261229-171940-system`. Its services are exactly boot-good, dhcpd, sshd and
  usb-gadget, which fits `20261222145810`, but nothing in it names the build.
- **RTC over a power-off:** 1797867342 s behind the PC before and after about 11 minutes, of which the phone was off for around 5. So it keeps
  counting while the phone is off. On 2026-12-23 the difference was 1797867321 s: the RTC loses about 3.5 s a day, if both readings are right,
  and so does the phone's time until it is set again.
- **M1 checks on the installed image:** 4 and 7 pass. 13: a clean reboot and clean power-offs with the cable out, no recovery. One boot logged
  "recovery complete", after the owner had forced the phone off with the power key; the clock was right after that too. 17 passes in the RAM
  boot. 18: "Marked boot successful" at 32.9 s, and `compare-tables.sh` found nothing but slot flags of A and B partitions and checksums (copy:
  `phone/20261229-173646-tables`). 19: after all these boots `slot-successful:b yes`, `slot-unbootable:b no`, retry count 2.
- **Found:** without the GPU firmware Mesa falls back to `softpipe`, and the compositor runs on that. Nobody looked at the screen then.
- **Touch controller:** no I2C or `rmi` error in the kernel log of any boot that was looked at. The longest of them ran for about 9.5 minutes.

| # | Check | Expected | Req | Result |
|---|-------|----------|-----|--------|
| 1 | After boot: `lsmod` | `msm`, `panel_samsung_s6e3fa7`, `rmi_i2c`, `evdev`, `qcom_fg` (battery), `qcom_smbx` (charger) and `rtc_pm8xxx` are loaded | FR-20, FR-21 | Pass 2026-12-29 |
| 2 | `ps \| grep -E 'udevd\|sheen-compositor'`, and `ls -l /dev/dri/card* /dev/input/event*` | udevd runs; `sheen-compositor` runs as `compositor` (`ps` shows only `composit`); these nodes belong to the group `compositor` and give others no access. `/dev/dri/renderD*` is open to apps on purpose | FR-20, T9 | Pass 2026-12-29 |
| 3 | `grep -E ' kernel: .*(adreno\|a6[0-9][0-9]_\|zap)' /run/sheen/log`, then `grep 'compositor: ' /run/sheen/log \| grep -i renderer` | The first prints nothing. The second names `FD615`, not llvmpipe or softpipe | FR-20 | Pass 2026-12-29 (`FD615`) |
| 4 | Open the test app, then `grep -E 'GL renderer\|frames per second' /run/sheen/log \| tail` | `FD615` again and about 60 frames per second; the bar moves smoothly | FR-20 | Pass 2026-12-29 (`FD615`, 59.8 fps) |
| 5 | `grep 'compositor: ' /run/sheen/log \| grep 2220` | The mode is 1080 × 2220, the panel's native one | FR-20 | Pass 2026-12-29 |
| 6 | Tap targets in all four corners and swipe across the screen | Each touch acts where the finger is | FR-21 | Pass 2026-12-29 (owner) |
| 7 | Press the power key twice | The screen turns off, then on again with the same content | FR-21 | Pass 2026-12-29 (owner) |
| 8 | Press volume up, then volume down | An on-screen level appears and moves each way | FR-21 | Pass 2026-12-29 (owner) |
| 9 | Tap the test app in the grid, then swipe up from the bottom edge | The app opens, then the home screen returns | FR-22 | Pass 2026-12-29 (owner) |
| 10 | Look at the bar before the clock is set, run `make set-clock` on the PC, then watch for two minutes. Then `reboot`, and later a power-off of at least 5 minutes. After each, compare `ssh root@172.16.42.1 date +%s; date +%s` | First `--:--`, then the PC's time in the built-in time zone, advancing by itself. After the reboot and the power-off the two numbers differ by at most 5 | FR-22 | Pass 2026-12-29: `--:--` first (RAM boot), then right. After five reboots -2 to 0 s, after three clean power-offs -1 s each. How long the longest power-off was wasn't recorded; the log allows about 5 minutes at most |
| 11 | Start with the battery below about 90%, plugged in. Compare the bar with `cat /sys/class/power_supply/qcom-battery/capacity`; compare again after it has changed by at least 1% | The level matches both times (the bar follows within 5 s), without a restart | FR-22 | Pass 2026-12-29: 82, 84 and 87% matched; within one boot it went from 87 to 88% in the bar and in sysfs, and the compositor kept its PID |
| 12 | Three times, from the powered-off phone with the cable out: press the power key and start timing at that moment; stop when the home screen appears | Every run meets the target, ≤ 30 s | NFR-02 | Pass 2026-12-29: 16 to 17 s in all three runs, timed by hand by the owner (single times not given) |
| 13 | As described under *Check 13* below, ten taps | The median meets the target, ≤ 80 ms | NFR-08 | Pass 2026-12-29: median about 70 ms, 8 to 9 frames of 8.3 ms for each of the ten taps |
| 14 | Open the test app and note `pidof sheen-test-app` (there must be one). `kill -9 $(pidof sheen-compositor)`, wait 10 s, then `pidof sheen-test-app` | The home screen is back within 10 s, and the last command prints nothing | FR-02, FR-04 | Pass 2026-12-29 (compositor back after 2 s, the app gone) |
| 15 | M1 checks 4, 7 and 13 | Still pass | FR-08, FR-11 | Pass 2026-12-29 |
| 16 | The commands under *Check 16* below, with the test app open | As shown there | T11, T13, FR-05 | Pass 2026-12-29, in the RAM boot and installed |
| 17 | The commands under *Check 17* below, as the last check of all | Without the file, SSH works and the log names `a630_sqe.fw`. With it, the home screen is back | NFR-07 | Pass 2026-12-29: "failed to load a630_sqe.fw" in the log, SSH works; `FD615` and the home screen (owner) with the file back |
| 18 | In a RAM boot: `rmmod rmi_i2c; kill -9 $(pidof sheen-compositor)`, wait 15 s, `grep 'no touchscreen' /run/sheen/log`. Then `modprobe rmi_i2c` and tap the test app | The home screen comes back without a touchscreen, and the log says that none was found. After `modprobe` the touch works again | FR-21, NFR-07 | Pass 2026-12-29 |

**Check 13.** Open the test app and film the screen in slow motion, 120 frames per second or more, with one finger tapping ten times, about a
second apart. Film from the side if possible, so that the moment of contact shows. The video's real frame rate may differ from what the camera
says, and a messenger may change it: compare the times between taps in the video with the `finger 0 down` lines in the app's log. For each
tap, count the frames from the one where the finger is at rest on the glass to the first where the background changes, and multiply by the
length of a frame. Report the median.

On 2026-12-29 the video ran at 120 frames per second (119.6 to 120.8 against the log), so one frame is 8.3 ms and a single tap is
accurate to about that. It was filmed from above, so the real contact may be slightly earlier than the frame that was counted. Video:
`~/.local/share/sheenos/m2-touch-delay.mp4`. The first target, 50 ms, was an assumption; the owner changed it to 80 ms after this.

**Check 16.** Open the test app on the phone, then run this over SSH. Nothing in it may print `ALLOWED`:

```sh
ssh root@172.16.42.1 sh -s <<'EOF'
ps | grep -E 'sheen-test-app|sheen-compositor' | grep -v grep     # expected: users app and composit(or)
refused() { if su -s /bin/sh "$1" -c "$2" 2>&1; then echo "ALLOWED: $1: $2"; fi; }
for node in /dev/input/event* /dev/dri/card*; do refused app ": < $node"; done      # Permission denied, each
refused app "sheen-launch touch-test"                                               # Permission denied
refused app "rm -f /run/services/compositor/wayland-0"                              # Permission denied
refused nobody "WAYLAND_DISPLAY=/run/services/compositor/wayland-0 sheen-test-app"  # can't reach the compositor
refused root "WAYLAND_DISPLAY=/run/services/compositor/wayland-0 sheen-test-app"    # connection closed
grep 'refused a connection' /run/sheen/log | tail -n 1                              # "... runs as user 0"
EOF
```

Then start it as the app user, with the command under *Starting a graphical program over SSH*: its window opens. Stop it with
`ssh root@172.16.42.1 'kill $(pidof sheen-test-app)'`.

**Check 17.** It needs a reboot, because the kernel loads the firmware once per boot and keeps it in memory (`adreno_load_fw`, 7.3.7
source). Until 2026-12-29 this check renamed the file in a RAM boot and restarted the display, which tested nothing. Moved to the installed
image by the owner.

```sh
ssh root@172.16.42.1 'mv /lib/firmware/qcom/a630_sqe.fw /lib/firmware/qcom/a630_sqe.off && sync && reboot'
# wait for SSH
ssh root@172.16.42.1 'grep a630_sqe /run/sheen/log'
ssh root@172.16.42.1 'mv /lib/firmware/qcom/a630_sqe.off /lib/firmware/qcom/a630_sqe.fw && sync && reboot'
# wait for the home screen
ssh root@172.16.42.1 'ls -l /lib/firmware/qcom; grep a630_sqe /run/sheen/log'   # the file is back, and no error
```

If SSH doesn't come up without the file, put the phone in fastboot and write the same rootfs again. `boot_b` stays as it is:

```sh
make boot-ram DEPLOY="$GOOD"
make install-b DEPLOY="$GOOD"
ram reboot
ssh-keygen -R 172.16.42.1
make set-clock
```

**Test app against another compositor (2026-12-22, on the PC):** `sheen-test-app` ran at 60 fps on a headless Weston 16, with
no protocol error. That was a one-off by hand, and shows that the app doesn't depend on our compositor's behaviour.
The comparison found that our compositor didn't name the GPU, which would have left apps without it.

**Starting a graphical program over SSH** (dev images). It has to run as the app user, because the compositor accepts no one
else (decision 32). `PROGRAM` is `sheen-test-app` or any other. Works on the phone (2026-12-23). The image has no `timeout` command: stop the program with `kill`.

```sh
ssh root@172.16.42.1 "su -s /bin/sh app -c 'WAYLAND_DISPLAY=/run/services/compositor/wayland-0 PROGRAM'"
```

### M3

**Needed:** an active SIM without a PIN, a second phone, a WPA2 network whose devices can reach each other (many guest networks separate them; use a password that isn't used
elsewhere), a second device on it that isn't the PC with the cable, and a WPA3 network if there is one.

**Secrets.** The owner types phone numbers, passwords and the passphrase. They, the IMEI and SMS texts never go into this file, a log, a chat or a command line, because arguments show up in
`ps` and in the shell's history: use `nmcli --ask`, write an SMS outside any recorded session, print only the state and registration lines of `mmcli`, and search for a secret by reading it without
echo and passing it on standard input.

#### M3 phone session

This list is complete; the *M2 phone session* explains the steps and has the shell functions. Exact commands are added when each part is built.

**EFS rule, in every part:** if `make check-efs` finds a difference, stop. Turn the phone off, install nothing, boot no M3 image again, only `$KNOWN`, and tell the agent.

- **Part 0, on the PC.** `SHEEN_DEV_AUTHORIZED_KEYS` as in M1 step 1; `make build` with a passed check for known flaws, `make vm-test`, `make keep-images`. The agent sums up the report.
  Set `KNOWN` to the folder of `20261229110922` and `GOOD` to the new one.
- **Part 1, save.** `make boot-ram DEPLOY="$KNOWN"` (it has no modem service), then `make save-phone`. Its folder is `OLD`, the way back. The first such folder with
  EFS copies is also `EFS`, the only reference, and is never replaced. Turn the phone off. **Without it, part 2 doesn't start.**
- **Part 2, RAM boot of `$GOOD`; writes nothing.** Networks are forgotten when it ends.
  1. M1 checks 4 and 17; M2 checks 1, 2, 4 to 9, 11, 14 and 16.
  2. M3 checks 5 to 9 (in 8 without its reboot) and 11 to 16, then 19 in the same boot, because the log is in RAM.
  3. A boot of its own without the SIM: check 18. SIM back in.
  4. `make check-efs`, then turn the phone off.
- **Part 3, install.** RAM boot of `$GOOD`, `make install-b DEPLOY="$GOOD"`, off, fastboot, `make flash-b DEPLOY="$GOOD"`, `ssh-keygen -R 172.16.42.1`. On the first boot, before any other: M1 checks 4, 18 and 7; the shell says that the
  data isn't set up; the time is `--:--`. Then check 1, when the owner decides that `userdata` may go.
- **Part 4, installed,** in this order: checks 2, 3, 7, 8, 9, 11, 4, 12, 14, 15, 19 (before the next reboot), 10, 17 (starts inside 10) and 20. Then M1 checks 5, 10, 15 and 13; for 13,
  write a file to `/data` first, and search `dmesg` after the passphrase. Then M2 checks 1, 2, 4 to 11, 14 and 16. M2 check 10 with Wi-Fi and mobile data off.
- **Part 5, last.** Checks 21 and 22, M1 check 19, `make check-efs`. Then `touch "$GOOD/PASSED"`.

**The way back** is that of M2, with `$KNOWN` in place of `$GOOD` for the RAM boot. It leaves `userdata` alone. M2 checks 13, 17 and 18 aren't repeated, because M3 doesn't change what they test.

#### M3 checks

| # | Check | Expected | Verifies |
|---|-------|----------|----------|
| 1 | `make setup-data`: abort it once; try a short passphrase; then do it | The abort and the short one change nothing. It names the partition and its size, asks for a typed confirmation and twice for the passphrase. The prompt then appears without a restart | FR-51 |
| 2 | Restart the phone | The prompt appears by itself. *Later* closes it, an app opens, *Unlock* brings the prompt back over the app. Home screen, SSH and signal work, Wi-Fi and mobile data are off. A wrong passphrase gives a message; the right one opens `/data` without a restart | FR-51, T19 |
| 3 | Search for the passphrase in the log, `/run`, `/var` and, during an unlock, in all process arguments; read the header of `userdata` | Not found; LUKS2, argon2id, at least 512 MiB | FR-51, T1, T19 |
| 4 | Kill the compositor, then the supervisor, each before and after the unlock | Locked: the prompt returns. Open: no prompt, `/data` stays, Wi-Fi and the modem are back within 2 minutes | FR-02, FR-51 |
| 5 | State of the modem and Wi-Fi processors, and the log | Both are running, the Wi-Fi interface exists, no firmware error | decision 41 |
| 6 | Arguments of `rmtfs`; the read-only flag of the four partitions; kill `rmtfs`; `make check-efs` | `-r -P -s`; all four are read-only; the kernel log shows that the modem stopped and started, and it registers again; no difference | FR-38, T18 |
| 7 | State and registration in `mmcli -m any` | Registered on the home network, on the installed system also before the passphrase | FR-30 |
| 8 | SMS to and from the second phone, with text that isn't only ASCII. Installed: receive one before the passphrase, then reboot | Both arrive unchanged; the received one is stored on the SIM and is still there | FR-30 |
| 9 | Join the WPA2 network with `nmcli`; before that, once with a wrong password | An error for the wrong one, an address with the right one. On the phone, the name and the password are found only in `/data` and `/run`, readable by root only | FR-35 |
| 10 | Reboot, passphrase. Then turn the phone off, RAM boot of `$GOOD`, `make install-b DEPLOY="$GOOD"`, reboot, new host key, start of check 17, passphrase | It joins the network by itself both times | FR-35, FR-51 |
| 11 | Set up the mobile connection; Wi-Fi off, then `curl`. Installed: reboot, passphrase, `curl` again. Read the saved connection | Works over the mobile interface, the second time without a command. The connection is limited to the home network | FR-31 |
| 12 | Both connected; turn off the access point; turn it on again | Traffic uses Wi-Fi, moves to mobile data within 60 s, and back within 60 s | FR-31 |
| 13 | Join a WPA3 network | Works, or is recorded as an open item | FR-35 |
| 14 | From the second device: first show that it reaches the phone (its hardware address is in the neighbour table). Start a listener on all addresses of the phone. Scan TCP and UDP over IPv4 and IPv6, ping, and try SSH to 172.16.42.1 with a route through the phone's Wi-Fi address | Nothing answers, and the drop counter rises each time. SSH over USB works. The loaded rules cover the mobile interface too. A scan from outside is optional, because operators filter too | FR-36, T15 |
| 15 | As root, as a control, then as `app` and `compositor`: read the modem, send an SMS, ask NetworkManager and wpa_supplicant, listen for their signals while the signal level changes. As `sheen-telephony`: send an SMS. Read `Seccomp`, `NoNewPrivs` and `CapEff` in `/proc/<pid>/status` of every service and a running app | Works as root; everything else is refused with an access error, and nothing is heard. Every process has a filter and only its listed capabilities (the QRTR refusal itself is tested in the VM) | T17 |
| 16 | The signal in the status bar; go somewhere with less signal; kill ModemManager until the supervisor waits longer than 10 s | Shows and changes; the sign for no signal within 10 s, and the level again later | FR-22 |
| 17 | After the install of check 10, look at the time before the passphrase, then enter it, which connects. Then disconnect, set the clock one hour wrong, and connect. Reboot and don't enter the passphrase | `--:--`, then right within 5 minutes; right again within 5 minutes; still right after the reboot | FR-37, T16 |
| 18 | Without the SIM | Home screen and SSH work, the bar shows no signal, the log says that the SIM is missing | FR-22, NFR-07 |
| 19 | Search the log, both files, for the test number, the SMS text, the IMEI, and the name and password of the Wi-Fi network | Not found | NFR-07 |
| 20 | Hide the modem's firmware as M2 check 17 does for the GPU, reboot, put it back | The phone boots, SSH works, the log names the file | NFR-07 |
| 21 | As M2 check 12, but stop when the home screen or the prompt on it appears | At most 30 s | NFR-02 |
| 22 | `make verify-phone`; then add a file and change one, and again; put both back, and again | No difference; names both; no difference | FR-53, T2 |

### M4–M9

Each milestone adds its checklist here before it starts, built from the acceptance criteria in
requirements.md.
