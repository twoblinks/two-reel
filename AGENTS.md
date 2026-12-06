# two-reel

Animations drawn with gpui, and the harness that previews them, renders
them to video and plays them in the browser (README.md).

- An animation's `frame` is a function of the time and its settings
  (`params`) alone: the preview seeks and the renderer draws without a
  window, and both must show the same picture.
- What a person may want to adjust in an animation (colours, sizes,
  timing) is a setting (`Animation::params`, `crates/harness/src/params.rs`),
  not a constant: the preview shows a control for it, `--set` sets it.
- Check a change by rendering frames (`<animation> frame --at <s>`) and
  looking at them, not only by building.
- Animations and the harness's common part also build for the browser
  (wasm32, README.md "In the browser"): native-only code (the command
  line, preview, renderer, files, threads, `std::time::Instant`) stays
  behind `cfg(not(target_family = "wasm"))`. Check a change there with
  `cargo clippy --target wasm32-unknown-unknown` and a look at the page
  (its warnings that clap, jiff and shlex go unused on wasm are expected:
  they stay plain dependencies of the harness, its Cargo.toml says why).
- Before committing: `cargo fmt --check`, `cargo clippy --all-targets --
  -D warnings`, `cargo test` and `cargo deny check` (licences in
  `deny.toml`: permissive and weak copyleft, no GPL).
- After changing `Cargo.lock`: `crate2nix generate` with a crate2nix
  newer than 0.15.0 (the committed `Cargo.nix` takes
  `featureUnification`), for Nix builds with one derivation per crate.
- Silence a lint with `#[expect(lint, reason = "...")]` on the smallest
  item, not `allow`.
- Keep the crates free of any one project's characters, branding or
  services: they are a library for others' animations. The demo
  (`crates/two-blinks-logo`) is the only animation here.

## UI components

The preview's controls are [gpui-kit](https://gpui-kit.com)'s
(`gpui_kit::component`, Apache-2.0, by Longbridge), in the two-reel theme
(`crates/harness/assets/theme.json`, 3 px corners).

- Use a gpui-kit component (Button, ButtonGroup, Slider, Select, Switch,
  ColorPicker, Input, Dialog, ...) before drawing a control yourself. Read
  its page (`https://gpui-kit.com/component/<name>.md`) and the source of
  the pinned version for the real API; follow its
  [design guides](https://gpui-kit.com/docs/design-guides.md) (spacing
  scale, hierarchy, interface copy).
- Colours and radii come from `cx.theme()`, not literals; literals are
  for theme.json and for colours that are data (an animation's backdrop).
- gpui is gpui-kit's `gpui-pre` snapshot: bump `gpui`, `gpui_platform` and
  `gpui-kit` in `Cargo.toml` together.
- For other well-known problems use an established crate, and check its
  licence with `cargo deny check`.
- Check a change to the preview by looking at screenshots of its window,
  including the states a change touches (an open popover, a hover).

<!-- conventions:begin -->
## Shared conventions

This project follows shared conventions from https://github.com/twoblinks/conventions
(layers: general). Run this at the start of a session and follow its output:

```sh
nix --extra-experimental-features 'nix-command flakes' run 'git+https://github.com/twoblinks/conventions?dir=nix#conventions' -- sync --url https://github.com/twoblinks/conventions general
```

Claude Code runs it automatically (SessionStart hook).
<!-- conventions:end -->
