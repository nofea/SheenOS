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
  ];

  # kas-container picks docker by default; this host and CI use podman.
  env.KAS_CONTAINER_ENGINE = "podman";

  enterShell = ''
    echo "SheenOS dev shell: run 'make help' for the build verbs."
  '';
}
