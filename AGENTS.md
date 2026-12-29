# SheenOS: guide for coding agents

SheenOS is a Rust + Yocto daily-driver OS for one phone, the Google Pixel 3a (`sargo`: Snapdragon 670,
eMMC, A/B partitions). It reuses the mainline kernel, firmware and the modem and audio daemons, and owns
everything from PID 1 up. Read the specs before changing anything. This file only holds what you
can't learn quickly from the code.

## Specs (`docs/specs/`)

| File | Holds |
|------|-------|
| `requirements.md` | What the OS must do, as FR/NFR IDs with acceptance criteria |
| `architecture.md` | **Binding** decisions (numbered table), components, boot chain, partitions, open items |
| `security.md` | Threat model, secure-coding baseline, accepted and pending risks |
| `roadmap.md` | Milestones M1–M9 and what's in progress |
| `testing.md` | Test layers and on-device checklists |

- There is one spec of each kind for the whole project. Update the existing file; never add one per milestone.
- Never delete a decision row. Mark it *Superseded by #N*. If a better design contradicts a decision, flag it to the owner before acting.
- A change that adds a service, data store, daemon, production dependency or hosting change is a
  system-level decision. Write a decision card and get it approved before building.

## Status

M1 (boot to own init + USB SSH): done 2026-12-22, including its follow-ups (kernel 7.3.7, supervisor lock, marking slot B as
booted). M2 (display, compositor, touch): done 2026-12-29 on rootfs `20261229110922`, which is also the known-good set. M3 (encrypted data
partition, then D-Bus, modem and Wi-Fi) is in progress on branch `m3-dbus-modem-wifi`; its tasks are in roadmap.md, in order. The smithay update waits for its next release.

Install flow (decision 23): `make vm-test`, `make keep-images`, `make boot-ram`, `make save-phone`, `make install-b`, then `make flash-b`,
all from the kept images (`DEPLOY=...`). The steps are in testing.md, *M2 phone session*.

## Asking the owner

- Whenever you need the owner's input (a decision, an approval, a phone step), ask with the form tool (`AskUserQuestion` in
  Claude Code), never only as text in a reply: the owner doesn't notice those. This includes questions passed on from a subagent.
- One question per form, with the recommended option first. Put the context it needs in the form itself.

## Phone safety (hard rules)

- SheenOS goes only to `boot_b` and `system_b`, and from M3 its encrypted data to `userdata` (decision 44). Only
  `make setup-data` erases `userdata`, and only the owner runs it. Slot A holds stock Android that no longer boots: it is not a
  fallback. Recovery is fastboot, a RAM boot and reinstalling slot B (NFR-01).
- Never write the bootloader, `vbmeta_*`, `persist`, `modem_*` or EFS partitions, and never `fastboot oem lock`.
  Losing EFS or modem data can permanently break calls. `rmtfs` always runs with `-r`, and no image with a modem service goes on the
  phone before `make save-phone` has copied the EFS partitions (decision 41). Those copies identify the phone: never commit or share them.
- The partition table is off limits too, except the slot flags, which change in exactly two ways: the `boot-good` service
  marks `boot_b` (decision 30), and the bootloader's own `fastboot set_active b` in `make flash-b`, run by the owner.
  Never run `qbootctl` by hand, and never link more than `boot_a` and `boot_b` for it.
- Flashing is the owner's call: give the commands, don't run `fastboot flash` unprompted.
- Fastboot mode: unplug the cable (USB power turns the phone back on), hold **Power + Volume Down** until fastboot
  appears, then plug straight into the PC, not through a hub (the link drops).

## Layout

| Path | Contents |
|------|----------|
| `rust/` | Cargo workspace: `sheen-init` (PID 1), `sheen-supervisor`, `sheen-launcher` (starts apps), `sheen-compositor`, the libraries `sheen-service-spec` and `sheen-process`, `sheen-test-app` (dev images only) |
| `services/base/`, `services/dev/` | TOML service files for every image, and for dev images only. `make services-check` validates them |
| `apps/dev/` | TOML app files for the home screen, dev images only. `make apps-check` validates them |
| `meta-sheenos/` | Yocto layer: machine `sargo`, distro `sheenos`, kernel, boot image class, images |
| `kas/sargo.yml` | Upstream layers, pinned to commits |
| `ci/` | Podman CI image, built from the same devenv files |
| `scripts/` | Host-side glue scripts (`install-system-b.sh`, `save-phone.sh`, `vm-test.sh`), shellchecked by `make check` |
| `docs/specs/` | The specs above |
| `build/`, `layers/` | Yocto output and fetched layers (git-ignored) |

## Commands

All tools come from devenv. Never install them on the host; add them to `devenv.nix` instead.

```sh
devenv shell             # enter the toolchain (or prefix commands: devenv shell -- make check)
make check               # before every commit: fmt, clippy -D warnings, tests, service and app files,
                         # shellcheck, actionlint, source pins, cargo-deny, gitleaks
make ci                  # the same checks in the podman CI image, as GitHub Actions runs them
make parse               # quick bitbake parse in kas-container
SHEEN_DEV_AUTHORIZED_KEYS=~/.ssh/id_ed25519.pub make build   # phone image; takes an hour or more
make vm-test             # boot the built image in QEMU (about 90 s); run it before any phone session
make keep-images         # right after vm-test: copy the tested images out of build/, to install from (DEPLOY=...)
make save-phone          # RAM boot, only reads: copy slot B and the partition tables to the PC before an install
make set-clock           # set the phone's time over SSH; needed again after every install-b (decision 37)
```

