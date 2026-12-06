# A dev container with this repository as its workspace
# (`.devcontainer/devcontainer.json`, `devc` in the dev shell; the
# conventions' docs/devcontainer.md): Nix, direnv, jj and the coding
# agents, with the dev shell's Rust toolchain already in the image; direnv
# loads the dev shell in it. After changing the options: `devc init`.
# Turn it off locally in devcontainer-local.nix:
#   { perSystem.conventions.devcontainer.enable = false; }
{ inputs, ... }:
{
  imports = [ inputs.conventions.flakeModules.devcontainer ];
  perSystem =
    { config, pkgs, ... }:
    {
      conventions.devcontainer = {
        name = "two-reel";
        storePaths = [
          config.conventions.rust.toolchain
          pkgs.cargo-deny
          pkgs.stdenv.cc
        ];
        vscodeExtensions = [ "rust-lang.rust-analyzer" ];
      };
    };
}
