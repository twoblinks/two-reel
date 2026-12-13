# gpui's native libraries, for cargo in the dev shell and for the
# workspace's crate2nix packages (the conventions' rust feature), and the
# animations as packages: each binary with ffmpeg on its PATH and, on
# Linux, the libraries gpui opens at run time. Options under `twoReel`
# (options.nix): the animations, other programs, the crates that link
# gpui's libraries.
#
# On Linux, gpui links fontconfig and freetype (font-kit), xkbcommon and
# xcb, and opens Wayland, X11 and the Vulkan loader when it starts. On
# macOS it needs only Apple's frameworks: the SDK that Zed builds gpui with
# (apple-sdk_26, as nixpkgs' zed-editor; nixpkgs' default is older) for every
# crate, and gpui_platform's `runtime_shaders` (the harness's Cargo.toml),
# which compiles the Metal shaders at run time, since Nix has no Metal
# compiler. As the gpui programs of nixpkgs (zed-editor, openlogi) are built.
{ lib, ... }:
{
  imports = [ ./options.nix ];
  perSystem =
    { config, pkgs, ... }:
    let
      inherit (config.twoReel) animations programs;
      inherit (pkgs.stdenv.hostPlatform) isLinux isDarwin;
      appleSdk = pkgs.apple-sdk_26;
      # Every crate of the lock, for the SDK on macOS.
      lockedCrates =
        let
          inherit (config.conventions) src;
        in
        lib.optionals (src != null) (
          lib.unique (map (p: p.name) (lib.importTOML "${src}/Cargo.lock").package)
        );
      linkLibs = lib.optionals isLinux [
        pkgs.fontconfig
        pkgs.freetype
        pkgs.libxkbcommon
        pkgs.libxcb
        pkgs.libx11
        pkgs.wayland
      ];
      # Opened with dlopen: on LD_LIBRARY_PATH.
      runtimeLibs = lib.optionals isLinux (
        linkLibs
        ++ [
          pkgs.vulkan-loader
          pkgs.libglvnd
        ]
      );
      ffmpeg = pkgs.ffmpeg-headless;
      hostCfg = builtins.replaceStrings [ "@target@" ] [ pkgs.stdenv.hostPlatform.rust.rustcTarget ] (
        builtins.readFile ./web-target-cfg.sh
      );
      # The source of gpui-kit-assets, the version of the lock.
      gpuiKitAssets =
        let
          inherit (config.conventions) src;
          locked = lib.findFirst (p: p.name == "gpui-kit-assets") null (
            lib.optionals (src != null) (lib.importTOML "${src}/Cargo.lock").package
          );
          crate = pkgs.fetchurl {
            name = "gpui-kit-assets-${locked.version}.tar.gz";
            url = "https://static.crates.io/crates/gpui-kit-assets/${locked.version}/download";
            sha256 = locked.checksum;
          };
        in
        assert lib.assertMsg (locked != null) "gpui-kit-assets is not in Cargo.lock";
        pkgs.runCommand "gpui-kit-assets-${locked.version}-source" { } ''
          mkdir $out
          tar xzf ${crate} -C $out --strip-components=1
        '';
      # On top of nixpkgs' own override of the crate, if it has one:
      # crateOverrides replace those by name.
      native =
        name: attrs:
        let
          default = (pkgs.defaultCrateOverrides.${name} or (_: { })) attrs;
          merged = attrs // default;
        in
        default
        // {
          nativeBuildInputs = (merged.nativeBuildInputs or [ ]) ++ [ pkgs.pkg-config ];
          buildInputs = (merged.buildInputs or [ ]) ++ linkLibs ++ lib.optional isDarwin appleSdk;
        };
      # The program `name` of the member `crate`.
      wrap =
        crate: name:
        pkgs.runCommand name
          {
            nativeBuildInputs = [ pkgs.makeWrapper ];
            meta.mainProgram = name;
          }
          ''
            makeWrapper ${config.checks."crate-${crate}"}/bin/${name} "$out/bin/${name}" \
              --prefix PATH : ${lib.makeBinPath [ ffmpeg ]} ${lib.optionalString isLinux "--prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs}"}
          '';
    in
    {
      devshell.packages = [
        pkgs.pkg-config
        ffmpeg
      ]
      ++ linkLibs
      ++ lib.optional isDarwin appleSdk;
      devshell.env = lib.optionalAttrs isLinux {
        LD_LIBRARY_PATH = lib.makeLibraryPath runtimeLibs;
        PKG_CONFIG_PATH = lib.makeSearchPathOutput "dev" "lib/pkgconfig" linkLibs;
      };
      # cargo in the shell compiles and links against the same SDK. Its setup
      # hook keeps the newest SDK it sees; the exports say so explicitly.
      devshell.shellHook = lib.optionalString isDarwin ''
        export SDKROOT=${appleSdk.sdkroot}
        export DEVELOPER_DIR=${appleSdk}
      '';
      # Linux: the -sys crates find the libraries with pkg-config, and every
      # binary (the animations, the programs, the tests of the harness and
      # of `linkingCrates`) links them. macOS:
      # every crate compiles and links against the SDK.
      # Fails on a Cargo.nix without the argument (the released crate2nix 0.15.0's),
      # rather than building each member's dependencies on their own.
      conventions.rust.workspace.featureUnification = "workspace";
      conventions.rust.workspace.crateOverrides =
        let
          base = lib.genAttrs (
            if isDarwin then
              lockedCrates
            else
              [
                "yeslogic-fontconfig-sys"
                "freetype-sys"
                "xkbcommon"
                "two-reel"
              ]
              ++ config.twoReel.linkingCrates
              ++ animations
              ++ lib.attrValues programs
          ) native;
          withBase = name: attrs: (base.${name} or (_: { })) attrs;
        in
        base
        // {
          # const-random (through ahash's `compile-time-rng`) bakes a seed
          # drawn at each build into the crates that use it, so every build
          # of ahash, and of all that depends on it, had other bytes: CI
          # then mixed a cached ahash with crates built against another and
          # rustc found no matching crate (E0463). A fixed seed, read when
          # the macro crate compiles (`option_env!`), makes them
          # reproducible.
          const-random-macro =
            attrs:
            let
              base = withBase "const-random-macro" attrs;
            in
            base
            // {
              preConfigure = (base.preConfigure or attrs.preConfigure or "") + ''
                export CONST_RANDOM_SEED=two-reel
              '';
            };
          # gpui-component's build script reads the icon directory that
          # gpui-kit-assets publishes through Cargo's `links` metadata, as
          # DEP_GPUI_KIT_DEFAULT_ICONS_ICONS_DIR. buildRustCrate names such
          # variables after the crate (DEP_GPUI_KIT_ASSETS_*), not after
          # `links`, and the path would be in that crate's build directory,
          # gone by then. Point it at the unpacked source instead.
          gpui-component =
            attrs:
            let
              base = withBase "gpui-component" attrs;
            in
            base
            // {
              preConfigure = (base.preConfigure or attrs.preConfigure or "") + ''
                export DEP_GPUI_KIT_DEFAULT_ICONS_ICONS_DIR=${gpuiKitAssets}/assets/icons
              '';
            };
        }
        # The conventions' buildRustCrate before `defaultTargetCfgFromRustc`
        # does not set CARGO_CFG_TARGET_HAS_ATOMIC and
        # CARGO_CFG_TARGET_FEATURE, which cargo gives every build script:
        # wgpu's then see a target without atomics and take portable-atomic,
        # which Cargo.nix leaves out for a target with 64-bit atomics. The
        # values of rustc's cfg of the host (web-target-cfg.sh, as web.nix
        # sets them for wasm). TODO: drop once standalone/nix/flake.lock
        # pins conventions with it.
        // lib.genAttrs [ "wgpu" "wgpu-core" "wgpu-hal" ] (
          name: attrs:
          let
            base = withBase name attrs;
          in
          base
          // {
            preConfigure = (base.preConfigure or attrs.preConfigure or "") + hostCfg;
          }
        );
      # In place of the members' packages (the rust feature's); the check
      # `crate-<member>` is the member's crate2nix build.
      packages =
        lib.genAttrs animations (name: lib.mkForce (wrap name name))
        // lib.mapAttrs (name: crate: wrap crate name) programs;
    };
}
