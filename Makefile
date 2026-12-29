# SheenOS developer commands. Run `make help` for the list.
# Host tools come from `devenv shell`; `make ci` runs the checks in the podman CI image.

RUST_DIR    := rust
KAS_FILE    := kas/sargo.yml
DEPLOY      := build/tmp/deploy/images/sargo
BOOT_IMG    := $(DEPLOY)/sheenos-image-dev-sargo-boot.img
RAMBOOT_IMG := $(DEPLOY)/sheenos-image-dev-sargo-ramboot.img
ROOTFS_IMG  := $(DEPLOY)/sheenos-image-dev-sargo.rootfs.ext4
FLAWS       := $(DEPLOY)/sheenos-image-dev-sargo.flaws
CI_IMAGE    := localhost/sheenos-ci:latest
KAS_RUN     := KAS_CONTAINER_ENGINE=podman kas-container

.PHONY: help test lint fmt fmt-check services-check apps-check script-check pins-check security check ci dev-key parse crates build check-flaws vm-test boot-ram install-b flash-b set-clock keep-images save-phone save-tables check-efs setup-data verify-phone

help:
	@echo "test            run Rust unit tests and the boot script tests"
	@echo "lint            clippy with warnings as errors"
	@echo "fmt             format Rust and TOML files"
	@echo "fmt-check       fail if anything is not formatted"
	@echo "services-check  validate the service files shipped in images"
	@echo "apps-check      validate the app files shipped in images"
	@echo "script-check    lint shell scripts and the CI workflow"
	@echo "pins-check      fail if an upstream source is not pinned to a commit"
	@echo "security        dependency advisories, licenses and secret scan"
	@echo "check           everything above; what CI runs"
	@echo "ci              run 'make check' inside the podman CI image"
	@echo "parse           parse all Yocto recipes in kas-container (fast)"
	@echo "crates          regenerate the Rust crate list for the sheen-core recipe"
	@echo "build           build the phone image in kas-container (long)"
	@echo "check-flaws     check the built image for known flaws with the newest databases; part of build"
	@echo "vm-test         boot the built image in QEMU and run the checks that need no phone"
	@echo "keep-images     copy the built images to a folder of their own, right after vm-test"
	@echo "save-phone      copy slot B, boot_a, the EFS data and the partition tables to this PC; only reads (phone running boot-ram)"
	@echo "save-tables     copy only the partition tables; only reads (phone running the installed system)"
	@echo "check-efs       compare the modem's EFS data with the first copy; only reads"
	@echo "setup-data      erase and encrypt the phone's data partition; asks first (phone running the installed system)"
	@echo "verify-phone    find out whether the installed system was changed; only reads (phone running boot-ram)"
	@echo "boot-ram        boot the whole OS once from RAM; writes nothing (phone in fastboot)"
	@echo "install-b       write the rootfs to system_b over SSH (phone running boot-ram)"
	@echo "flash-b         flash boot_b, switch to slot B and reboot (phone in fastboot, after install-b)"
	@echo "set-clock       set the phone's time from this PC over SSH; needed again after install-b"

test:
	cd $(RUST_DIR) && cargo test --workspace --locked
	scripts/mark-boot-good-test.sh
	scripts/settle-devices-test.sh
	scripts/clock-test.sh
	scripts/phone-copies-test.sh
	scripts/check-flaws-test.sh
	scripts/update-flaw-data-test.sh
	scripts/bus-ready-test.sh
	scripts/modem-scripts-test.sh

lint:
	cd $(RUST_DIR) && cargo clippy --workspace --all-targets --locked -- -D warnings

fmt:
	cd $(RUST_DIR) && cargo fmt --all
	taplo fmt

fmt-check:
	cd $(RUST_DIR) && cargo fmt --all -- --check
	taplo fmt --check

