# SheenOS developer commands. Run `make help` for the list.

CARGO      := cargo --manifest-path rust/Cargo.toml
KAS_FILE   := kas/sargo.yml
DEPLOY     := build/tmp/deploy/images/sargo
BOOT_IMG   := $(DEPLOY)/sheenos-image-dev-sargo-boot.img
ROOTFS_IMG := $(DEPLOY)/sheenos-image-dev-sargo.rootfs.ext4

.PHONY: help test lint fmt check build boot-ram flash-b

help:
	@echo "test      run Rust unit tests"
	@echo "lint      clippy with warnings as errors"
	@echo "fmt       format Rust code"
	@echo "check     fmt check + lint + tests + validate service files"
	@echo "build     build the phone image with kas/Yocto"
	@echo "boot-ram  boot the built kernel once without flashing (rootfs must already be on system_b)"
	@echo "flash-b   flash boot_b + system_b and switch to slot B (slot A stays as fallback)"

test:
	$(CARGO) test --workspace

lint:
	$(CARGO) clippy --workspace --all-targets -- -D warnings

fmt:
	$(CARGO) fmt --all

check:
	$(CARGO) fmt --all -- --check
	$(MAKE) lint test
	$(CARGO) run --quiet -p sheen-supervisor -- --check services/dev

build:
	kas build $(KAS_FILE)

boot-ram:
	fastboot boot $(BOOT_IMG)

flash-b:
	fastboot flash system_b $(ROOTFS_IMG)
	fastboot flash boot_b $(BOOT_IMG)
	fastboot set_active b
	fastboot reboot
