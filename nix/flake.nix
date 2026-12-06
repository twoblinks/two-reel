# two-reel's dev shell, the demo animation as a package and page, and flake
# modules for other workspaces that use the harness (`flakeModules.gpui`,
# `flakeModules.web`). The conventions flake gives the dev shell's features
# and the pins of nixpkgs.
{
  description = "two-reel: dev shell, the demo animation, flake modules for gpui animations";

  inputs = {
    conventions.url = "git+https://github.com/twoblinks/conventions?dir=nix&shallow=1";
    # The revisions the conventions flake locks, so that all repositories
    # build from the same nixpkgs. Update with `nix flake update conventions`.
    nixpkgs.follows = "conventions/nixpkgs";
    flake-parts.follows = "conventions/flake-parts";
  };

  outputs =
    inputs@{ flake-parts, conventions, ... }:
    flake-parts.lib.mkFlake { inherit inputs; } {
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      # Every *.nix in modules/, including gitignored *-local.nix overrides,
      # and the flake modules below.
      imports = conventions.lib.importModules ./modules { } ++ [
        ./flake-modules/gpui.nix
        ./flake-modules/web.nix
      ];
      # gpui's libraries and the animations' packages; the animations'
      # pages for the browser. Both read the options of options.nix
      # (`twoReel`), and web.nix the importing flake's inputs `nixpkgs` and
      # `conventions`.
      flake.flakeModules = {
        gpui = ./flake-modules/gpui.nix;
        web = ./flake-modules/web.nix;
      };
    };
}
