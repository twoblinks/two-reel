# The demo animation (crates/two-blinks-logo) as a package and a page for
# the browser, and as a command of the dev shell: it runs the package with
# `nix run`, built on the first call and again only after a change. Without
# arguments its preview opens; `two-blinks-logo render` writes a video
# (README.md).
{
  perSystem =
    { config, ... }:
    {
      twoReel.animations = [ "two-blinks-logo" ];
      # The licence of the wordmark's font, which the logo's wasm carries.
      twoReel.web.extraFiles."font-license.txt" =
        config.conventions.src + "/crates/two-blinks-logo/assets/Sora-OFL.txt";
      conventions.commands.two-blinks-logo = {
        installable = "nix#two-blinks-logo";
        help = "the Two Blinks logo animation: preview, `render` to a video, `--help`";
      };
    };
}
