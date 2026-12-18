# The crate2nixConfig settings that a Cargo workspace with gpui needs (a
# module for crate2nix's `crate2nixConfig`; flake-modules/gpui.nix uses it,
# and other workspaces can import it by path). On Linux gpui links
# fontconfig and freetype (font-kit), xkbcommon and xcb: the -sys crates
# find them with pkg-config, and the members that link them (`linking`:
# those with binaries or tests that draw) get them too. On macOS every crate
# compiles and links against the SDK that Zed builds gpui with
# (apple-sdk_26, as nixpkgs' zed-editor; nixpkgs' default is older).
#
# - `lock`: the workspace's Cargo.lock, for gpui-kit-assets' version.
# - `linking`: the members that link gpui's libraries on Linux.
# - `seed`: const-random's seed, e.g. the workspace's name.
#
# Its lists (buildInputs, nativeBuildInputs) add to those of nixpkgs' crate
# overrides (pkgs.defaultCrateOverrides) rather than being replaced by them.
{
  lock,
  linking ? [ ],
  seed,
}:
{ pkgs, lib, ... }:
let
  inherit (pkgs.stdenv.hostPlatform) isLinux isDarwin;
  locked = (lib.importTOML lock).package;
  lockedNames = map (p: p.name) locked;
  # The crates of this list that are in the lock: crate2nixConfig refuses
  # settings for crates that Cargo.nix does not have.
  inLock = builtins.filter (name: builtins.elem name lockedNames);
  linkLibs = lib.optionals isLinux [
    pkgs.fontconfig
    pkgs.freetype
    pkgs.libxkbcommon
    pkgs.libxcb
    pkgs.libx11
    pkgs.wayland
  ];
  native = {
    nativeBuildInputs = [ pkgs.pkg-config ];
    buildInputs = linkLibs;
  };
  # The source of gpui-kit-assets, the version of the lock.
  gpuiKitAssets =
    let
      asset = lib.findFirst (p: p.name == "gpui-kit-assets") null locked;
      crate = pkgs.fetchurl {
        name = "gpui-kit-assets-${asset.version}.tar.gz";
        url = "https://static.crates.io/crates/gpui-kit-assets/${asset.version}/download";
        sha256 = asset.checksum;
      };
    in
    assert lib.assertMsg (asset != null) "gpui-kit-assets is not in Cargo.lock";
    pkgs.runCommand "gpui-kit-assets-${asset.version}-source" { } ''
      mkdir $out
      tar xzf ${crate} -C $out --strip-components=1
    '';
in
{
  # Every crate: the SDK, and pkg-config for build scripts that look for
  # libraries.
  allCrates = lib.mkIf isDarwin {
    nativeBuildInputs = [ pkgs.pkg-config ];
    buildInputs = [ pkgs.apple-sdk_26 ];
  };
  crates = lib.mkMerge [
    (lib.optionalAttrs isLinux (
      lib.genAttrs (
        inLock [
          "yeslogic-fontconfig-sys"
          "freetype-sys"
          "xkbcommon"
        ]
        ++ linking
      ) (_: native)
    ))
    # const-random (through ahash's `compile-time-rng`) bakes a seed drawn
    # at each build into the crates that use it, so every build of ahash,
    # and of all that depends on it, had other bytes: a cache then mixes an
    # ahash with crates built against another and rustc finds no matching
    # crate (E0463). A fixed seed, read when the macro crate compiles
    # (`option_env!`), makes them reproducible.
    (lib.genAttrs (inLock [ "const-random-macro" ]) (_: {
      env.CONST_RANDOM_SEED = seed;
    }))
    # gpui-component's build script reads the icon directory that
    # gpui-kit-assets publishes through Cargo's `links` metadata, as
    # DEP_GPUI_KIT_DEFAULT_ICONS_ICONS_DIR. buildRustCrate names such
    # variables after the crate (DEP_GPUI_KIT_ASSETS_*), not after `links`,
    # and the path would be in that crate's build directory, gone by then.
    # The unpacked source instead.
    (lib.genAttrs (inLock [ "gpui-component" ]) (_: {
      env.DEP_GPUI_KIT_DEFAULT_ICONS_ICONS_DIR = "${gpuiKitAssets}/assets/icons";
    }))
  ];
}
