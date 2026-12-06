# The options of the two-reel flake modules (gpui.nix, web.nix): what a
# Cargo workspace that uses the harness builds.
{ flake-parts-lib, lib, ... }:
{
  options.perSystem = flake-parts-lib.mkPerSystemOption (
    { config, ... }:
    {
      options.twoReel = {
        animations = lib.mkOption {
          type = lib.types.listOf lib.types.str;
          default = [ ];
          example = [ "two-blinks-logo" ];
          description = "Workspace members that are animations, each in `crates/<name>/` with a binary `<name>`: the packages `<name>` (the binary with ffmpeg and gpui's run-time libraries) and `<name>-web` (its page for the browser), and the check `<name>-web`.";
        };
        programs = lib.mkOption {
          type = lib.types.attrsOf lib.types.str;
          default = { };
          example = {
            browse = "my-browse";
          };
          description = "Other gpui programs of the workspace, as packages: program name to the member that has it.";
        };
        linkingCrates = lib.mkOption {
          type = lib.types.listOf lib.types.str;
          default = [ ];
          description = "Members besides the harness, the animations and `programs` that link gpui's native libraries on Linux (a library with gpui tests, a binary that draws).";
        };
        workspaceRoot = lib.mkOption {
          type = lib.types.path;
          default = config.conventions.src;
          defaultText = lib.literalMD "`conventions.src`";
          description = "The directory with the workspace's Cargo.toml, Cargo.lock and Cargo.nix, for the wasm build and the animations' descriptions: the same workspace as `conventions.src`, but in a tree that also holds its path dependencies outside it (`conventions.rust.workspace.repository`).";
        };
        web = {
          page = lib.mkOption {
            type = lib.types.path;
            default = config.twoReel.workspaceRoot + "/crates/web/page";
            defaultText = lib.literalMD "`crates/web/page` of `workspaceRoot`";
            description = "The player's page (two-reel-web's `page/`: index.html, player.js, player.css), copied into every animation's page.";
          };
          extraFiles = lib.mkOption {
            type = lib.types.attrsOf lib.types.path;
            default = { };
            example = lib.literalExpression ''{ "font-license.txt" = ./fonts/OFL.txt; }'';
            description = "More files in every animation's page, by name, e.g. the licence of a font the animations embed.";
          };
        };
      };
    }
  );
}
