# The animations in the browser: each animation's binary built for
# wasm32-unknown-unknown, where its `main` runs two-reel-web's player, made
# into a page with wasm-bindgen (`packages.<animation>-web`: index.html,
# player.js and player.css of `twoReel.web.page`, `twoReel.web.extraFiles`,
# and `animation.js` and `animation_bg.wasm`). Its `description` (passthru)
# is the one of crates/<animation>/Cargo.toml.
#
# The workspace's Cargo.nix is built a second time, for wasm: every crate
# is a derivation of its own, as in the native build. gpui, the harness and
# two-reel-web compile once; an animation compiles only itself and links.
# Rust has no dynamic linking for wasm, so each animation's .wasm holds its
# own copy of what it uses.
#
# nixpkgs' wasm platform (`wasm32-unknown-none`) is not a rustc target:
# the platform names rustc's `wasm32-unknown-unknown`. Its crates build
# with stdenvNoCC: rustc links wasm with its own rust-lld, and a stdenv with
# a C compiler for wasm would build one. Build scripts and proc macros
# build for the host, as in any cross build.
#
# The conventions' buildRustCrate before `defaultTargetCfgFromRustc` does
# not tell build scripts the target's atomics and features
# (`CARGO_CFG_TARGET_HAS_ATOMIC`, `CARGO_CFG_TARGET_FEATURE`, which cargo
# sets): wgpu-hal's would take wasm for a target without
# atomics, wasm-bindgen's would leave out the reference-types code that
# wasm-bindgen's command line needs. The wasm crates export them from
# rustc's cfg of the target (web-target-cfg.sh) in `preConfigure`: a crate
# override that sets its own `preConfigure` for a wasm crate must keep
# them. buildRustCrate also tells every build script that the target is
# `unix` (CARGO_CFG_TARGET_FAMILY, CARGO_CFG_UNIX), after `preConfigure`,
# so that cannot be corrected here; no build script in the workspace reads
# them for wasm.
#
# TODO: drop web-target-cfg.sh once standalone/nix/flake.lock pins
# conventions with `defaultTargetCfgFromRustc`: its values then replace
# the script's.
#
# The crates build with the workspace's release profile when the native
# build does (`conventions.rust.workspace.applyCargoProfiles`; null: when
# the root Cargo.toml has a `[profile.release]` table): Cargo.nix applies
# it, as the conventions' crate2nixWorkspace does, and the crates build
# with the overlay's buildRustCrateForProfiles. For wasm32 the standard
# profile (no LTO, `strip = "none"`, overflow checks) passes no `-C
# panic`: the target's default, abort, applies. The native build's check
# `cargo-profile` checks the profile and Cargo.nix.
#
# Uses the importing flake's inputs `nixpkgs` and `conventions`.
{ inputs, lib, ... }:
let
  target = "wasm32-unknown-unknown";