The build log is in `build/build.log` when the build runs in the background. Images land in
`build/tmp/deploy/images/sargo/`.

## Things that will bite you

- **Two Rust versions.** devenv and CI use 1.100.1, but Yocto builds the image with **1.94.1**.
  `rust-version = "1.94"` makes clippy flag newer std APIs. Don't raise it unless Yocto's Rust moves.
- **Changing `rust/Cargo.lock` needs `make crates`.** bitbake fetches crates from
  `meta-sheenos/recipes-sheenos/sheen-core/sheen-core-crates.inc`, and the image build fails without it.
- **Yocto 6.0 "wrynose" has no `poky` branch.** It is bitbake 2.18 + openembedded-core, checked out
  side by side under `layers/`.
- **oe-core defaults** to systemd + usrmerge and about 20 features. `sheenos.conf` overrides that with
  `INIT_MANAGER = "sheen"` and `DISTRO_FEATURES_DEFAULTS = ""` (decision 21). Add features one at a time.
- **`kas-container build` needs `--repo-rw`.** externalsrc hashes the in-tree Rust source with `git write-tree`.
- **Downloads in the build container can be corrupted or slow.** A checksum mismatch means a bad
  download, not a wrong checksum: never "fix" a `SRC_URI` checksum. The Yocto source mirror is tried first.
- **The kernel command line is forced in `files/sheen.cfg`** (`CONFIG_CMDLINE_FORCE`), because the
  bootloader appends Android's `root=`. The root partition is set there, not in the machine config.
- **`make crates` also covers `sheen-compositor`.** Both recipes build from the one workspace and share the crate list;
  each builds only its own programs (`-p`), so a new program needs a recipe that names it.
- **Developer-only packages** are listed in `sheen-dev-only.bbclass`. Any image without `SHEEN_DEV_IMAGE = "1"` that
  contains one fails to build. Add new developer tools to that list.
- **`make ci` checks the live checkout.** Don't edit code while it runs.
- **The cargo class installs binaries to `/usr/bin`.** `sheen-core.bb` moves them to `/usr/sbin` and
  fails the build if `/sbin/init` would dangle. Check new binaries' paths in the image, not just the recipe.
- **Root's home is `/home/root`** (oe-core default), so the dev SSH key is at `/home/root/.ssh/authorized_keys`.
- **The dev rootfs is mounted read-write** (decision 22) until dm-verity arrives at M6.
- **Boot image:** header v0, DTB appended to `Image.gz` (values from pmaports deviceinfo), and an
  **empty ramdisk**: without one the bootloader silently boots the other slot. The `-ramboot.img`
  variant carries the whole rootfs as its ramdisk, for `fastboot boot` only. Never `fastboot boot` the plain
  `-boot.img`: it mounts `system_b`, so `boot-good` would vouch for a `boot_b` that never ran.
- **The bootloader can't flash `system_a`/`system_b`** (retrofit dynamic partitions). Write them raw with
  `make install-b` from a RAM-booted phone, never through fastbootd.
- **A driver built as a module isn't in the image by itself.** List it in `MACHINE_EXTRA_RDEPENDS` (`sargo.conf`);
  eudev then loads it when its hardware is found.
- **Kernel:** sdm670-mainline tag `sdm670-v7.3.7` plus the unmodified pmaports config for it (`files/defconfig`).
  Put every change in `files/sheen.cfg`, never in the defconfig. pmaports builds with clang, we build with GCC, so
  some options drop out: compare the resulting `.config` with the defconfig after a move.

## Code rules

- **Rust** for all own code. Shell only for small glue scripts, which must pass shellcheck.
- **Docs:** rustdoc `///` on every function and type, including private ones, with `# Arguments`,
  `# Returns`, `# Errors` (and `# Panics`) sections. Inline comments explain *why*, never *what*.
- **Layout:** rustfmt style (max width 120); one blank line before and after every `if`, `match`, loop
  and block. In C-family languages, if any appear, use Allman braces.
- **Design:** the simplest structure that works. Plain functions and data, no traits, layers or
  generics without a concrete second use. One rule lives in one place.
- **PID 1 stays tiny:** no parsing and no config files in `sheen-init`. Logic goes in the supervisor or a library.
- **Testing:** split logic from I/O and test it on the host first. Device-only code stays thin and is
  covered by the checklists in `testing.md`.
- **Security baseline:**
  - Validate external input where it enters, with explicit size limits.
  - Start processes with argv vectors, never with shell strings.
  - `unsafe` needs a `// SAFETY:` comment, and code between fork and exec must not allocate.
  - No `unwrap` on external input.
- **Dependencies:** a new production dependency needs a stated reason, and it must be maintained,
  pinned and pass `cargo deny`.
- **Secrets:** never commit keys. The dev SSH key comes from `SHEEN_DEV_AUTHORIZED_KEYS` at build time.
  Release images get no remote shell (FR-12).
- **Commits:** run `make check` first, keep one logical change per commit, and don't push unless asked.