# The services that every image ships must also work without the dev-only ones.
services-check:
	cd $(RUST_DIR) && cargo run --quiet --locked -p sheen-supervisor -- --check ../services/base
	cd $(RUST_DIR) && cargo run --quiet --locked -p sheen-supervisor -- --check ../services/base --dev ../services/dev

apps-check:
	cd $(RUST_DIR) && cargo run --quiet --locked -p sheen-launcher -- --check ../apps/dev

script-check:
	shellcheck meta-sheenos/recipes-sheenos/*/files/*.sh ci/*.sh scripts/*.sh scripts/vm/*.sh
	actionlint

pins-check:
	scripts/check-pins-test.sh
	scripts/check-pins.sh

security:
	cd $(RUST_DIR) && cargo deny --locked check
	gitleaks git --no-banner --redact .

check: fmt-check lint test services-check apps-check script-check pins-check security

ci:
	podman build --tag $(CI_IMAGE) --file ci/Containerfile .
	podman run --rm --volume "$(CURDIR)":/src:Z --workdir /src $(CI_IMAGE)

# The dev image needs your SSH public key; it is copied into the build dir,
# which kas-container mounts, and never committed.
dev-key:
	@test -n "$(SHEEN_DEV_AUTHORIZED_KEYS)" || { echo "export SHEEN_DEV_AUTHORIZED_KEYS=~/.ssh/id_ed25519.pub"; exit 1; }
	@! grep -q "PRIVATE KEY" "$(SHEEN_DEV_AUTHORIZED_KEYS)" || { echo "$(SHEEN_DEV_AUTHORIZED_KEYS) is a private key; use the .pub file"; exit 1; }
	install -D -m 0644 "$(SHEEN_DEV_AUTHORIZED_KEYS)" build/dev-authorized_keys

parse:
	$(KAS_RUN) shell $(KAS_FILE) -c "bitbake -p"

crates:
	$(KAS_RUN) shell $(KAS_FILE) -c "bitbake -c update_crates sheen-core"

build: dev-key
	$(KAS_RUN) --repo-rw build $(KAS_FILE)
	$(MAKE) check-flaws

# keep-images refuses an image whose name isn't in the "-passed" file (decision 45).
check-flaws:
	echo unchecked > $(FLAWS)-passed
	scripts/update-flaw-data.sh build/flaw-data
	$(KAS_RUN) shell $(KAS_FILE) -c /repo/scripts/scan-flaws.sh
	scripts/check-flaws.sh $(FLAWS).json meta-sheenos/conf/known-flaws.toml build/flaw-data/cvelist
	basename "$$(readlink $(ROOTFS_IMG))" > $(FLAWS)-passed

# QEMU comes from its own devenv profile, which CI doesn't build (decision 31).
vm-test:
	devenv --profile vm shell -- scripts/vm-test.sh $(DEPLOY)

# An install uses the images that were tested, and what it replaces is saved first
# (testing.md, "M2 phone session").
keep-images:
	scripts/keep-images.sh $(DEPLOY)

save-phone:
	scripts/save-phone.sh system

save-tables:
	scripts/save-phone.sh tables

check-efs:
	scripts/check-efs.sh

setup-data:
	scripts/setup-data.sh

# DEPLOY is the folder of the kept images that are installed.
verify-phone:
	scripts/verify-phone.sh $(DEPLOY)

# The bootloader refuses to flash system_b (a retrofit dynamic partition), so
# the rootfs is installed from a RAM-booted system instead (decision 23).
boot-ram:
	fastboot boot $(RAMBOOT_IMG)

install-b:
	scripts/install-system-b.sh $(ROOTFS_IMG)

flash-b:
	fastboot flash boot_b $(BOOT_IMG)
	fastboot set_active b
	fastboot getvar slot-successful:b
	fastboot reboot

# The phone keeps the time across reboots, but not across a new rootfs (decision 37).
set-clock:
	ssh root@172.16.42.1 "sh /usr/libexec/sheen/clock.sh set $$(date +%s)"