in
{
  imports = [ ./options.nix ];
  perSystem =
    {
      config,
      pkgs,
      system,
      ...
    }:
    let
      src = config.twoReel.workspaceRoot;
      # No pages where the evaluation sees only nix/ (`path:./nix`, as
      # direnv's): the workspace is not there.
      animations = lib.optionals (builtins.pathExists (src + "/Cargo.nix")) config.twoReel.animations;
      toolchain = config.conventions.rust.targetToolchain;
      wasmPkgs = import inputs.nixpkgs {
        localSystem = system;
        crossSystem = {
          config = "wasm32-unknown-none";
          rust.rustcTarget = target;
        };
        overlays = [
          inputs.conventions.overlays.rust
          (_: _: { rustToolchain = toolchain; })
        ];
      };
      targetCfg = builtins.replaceStrings [ "@target@" ] [ target ] (
        builtins.readFile ./web-target-cfg.sh
      );
      # buildRustCrate for wasm: stdenvNoCC, and the target's cfg for build
      # scripts. Cargo.nix calls `override`, so the wrapper keeps it.
      forWasm = buildRustCrate: {
        __functor =
          _: crate:
          buildRustCrate (
            crate
            // {
              preConfigure = (crate.preConfigure or "") + targetCfg;
            }
          );
        override = args: forWasm (buildRustCrate.override args);
      };
      # As crate2nixWorkspace's `applyCargoProfiles`.
      profilesSetting = config.conventions.rust.workspace.applyCargoProfiles or null;
      profilesOn =
        if profilesSetting != null then
          profilesSetting
        else
          (lib.importTOML (src + "/Cargo.toml")).profile or { } ? release;
      cargoNixFunction = import (src + "/Cargo.nix");
      cargoNixArgs = builtins.functionArgs cargoNixFunction;
      takesConfig = cargoNixArgs ? crate2nixConfig;
      # Arguments of Cargo.nix up to nix-community/crate2nix#631, options
      # of its `crate2nixConfig` after it.
      takesProfileArgs = cargoNixArgs ? applyCargoProfiles;
      profileSettings = lib.optionalAttrs profilesOn (
        assert lib.assertMsg (wasmPkgs ? buildRustCrateForProfiles)
          "web.nix: the conventions' overlays.rust has no buildRustCrateForProfiles, which building with the workspace's `[profile.release]` needs: update the `conventions` input";
        assert lib.assertMsg (takesProfileArgs || takesConfig)
          "web.nix: ${toString src}/Cargo.nix has neither `crate2nixConfig` nor an `applyCargoProfiles` argument: regenerate it with a crate2nix that supports Cargo profiles";
        {
          applyCargoProfiles = true;
          cargoProfileDefaults = true;
          cargoProfile = "release";
        }
      );
      cargoNix = cargoNixFunction (
        {
          pkgs = wasmPkgs;
          stdenv = wasmPkgs.stdenvNoCC;
          buildRustCrateForPkgs =
            p:
            let
              buildRustCrate = if profilesOn then p.buildRustCrateForProfiles else p.buildRustCrate;
            in
            if p.stdenv.hostPlatform.isWasm then
              forWasm (buildRustCrate.override { stdenv = p.stdenvNoCC; })
            else
              buildRustCrate;
        }
        // lib.optionalAttrs takesProfileArgs profileSettings
        # The wasm build keeps crate2nix 0.15's defaults: the base config's
        # settings (feature unification, profiles, cap-lints) of
        # crate2nix-config.nix are not chosen here. The profile's settings
        # as a module have a passed argument's priority (10), so that they
        # beat crate2nix-config.nix's as the arguments did.
        // lib.optionalAttrs takesConfig {
          crate2nixConfig = [
            { baseConfig = lib.mkOverride 999 null; }
          ]
          ++ lib.optional (!takesProfileArgs) (lib.mapAttrs (_: lib.mkOverride 10) profileSettings);
        }
        # A Cargo.nix generated without crate2nix's library
        # (crate2nix-generate.json) takes it.
        // lib.optionalAttrs (cargoNixArgs ? crate2nixLib) (
          assert lib.assertMsg (wasmPkgs ? crate2nixConfigLib)
            "web.nix: the conventions' overlays.rust has no crate2nixConfigLib, which ${toString src}/Cargo.nix needs: update the `conventions` input";
          {
            crate2nixLib = {
              inherit (wasmPkgs) crate2nixConfigLib;
            }
            // lib.optionalAttrs ((wasmPkgs.cargoNixLib or null) != null) { inherit (wasmPkgs) cargoNixLib; };
          }
        )
      );
      # wasm-bindgen's command line must be the version of the crate
      # (Cargo.lock, pinned with `=` in Cargo.toml).
      wasmBindgen = pkgs.wasm-bindgen-cli_0_2_130;
      lockedBindgen =
        (lib.findFirst (p: p.name == "wasm-bindgen") (throw "web.nix: no wasm-bindgen in Cargo.lock")
          (lib.importTOML (src + "/Cargo.lock")).package
        ).version;
      page = builtins.path {
        name = "two-reel-web-page";
        path = config.twoReel.web.page;
      };
      extraFiles = lib.mapAttrs (
        name: path:
        builtins.path {
          inherit name path;
        }
      ) config.twoReel.web.extraFiles;
      description =
        name:
        let
          value = (lib.importTOML (src + "/crates/${name}/Cargo.toml")).package.description or "";
        in
        assert lib.assertMsg (builtins.isString value)
          "web.nix: ${name}'s description must be in its own Cargo.toml (not `workspace = true`)";
        value;
      web =
        name:
        let
          wasm = cargoNix.workspaceMembers.${name}.build;
        in
        assert lib.assertMsg (lockedBindgen == wasmBindgen.version)
          "web.nix: Cargo.lock has wasm-bindgen ${lockedBindgen}, the command line is ${wasmBindgen.version}: take pkgs.wasm-bindgen-cli_<version>";
        pkgs.runCommand "${name}-web"
          {
            nativeBuildInputs = [
              wasmBindgen
              pkgs.binaryen
            ];
            passthru = {
              inherit wasm;
              description = description name;
            };
          }
          ''
            mkdir -p $out
            wasm-bindgen --target web --no-typescript --out-name animation \
              --out-dir $out ${wasm}/bin/${name}.wasm
            wasm-opt -O2 --enable-bulk-memory --enable-nontrapping-float-to-int \
              --enable-sign-ext --enable-mutable-globals --enable-reference-types \
              --enable-multivalue \
              $out/animation_bg.wasm -o $out/animation_bg.opt.wasm
            mv $out/animation_bg.opt.wasm $out/animation_bg.wasm
            cp ${page}/* $out/
            ${
              lib.concatStrings (
                lib.mapAttrsToList (name: path: "cp ${path} $out/${lib.escapeShellArg name}\n") extraFiles
              )
            }          '';
    in
    {
      conventions.rust.targets = [ target ];
      packages = lib.listToAttrs (map (name: lib.nameValuePair "${name}-web" (web name)) animations);
      # The pages in CI (`nix flake check` builds checks, not packages).
      checks = lib.listToAttrs (
        map (name: lib.nameValuePair "${name}-web" config.packages."${name}-web") animations
      );
    };
}
