# SheenOS host toolchain. Enter with `devenv shell`; every `make` verb runs inside it.
# The Rust version comes from rust-toolchain.toml, shared with the CI container.
{ pkgs, ... }:

{
  languages.rust = {
    enable = true;
    toolchainFile = ./rust-toolchain.toml;
  };

  packages = [
    pkgs.android-tools # fastboot and adb, to boot and flash the phone
    pkgs.kas # pins Yocto layers; `kas-container` runs bitbake inside podman
    pkgs.cargo-deny
    pkgs.gitleaks
    pkgs.shellcheck
    pkgs.taplo
    pkgs.actionlint
    pkgs.yq-go # reads the kas files in scripts/check-pins.sh
    pkgs.gnumake
    pkgs.git
    # Libraries that sheen-compositor and sheen-test-app link against, for their checks on the PC.
    pkgs.pkg-config
    pkgs.libgbm
    pkgs.libinput
    pkgs.libxkbcommon
    pkgs.udev
    pkgs.wayland
  ];

  # `make vm-test` only (decision 31). A profile, because QEMU is large and the CI
  # image is built from this file too.
  profiles.vm.module = {
    packages = [
      pkgs.qemu # runs the phone's ARM64 image
      pkgs.e2fsprogs # debugfs swaps a file in a copy of the rootfs
      pkgs.util-linux # sfdisk partitions the virtual disk, setpriv ties QEMU to the script
      pkgs.cpio # adds that same file to the ramdisk
    ];
  };

  # kas-container picks docker by default; this host and CI use podman.
  env.KAS_CONTAINER_ENGINE = "podman";

  # The font that the image ships, for the compositor's tests.
  env.SHEEN_TEST_FONT = "${pkgs.liberation_ttf}/share/fonts/truetype/LiberationSans-Regular.ttf";

  enterShell = ''
    echo "SheenOS dev shell: run 'make help' for the build verbs."
  '';
}
