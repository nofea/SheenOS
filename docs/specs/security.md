# SheenOS security

Status: Approved 2026-12-07. Related: [architecture.md](architecture.md) · [requirements.md](requirements.md)

## Standards used

SheenOS is a personal device OS, not a product for sale, so no certification applies. The design is
*aligned with* the following. Editions were not re-checked against the publishers' sites this session,
so treat them as unverified until someone checks them.

| Standard | Used for |
|----------|----------|
| NIST SP 800-218 (SSDF) | Development practices: pinned dependencies, CI checks, reviewed changes |
| NIST SP 800-193 (Platform Firmware Resiliency) | Protect / detect / recover model for boot and updates (A/B, signed images, rollback) |
| ETSI EN 303 645 | Consumer-device baseline: no default passwords, secure updates, minimal exposed services |
| OWASP MASVS | Core apps' handling of storage, network and IPC (M5+) |
| ANSSI Secure Rust guidelines, RustSec | Rust coding rules, advisory checks (`cargo deny`) |
| SEI CERT C (shell and C glue only) | Shell scripts in the image; any C reached through FFI |

## Assets

| Asset | Why it matters |
|-------|----------------|
| User data: messages, contacts, call history, Flatpak app data | Private. Exposure harms the owner |
| Ability to call and send SMS | Abuse costs money and can impersonate the owner. Emergency calls must always work |
| System integrity: rootfs, kernel, update chain | A compromised OS sees everything |
| Copies of slot B on the PC (`~/.local/share/sheenos/phone`) | They hold the phone's SSH host key; the folder is private to the user |
| Dev SSH private key (on the PC) | Root on every dev image built with its public key |

## Trust boundaries

1. **Physical device.** The bootloader is unlocked, so anyone holding the phone can boot their own
   code. Encryption (LUKS2) is the only control that protects data at rest.
2. **USB.** Dev images expose a network and SSH on USB. Release images expose nothing (FR-12).
3. **Radio networks.** Cellular (SMS, data) and Wi-Fi input is untrusted: ModemManager and the core apps parse it.
4. **Apps.** Flatpaks are untrusted and reach the system only through portals and D-Bus policy.
5. **Supply chain.** Upstream sources: Yocto layers, the kernel source, crates, firmware blobs.

## Threat model

