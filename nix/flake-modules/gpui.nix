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
      # Fails on a Cargo.nix without the setting (the released crate2nix 0.15.0's),
      # rather than building each member's dependencies on their own.
      conventions.rust.workspace.featureUnification = "workspace";
      # The crates' settings for gpui (../crate2nix-gpui.nix): on Linux the
      # -sys crates, and every binary (the animations, the programs, the
      # tests of the harness and of `linkingCrates`), link gpui's libraries;
      # on macOS every crate compiles and links against the SDK.
      conventions.rust.workspace.crate2nixConfig = lib.mkIf (config.conventions.src != null) (
        import ../crate2nix-gpui.nix {
          lock = "${config.conventions.src}/Cargo.lock";
          linking = [
            "two-reel"
          ]
          ++ config.twoReel.linkingCrates
          ++ animations
          ++ lib.attrValues programs;
          seed = "two-reel";
        }
      );
      # In place of the members' packages (the rust feature's); the check
      # `crate-<member>` is the member's crate2nix build.
      packages =
        lib.genAttrs animations (name: lib.mkForce (wrap name name))
        // lib.mapAttrs (name: crate: wrap crate name) programs;
    };
}
