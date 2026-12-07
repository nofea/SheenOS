# SheenOS: guide for coding agents

SheenOS is a Rust + Yocto daily-driver OS for the Google Pixel 3a (`sargo`).

## Read first

- `specs/requirements.md`: what the OS must do (FR/NFR IDs)
- `specs/architecture.md`: binding decisions, components, boot chain, open items
- `specs/security.md`: threat model and secure-coding baseline
- `specs/roadmap.md`: milestones and what's in progress
- `specs/testing.md`: test layers and on-device checklists

Specs cover the whole project. Update the existing file; don't add one per milestone.
Never delete a decision row. Mark it superseded instead.

## Layout

| Path | Contents |
|------|----------|
| `rust/` | Cargo workspace: `sheen-init` (PID 1), `sheen-service-spec` (lib), `sheen-supervisor` |
| `services/` | TOML service files shipped in images |
| `meta-sheenos/` | Yocto layer: machine `sargo`, distro `sheenos`, kernel, images |
| `kas/sargo.yml` | Pinned upstream layers |
| `ci/` | Podman CI image, built from `devenv.nix` |

## Commands

Enter the toolchain with `devenv shell`, then run `make help`. Before every commit:

```sh
make check   # fmt, clippy -D warnings, tests, service files, shellcheck, actionlint, cargo-deny, gitleaks
```

`make ci` runs the same checks in the podman CI image. `make build` builds the phone image (hours).

## Code rules

- Rust only for own code. rustdoc `///` on every function and type, with `# Arguments`, `# Returns` and
  `# Errors` sections. Blank line before and after every `if`/`match`/loop block.
- `unsafe` needs a `// SAFETY:` comment. Code between fork and exec must not allocate.
- Validate external input where it enters, with explicit size limits.
- Keep `sheen-init` tiny: no parsing and no config files.
- New logic gets host unit tests first. Device-only code stays thin.
- No new production dependency without a stated need. Pin it, and run `cargo deny`.
- Never commit keys. The dev SSH key comes from `SHEEN_DEV_AUTHORIZED_KEYS` at build time.
- Never write the bootloader, `persist`, `modem` or EFS partitions. Flash only slot B while slot A is the fallback.
