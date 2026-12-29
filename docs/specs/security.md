# SheenOS security

Status: Approved 2026-12-07 (T15 to T20 and the M3 changes on 2026-12-29). Related: [architecture.md](architecture.md) · [requirements.md](requirements.md) · [roadmap.md](roadmap.md)

Codes used in the specs: *FR* and *NFR* are requirements ([requirements.md](requirements.md)), *decision N* is a row in [architecture.md](architecture.md#key-decisions), *T* is a threat ([security.md](security.md#threat-model)), *M* is a milestone ([roadmap.md](roadmap.md)).
A *developer image* has SSH over USB and test tools; a *release image* has neither.
The last column of the threat table names the milestone that brings the control. M1 and M2 are done; a control of a later milestone doesn't exist yet.

## Standards used

SheenOS is a personal device OS, not a product for sale, so no certification applies. The design is
*aligned with* the following. Editions were not checked against the publishers' sites,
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
| User data: messages, contacts, call history, Flatpak app data, saved Wi-Fi passwords (M3) | Private. Exposure harms the owner |
| Ability to call and send SMS | Abuse costs money and can impersonate the owner. Emergency calls should always work: FR-33 covers the lock screen, and M6 decides about the passphrase prompt |
| The modem's EFS data (identity, radio calibration) | If it is damaged, calls don't work any more, and it can't be made again |
| System integrity: rootfs, kernel, update chain | A compromised OS sees everything |
| Copies on the PC (`~/.local/share/sheenos/phone`): slot B, and from M3 the EFS partitions | They hold the phone's SSH host key, its IMEI and its calibration. The folder is private to the user; never share or commit anything in it |
| Dev SSH private key (on the PC) | Root on every dev image built with its public key |

## Trust boundaries

1. **Physical device.** The bootloader is unlocked, so anyone holding the phone can boot their own
   code. Encryption (LUKS2) is the only control that protects data at rest.
2. **USB.** Dev images expose a network and SSH on USB. Release images expose nothing (FR-12).
3. **Radio networks and their processors.** Everything from cellular and Wi-Fi is untrusted, and so are the modem and Wi-Fi processors that
   pass it on. ModemManager, NetworkManager, wpa_supplicant, chrony, the modem helpers and, from M5, the core apps parse it.
4. **Apps.** Flatpaks are untrusted and reach the system only through portals, D-Bus policy, the Wayland socket and the GPU (T11). The core apps are ours but run
   as the same user, so nothing trusts them more until M5 decides.
5. **Supply chain.** Upstream sources: Yocto layers, the kernel source, crates, firmware blobs.

## Threat model

| # | Threat | Boundary | Control | Milestone |
|---|--------|----------|---------|--------|
| T1 | Stolen phone: attacker reads user data | 1 | LUKS2 + argon2id data partition, passphrase typed after boot, with a minimum length and cost (FR-51, decision 44); lock-screen PIN with rate limit (FR-52). Residual: until M5, SMS are on the SIM and not encrypted. Until M6 an unlocked phone has no lock screen. Always: the key is in memory while the phone is on and unlocked | M3, M6 |
| T2 | The phone is taken for a while and gets a modified OS that captures the passphrase (evil maid) | 1 | An unlocked bootloader can't stop it, and its orange warning is no help, because it always shows. `make verify-phone` compares the partition tables, the active slot, `boot_a`, `boot_b` and every file of `system_b` with the kept images, from a RAM boot (FR-53; architecture.md *Networking, modem and data*); the owner runs it before typing the passphrase when the phone was out of their hands. Residual: changes to the bootloader, the hardware and all other partitions aren't seen | M3; accepted (see below) |
| T3 | Attacker on USB logs into a dev image | 2 | Key-only SSH (`dropbear -s -g`), no passwords, key never committed, dev image marked `/etc/sheen/dev-image`; release images have no SSH (FR-12). Residual: the installer, `make save-phone`, `make check-efs` and `make verify-phone` skip host-key checking because the RAM-boot host key changes every boot (decision 23). Nothing typed, such as the passphrase, may go over such a connection; the copies that `make save-phone` reads do, and rely on the direct cable; this assumes a direct USB cable to the phone | M1 / M9 |
| T4 | Malformed radio or network data exploits a parser | 3 | Own parsers are Rust with size limits. Every service has the floor of decision 46: no new privileges, only the listed capabilities, its own cgroup or no start, no modem socket unless listed, no disk. `sheen-telephony`, `tqftpserv` and `dbus` run as their own users without capabilities; chrony drops to its own user inside `network-time`; ModemManager, NetworkManager, wpa_supplicant and `rmtfs` are tried as their own users first. One that has to stay root has the reason in its service file (T9) and may write only to its listed folders. Known flaws above the limits, without an exception, fail the build (T7). Residual: a hijacked daemon that stays root can read root's files, the open `/data` included, and use the whole bus as root, SMS included; and the kernel itself parses Wi-Fi frames, QRTR and mobile data before any daemon does, so only updates help there (decision 45) | M3, M5 |
| T5 | Malicious Flatpak reads other apps' data or the system | 4 | bubblewrap sandbox, xdg-desktop-portal, D-Bus policy, data partition per-app dirs | M8 |
| T6 | Malicious update installed | 5 | Signed A/B bundles, signature checked before the slot is written (FR-72), rollback (FR-71) | M9 |
| T7 | Compromised or vulnerable dependency | 5 | Pinned sources (NFR-05), `cargo deny` advisories and licenses in CI for the platforms we build for (decision 34), Yocto `SRC_URI` checksums, firmware pinned by commit; known flaws in the C packages and the kernel above the limits of decision 45 fail the image build, and all pins are refreshed at each milestone start (M3) | M1 (ongoing) |
| T8 | Secret committed to the repo | 5 | `gitleaks` in CI; `.gitignore` excludes `*.key`, `*.pem`, `*.pub`; the dev key is copied into `build/` at build time | M1 |
| T9 | A buggy service takes down the system | — | PID 1 is tiny and restarts the supervisor; services are in cgroups (until M3 one still starts if its cgroup can't be made; decision 46 ends that), run as their configured user, with an empty environment (`PATH`, and the runtime directory for a service that shares one, whose path the service file can't choose, decision 32). Residual (owner, 2026-12-21): the three M1 dev services (usb-gadget, udhcpd, dropbear) run as root because they must (configfs writes; port 67 and a raw socket; switching to the logged-in user per SSH session), and they are dev-image only (FR-12). Every service from M2 on gets its own user unless its file states why it needs root; `clock` does, because only root may set the clock (decision 37) | M1 |
| T10 | Supervisor or init privilege mistakes | — | `setgroups(0)` before `setuid`, process group per service, no `unsafe` without a SAFETY comment, `panic = "abort"` in release | M1 |
| T11 | A malicious or broken Wayland client crashes the compositor, reads another client's content or grabs input | 4 | Client requests are untrusted input, validated by smithay and by our own handlers; no screen-capture, input-injection or other privileged protocol is offered; apps run as a separate user that can reach the Wayland socket and the GPU render node, but not the input or display nodes (decision 29). Only the app user gets to the socket: its directory shuts out other users, and the compositor checks the peer's credentials. Apps can't replace or delete the socket (decision 32); the compositor runs as its own non-root user (decision 27). Residual: the shell shares the process, so a crash also takes down open apps (decision 25). Anything that runs as the app user can connect, and the compositor can't always tell which app it is, so nothing may depend on that (decision 32) | M2 |
| T12 | A compromised device manager, or firmware of the GPU, the modem or the Wi-Fi processor | 3, 5 | eudev runs as root because it loads modules and sets device permissions; it comes from oe-core and gets its security updates when the layer pins are refreshed (decision 45). All firmware is pinned by commit and checksum (decisions 26 and 41). Whether the modem and Wi-Fi processors are kept out of main memory on sargo is checked in M3; what remains needs the owner's acceptance | M2, M3 |
| T13 | The app launcher, which runs as root, is tricked into running something else or as the wrong user | 4 | Its socket accepts only the compositor's user, checked by peer credentials; requests are size-limited app IDs looked up in a root-owned list, never commands; it drops to the app user, clears groups and environment and sets `no_new_privs` before exec, and starts nothing without a cgroup (decisions 29 and 36). App files are parsed strictly and can't name a user. Tried in the VM: other users and root are refused | M2 |
| T14 | A bug, or a power loss at the wrong moment, damages the partition table when the slot is marked good | — | `qbootctl` is pinned by commit and can only reach `boot_a` and `boot_b`; it writes at most once per boot, and only while the flag isn't set. On a copy of the phone's real table, only `boot_b`'s flag byte and the checksums changed, and after a power loss at any step one header still matched its entries (decision 30) | M1 |
| T15 | Someone on the same Wi-Fi or on the mobile network reaches a service on the phone | 3 | Fixed firewall rules drop everything incoming, on every interface but loopback and, in developer images, `usb0`, except replies, DHCP and ICMPv6 address setup. They load before Wi-Fi and mobile data start; without them these don't start (FR-36, decision 42) | M3 |
| T16 | A forged network time makes expired certificates look valid, or leaves a wrong time stored for every later boot | 3 | NTS from four servers of which three must agree. `network-time` is the only path for network time and accepts only a time between the image's build date and 20 years later (FR-37, decision 40). The owner's `make set-clock` and the stored time keep their own limit, not before 2026 (decision 37). Residual: while the clock is unset (never set, RTC without power, after an install), the dates of the servers' certificates aren't checked | M3 |
| T17 | A program on the phone sends SMS, starts data or reads messages, the phone's identity or Wi-Fi passwords without the owner | 4 | D-Bus policy, deny by default for calls, signals and eavesdropping. Allowed: root, everything; NetworkManager, ModemManager and wpa_supplicant, each other; `sheen-telephony`, on ModemManager only: read (`Get`, `GetAll`, `GetManagedObjects` and their signals), `Modem.Enable` and `Messaging.SetDefaultStorage`. The compositor, the app user and all others can neither call these services nor hear their signals (decisions 38 and 43). **Around the bus:** only the services ModemManager, `rmtfs` and `tqftpserv` can open a QRTR socket to the modem, whatever the user, and the kernel has no io_uring to get around that (decision 46; a test service in the VM is the one exception); wpa_supplicant has no control socket of its own; modem device nodes are root's. Residual: a hijacked `sheen-telephony` can read SMS, numbers and the IMEI, and turn the modem off, but not send; for a daemon that stays root see T4. Holds until M5 decides how the core apps get access (*Pending decisions*) | M3 |
| T18 | The modem or its file server `rmtfs` damages the EFS data, which would break calls for good | 3 | `efs-guard` sets the four partitions read-only in the kernel before a modem service starts, or none starts. `rmtfs` runs with `-r`: it answers the modem's writes from memory; `make services-check` fails if the flag is missing. They are copied to the PC, with checksums, before any M3 image runs, and compared after each session (FR-38, decision 41, NFR-01). Residual: a root process with `CAP_SYS_ADMIN` could undo the guard, and the guard doesn't cover writes through the node of the whole disk. No radio-facing service gets that capability or `dac_override`, and none but `rmtfs` can open a disk node (decision 46) | M3 |
| T19 | The passphrase leaks, or an app imitates the prompt | 4 | No app window is drawn above the prompt, and apps get no input while it is open. Only the compositor's user reaches the `data` service, checked by peer credentials. The passphrase is never logged, in a file or an argument, and is wiped after use; from the PC it goes only over a connection with a checked host key (decision 44). Residual: an app can draw a copy in its own full-screen window. The real prompt opens only at the start and from *Unlock* in the status bar, and a swipe up always leaves an app | M3 |
| T20 | A modified rootfs stays in place after an attack on a running service, or the storage goes bad unnoticed | — | Read-only rootfs with dm-verity (FR-50). M6 finds bad storage and changes to the rootfs alone; an attacker with root who also replaces the trusted value needs the signed value of M9, and the unlocked bootloader still doesn't check `boot_b`. It doesn't stop someone who holds the phone (T2) | M6, M9 |

## Secure-coding baseline

- **Rust:** `unsafe` only with a `// SAFETY:` comment stating the invariant. No `unwrap`/`expect` on
  external input. Every input has explicit limits (see the service file limits in architecture.md).
  Code between fork and exec does not allocate.
- **Input validation where data enters:** the time from the PC and the stored one (`clock.sh`: whole numbers with limits, or the clock stays as it is), network time (M3: the same, plus the limits of T16), the passphrase (M3: size limit), the signal (M3: a small typed message), service and app files (typed parse, unknown keys rejected), SMS (M5, our own code; in M3 only `mmcli` shows them), D-Bus messages (typed through zbus).
- **No command strings:** processes start through `exec` argument vectors, never through a shell with joined strings.
- **Secrets:** none in the repo, image or logs. The log also has no phone numbers, SMS texts, IMEI or network passwords (from M3). Build-time keys come from the environment
  (`SHEEN_DEV_AUTHORIZED_KEYS`). Update signing keys (M9) live outside the repo, read through one path.
- **Crypto:** only well-known libraries (for example cryptsetup, dropbear, and the TLS libraries that chrony and wpa_supplicant are built with). No home-made crypto.
- **Failure denies:** a service file that fails validation is skipped, never half-applied. If another service names it in `after`, the supervisor
  starts nothing at all, the screen and SSH included, so `make services-check` checks the whole set before every build. Unknown users fail the start.
- **Compiler hardening:** oe-core `security_flags.inc` for the C/C++ packages, with oe-core's own exceptions.
- **Dependencies:** each new production dependency needs a stated reason, and it must be maintained, pinned and pass `cargo deny`.

## Lifecycle

- **Updates:** A/B with fallback (M9). Until then, slot B is reinstalled from fastboot with a known-good image (NFR-01, decision 24).
- **Field debugging:** logs only (`/run/sheen/log`, pstore once the device tree has a `ramoops` node).
  Settings will export them (M9).
- **Developer mode:** `curl`, `mmcli`, `nmcli` and the `dbus` tools are on the developer-only list, too (M3). Dev access lives in one package, `sheen-dev-access`, installed only by `sheenos-image-dev`.
  The release image recipe must not depend on it, and its test checks that (FR-12).
- **Key rotation:** the dev key is replaced by rebuilding with a new `SHEEN_DEV_AUTHORIZED_KEYS`.

## Accepted risks

The owner accepted the kernel risk on 2026-12-21, the recovery, supervisor, partition table and `cgmath` risks on 2026-12-22, and the missing recovery files and the bootloader risk on 2026-12-29.

| Risk | Reason | Accepted by | Date | Revisit when |
|------|--------|-------------|------|--------------|
| Unlocked bootloader allows evil-maid attacks (T2) | Relocking the sargo bootloader with custom keys for a non-Android OS is not known to work. Decision 9 already assumes it stays unlocked. The passphrase arrives in M3; encryption still protects a phone that was off or not yet unlocked when it was taken, and `make verify-phone` finds a changed system within the limits of T2 | Owner | 2026-12-29 | A supported way to relock with custom keys appears |
| 6.11.3 kernel is past upstream support | It is the version whose config is known to boot sargo | Owner | 2026-12-21 | **Closed 2026-12-22:** kernel 7.3.7 (decision 28) passed M1 checks 1–16 on the phone |
| No second system boots by itself, so a broken slot B leaves the phone unusable until it is recovered with a PC and a cable (decision 24) | Slot A's Android doesn't boot, the owner doesn't need postmarketOS, and recovery from fastboot is proven | Owner | 2026-12-22 | M9 adds the automatic A/B fallback (FR-71), or the phone becomes the daily driver earlier |
| A second `sheen-supervisor` that root starts in the background can pass the start guard, kill the running services and compete with the real one, dropping SSH until a reboot | It takes root and a deliberate start by hand; normal boots, crashes and restarts are not affected. Reproduced in a container | Owner | 2026-12-22 | **Closed 2026-12-22:** the single-instance lock passed M1 check 16 on the phone |
| A small third-party C program (`qbootctl`) runs as root and writes `boot_b`'s flags in the partition table (T14, decision 30). It doesn't check the table's checksums before it writes, and it leaves the spare copy of the entries out of step (architecture.md *Open items*) | Without it the phone needs a PC after about three boots. Copies of the table were saved on 2026-12-29 | Owner | 2026-12-22 | M9 chooses the update tool, which may bring its own slot handling |
| The compositor depends on `cgmath`, an unmaintained maths crate (RUSTSEC-2026-0196, T7, decision 33). `cargo deny` ignores this one advisory; every other unmaintained crate still fails the check | smithay 0.7.1, the newest release, needs it. The advisory reports no vulnerability, and smithay's unreleased code no longer uses it | Owner | 2026-12-22 | The next smithay release: update, and remove the exception from `rust/deny.toml` |
| No known-good images and no copy of the partition tables exist until the M2 image has passed its checks. A damaged partition table can't be restored from a copy | The files from M1 are lost. Every image is tested in the VM and then in a RAM boot, which writes nothing, before it is installed. Before the first write, slot B is read to the PC and can be put back; that it holds a build that passed M1 is unconfirmed until then. The tables are saved for comparison only (testing.md, *M2 phone session*) | Owner | 2026-12-29 | **Closed 2026-12-29:** the M2 image passed its checks on slot B and is the known-good set. Slot B's earlier system and the tables were saved before the install |

## Pending decisions

- **How the core apps reach the modem and network services (before the first M5 app).** All apps run as one user (decision 29), and nothing may depend on
  which app is connected (T11), so allowing that user would give every app SMS, calls and Wi-Fi. Options: a second user for the core
  apps, set in the root-owned app list, or a narrow service in between. The first changes decisions 29, 32 and 36.
- **What a hijacked modem or Wi-Fi processor can reach (M3)** and **emergency calls at the passphrase prompt (M6):** architecture.md *Open items* and roadmap.md.
- **A recovery key and a copy of the LUKS header (before the first M5 app stores messages).** Today a forgotten passphrase or a damaged header loses `/data`.
- **Older signed updates (M9).** An old bundle with known holes still has a valid signature (T6). The choice of update tool has to cover this.
- **SSH in release images.** Decision 14 originally also proposed a settings switch that turns SSH on
  in release images. The baseline says production builds have no remote shell unless that risk is
  explicitly waived. Until the owner accepts that risk by name, release images ship with no SSH at all,
  and diagnosis uses exported logs (FR-12).