| # | Threat | Boundary | Control | Status |
|---|--------|----------|---------|--------|
| T1 | Stolen phone: attacker reads user data | 1 | LUKS2 + argon2id data partition, passphrase at boot (FR-51); lock-screen PIN with rate limit (FR-52) | M6 |
| T2 | Stolen phone: attacker boots a modified OS to capture the passphrase (evil maid) | 1 | Residual risk: an unlocked bootloader can't stop it. Mitigated only by the owner noticing the bootloader's orange-state warning | Pending acceptance (see below) |
| T3 | Attacker on USB logs into a dev image | 2 | Key-only SSH (`dropbear -s -g`), no passwords, key never committed, dev image marked `/etc/sheen/dev-image`; release images have no SSH (FR-12). Residual: the installer skips host-key checking because the RAM-boot host key changes every boot (decision 23); this assumes a direct USB cable to the phone | M1 / M9 |
| T4 | Malformed SMS or network data exploits a parser | 3 | Own parsers are Rust with size limits; ModemManager runs as its own user, in its own cgroup, with sandboxing (Landlock, seccomp) | M3 |
| T5 | Malicious Flatpak reads other apps' data or the system | 4 | bubblewrap sandbox, xdg-desktop-portal, D-Bus policy, data partition per-app dirs | M8 |
| T6 | Malicious update installed | 5 | Signed A/B bundles, signature checked before the slot is written (FR-72), rollback (FR-71) | M9 |
| T7 | Compromised or vulnerable dependency | 5 | Pinned sources (NFR-05), `cargo deny` advisories and licenses in CI for the platforms we build for (decision 34), Yocto `SRC_URI` checksums, firmware pinned by commit | M1 (ongoing) |
| T8 | Secret committed to the repo | 5 | `gitleaks` in CI; `.gitignore` excludes `*.key`, `*.pem`, `*.pub`; the dev key is copied into `build/` at build time | M1 |
| T9 | A buggy service takes down the system | — | PID 1 is tiny and restarts the supervisor; services are in cgroups, run as their configured user, with an empty environment (`PATH`, and the runtime directory for a service that shares one, whose path the service file can't choose, decision 32). Residual (owner, 2026-12-21): the three M1 dev services (usb-gadget, udhcpd, dropbear) run as root because they must (configfs writes; port 67 and a raw socket; switching to the logged-in user per SSH session), and they are dev-image only (FR-12). Every service from M2 on gets its own user unless its file states why it needs root; `clock` does, because only root may set the clock (decision 37) | M1 |
| T10 | Supervisor or init privilege mistakes | — | `setgroups(0)` before `setuid`, process group per service, no `unsafe` without a SAFETY comment, `panic = "abort"` in release | M1 |
| T11 | A malicious or broken Wayland client crashes the compositor, reads another client's content or grabs input | 4 | Client requests are untrusted input, validated by smithay and by our own handlers; no screen-capture, input-injection or other privileged protocol is offered; apps run as a separate user that can reach the Wayland socket and the GPU render node, but not the input or display nodes (decision 29). Only the app user gets to the socket: its directory shuts out other users, and the compositor checks the peer's credentials. Apps can't replace or delete the socket (decision 32); the compositor runs as its own non-root user (decision 27). Residual: the shell shares the process, so a crash also takes down open apps (decision 25). Anything that runs as the app user can connect, and the compositor can't always tell which app it is, so nothing may depend on that (decision 32) | M2 |
| T12 | A compromised device manager or GPU blob | 5 | eudev runs as root because it loads modules and sets device permissions; it comes from oe-core and gets its security updates there. The GPU firmware is pinned by commit and checksum (decision 26) | M2 |
| T13 | The app launcher, which runs as root, is tricked into running something else or as the wrong user | 4 | Its socket accepts only the compositor's user, checked by peer credentials; requests are size-limited app IDs looked up in a root-owned list, never commands; it drops to the app user, clears groups and environment and sets `no_new_privs` before exec, and starts nothing without a cgroup (decisions 29 and 36). App files are parsed strictly and can't name a user. Tried in the VM: other users and root are refused | M2 |
| T14 | A bug, or a power loss at the wrong moment, damages the partition table when the slot is marked good | — | `qbootctl` is pinned by commit and can only reach `boot_a` and `boot_b`; it writes at most once per installed build, and a failed write isn't retried until the next boot. On a copy of the phone's real table, only `boot_b`'s flag byte and the checksums changed, and after a power loss at any step one header still matched its entries (decision 30) | M1 |

## Secure-coding baseline

- **Rust:** `unsafe` only with a `// SAFETY:` comment stating the invariant. No `unwrap`/`expect` on
  external input. Every input has explicit limits (see the service file limits in architecture.md).
  Code between fork and exec does not allocate.
- **Input validation where data enters:** the time from the PC and the stored one (`clock.sh`: whole numbers with limits, or the clock stays as it is), service and app files (typed parse, unknown keys rejected), SMS and
  network data (M3), D-Bus messages (typed through zbus).
- **No command strings:** processes start through `exec` argument vectors, never through a shell with joined strings.
- **Secrets:** none in the repo, image or logs. Build-time keys come from the environment
  (`SHEEN_DEV_AUTHORIZED_KEYS`). Update signing keys (M9) live outside the repo, read through one path.
- **Crypto:** only well-known libraries (LUKS2/cryptsetup, the update tool's signature scheme, OpenSSH/dropbear). No home-made crypto.
- **Failure denies:** a service file that fails validation is skipped, never half-applied. Unknown users fail the start.
- **Compiler hardening:** oe-core `security_flags.inc` for every C/C++ package.
- **Dependencies:** each new production dependency needs a stated reason, and it must be maintained, pinned and pass `cargo deny`.

## Lifecycle

- **Updates:** A/B with fallback (M9). Until then, slot B is reinstalled from fastboot with a known-good image (NFR-01, decision 24).
- **Field debugging:** logs only (`/run/sheen/log`, pstore once the device tree has a `ramoops` node).
  Settings will export them (M9).
- **Developer mode:** dev access lives in one package, `sheen-dev-access`, installed only by `sheenos-image-dev`.
  The release image recipe must not depend on it, and its test checks that (FR-12).
- **Key rotation:** the dev key is replaced by rebuilding with a new `SHEEN_DEV_AUTHORIZED_KEYS`.

## Accepted risks

The owner accepted the kernel risk on 2026-12-21, the recovery, supervisor, partition table and `cgmath` risks on 2026-12-22, and the missing recovery files on 2026-12-29. The bootloader risk is still proposed and waits for the owner's explicit acceptance.

| Risk | Reason | Accepted by | Date | Revisit when |
|------|--------|-------------|------|--------------|
| Unlocked bootloader allows evil-maid attacks (T2) | Relocking the sargo bootloader with custom keys for a non-Android OS is not known to work. Decision 9 already assumes it stays unlocked | *pending* | — | A supported way to relock with custom keys appears |
| 6.11.3 kernel is past upstream support | It is the version whose config is known to boot sargo | Owner | 2026-12-21 | **Closed 2026-12-22:** kernel 7.3.7 (decision 28) passed M1 checks 1–16 on the phone |
| No second system boots by itself, so a broken slot B leaves the phone unusable until it is recovered with a PC and a cable (decision 24) | Slot A's Android doesn't boot, the owner doesn't need postmarketOS, and recovery from fastboot is proven | Owner | 2026-12-22 | M9 adds the automatic A/B fallback (FR-71), or the phone becomes the daily driver earlier |
| A second `sheen-supervisor` that root starts in the background can pass the start guard, kill the running services and compete with the real one, dropping SSH until a reboot | It takes root and a deliberate start by hand; normal boots, crashes and restarts are not affected. Reproduced in a container | Owner | 2026-12-22 | **Closed 2026-12-22:** the single-instance lock passed M1 check 16 on the phone |
| A small third-party C program (`qbootctl`) runs as root and writes `boot_b`'s flags in the partition table (T14, decision 30). It doesn't check the table's checksums before it writes, and it leaves the spare copy of the entries out of step (architecture.md *Open items*) | Without it the phone needs a PC after about three boots. The copy of the table that was on the PC is lost; a new one is saved before the next install | Owner | 2026-12-22 | M9 chooses the update tool, which may bring its own slot handling |
| The compositor depends on `cgmath`, an unmaintained maths crate (RUSTSEC-2026-0196, T7, decision 33). `cargo deny` ignores this one advisory; every other unmaintained crate still fails the check | smithay 0.7.1, the newest release, needs it. The advisory reports no vulnerability, and smithay's unreleased code no longer uses it | Owner | 2026-12-22 | The next smithay release: update, and remove the exception from `rust/deny.toml` |
| No known-good images and no copy of the partition tables exist until the M2 image has passed its checks. A damaged partition table can't be restored from a copy | The files from M1 are lost. Every image is tested in the VM and then in a RAM boot, which writes nothing, before it is installed. Before the first write, slot B is read to the PC and can be put back; that it holds a build that passed M1 is unconfirmed until then. The tables are saved for comparison only (testing.md, *M2 phone session*) | Owner | 2026-12-29 | **Closed 2026-12-29:** the M2 image passed its checks on slot B and is the known-good set. Slot B's earlier system and the tables were saved before the install |

## Pending decisions

- **SSH in release images.** Decision 14 originally also proposed a settings switch that turns SSH on
  in release images. The baseline says production builds have no remote shell unless that risk is
  explicitly waived. Until the owner accepts that risk by name, release images ship with no SSH at all,
  and diagnosis uses exported logs (FR-12).
