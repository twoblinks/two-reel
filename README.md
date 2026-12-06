# two-reel

Animations drawn with [gpui](https://www.gpui.rs/) (the `gpui-pre` snapshot
of Zed's crates that [gpui-kit](https://gpui-kit.com) is built on), and a
harness that previews them in a window, renders them to video files and
plays them in the browser.

| Directory | What |
|---|---|
| [crates/harness/](crates/harness/) | `two-reel`: the `Animation` trait, the preview window, the renderer and the command line every animation shares. On wasm only the `Animation` trait, backdrops and settings |
| [crates/motion/](crates/motion/) | `two-reel-motion`: movement over time: CSS-style easing and keyframes, values that interpolate (`Lerp`), tracks of steps that ease from one to the next (`Track`) and scenes made of beats with holds of adjustable length (`Beats`) |
| [crates/web/](crates/web/) | `two-reel-web`: the player in the browser (wasm): the animation's canvas on its backdrop, controlled by the page through JavaScript functions; its page (`page/`) |
| [crates/two-blinks-logo/](crates/two-blinks-logo/) | the demo: the Two Blinks logo blinking as on its website, one 6 s cycle of the page's CSS `blink` keyframes, value for value, the double blink one second in; it loops without a seam |

## Building

Rust as `rust-toolchain.toml` names it (rustup picks it up), and
[ffmpeg](https://ffmpeg.org/) on `PATH` for `render`. Or the dev shell,
which has all of it ([Development](#development)).

- **Linux**: `pkg-config` and the development files of fontconfig,
  freetype, libxkbcommon, libxcb, libX11 and Wayland; at run time the
  Vulkan loader with a driver. The preview runs under X11 or Wayland.
  Without a GPU (a container, CI), Mesa's software renderer lavapipe
  draws: point `VK_ICD_FILENAMES` at its `lvp_icd.<arch>.json`.
- **macOS**: Xcode's command line tools. The Metal shaders are compiled
  when the program starts (gpui's `runtime_shaders`), so no Metal compiler
  is needed.

## Running an animation

```bash
cargo run --release -p two-blinks-logo
```

opens the preview: the canvas at its size, a transport bar below it (play,
step a frame, a timeline: dragging it seeks and pauses) and an inspector
on the right with the background (the one the animation was designed for,
black, white, a checkerboard that shows the transparency, or any colour
from the palette button), the crop and the playback speed and looping. The
crop (`c`, or its switch) shows the part of the canvas the output keeps:
drag inside it to move it, a handle to resize it, outside it to draw a new
one; the aspect ratio (free, the canvas's, 16:9, 4:3, 1:1, 4:5, 9:16), the
zoom, the numbers and the `--crop` argument are in the inspector. Keys,
unless a control has the focus (using a control, a click on the canvas or
Escape gives it back): space plays and pauses, left and right step a frame
(with shift a second), home and end jump to the ends, `l` toggles looping,
`s` cycles the speed (1, 0.5, 0.25, 0.1: slow motion for a blink), `b` the
backdrop, `c` the crop; `--background black|white|checkerboard|#rrggbb`
starts with another. The controls are gpui-kit's components.

Export… (or `e`) opens a dialog with the choices of `render` and `frame`
below: format (MP4 in H.264, H.265 or AV1, ProRes, a PNG sequence, or a
PNG of the frame shown), height, frame rate, repeats, quality, transparency
and where to save. It takes the preview's background, crop and settings,
shows the command line that does the same (to copy into a script), and
runs it: the inspector shows the progress, a notification the result.

```bash
cargo run --release -p two-blinks-logo -- render
```

renders the video without a window: 2160 pixels high (`--height`), at the
animation's frame rate (`--fps`), H.264 at CRF 16 into
`two-blinks-logo-<date>-<time>.mp4` (`--output`; the date keeps earlier
renders). `--codec h265|av1` makes smaller files, `--codec prores` a
ProRes 422 HQ `.mov` for a video editor, `--png-dir` writes the frames as
PNG files. `--background` puts the designed backdrop behind the animation
(`preferred`, the default), another (`black`, `white`, `checkerboard`,
`#rrggbb`), or none: `transparent`, with `--codec prores` (ProRes 4444
with alpha) or `--png-dir` (PNGs with alpha). `--crop x,y,width,height`
keeps only that part of the canvas (logical pixels; the preview's crop
shows the argument to copy), scaled to the height; `preview --crop` starts
with one. `--repeat <n>` plays it n times in a row (a looping animation
leaves out its last frame, the same picture as the first, so the repeats
join without a seam). `frame --at <seconds>` renders one frame to a PNG,
`info` prints the length (with `--set`, the length with those settings),
size and settings, `--help` the rest.

A render that fails leaves no video under the name, nor replaces an
earlier one: ffmpeg writes `<name>.partial.<ext>`, renamed when it
succeeded and removed when the render fails. An interrupted one (Ctrl-C)
leaves the partial file.

## How it works

An animation implements `two_reel::Animation`: a title, a duration
(`duration(params)`: a setting may change it), a canvas size in logical
pixels (default 1280 x 720), a frame rate, whether it loops, the backdrop
it was designed for, its fonts, its settings, and `frame(t, params)`, the
gpui element tree at `t` seconds on a transparent canvas. `frame` depends
on `t` and the settings alone, so any frame can be drawn in any order. Its
`main` calls `two_reel::main`, which parses the command line. Everything
that reads the length (the timeline, the export, `render`, `info`,
`frame --at`, the browser's `info()`) reads it with the current settings.

A scene can be made of beats (`two_reel_motion::Beats`): each beat has its
own motion and a hold after it, so that a part can be made longer without
slowing its motion. `Beats::at(t)` gives the beat, the time in its motion
(its end during the hold) and the hold, if one is on; during it the scene
draws the beat's end pose and small motions that look right for any length
(blinks, a puffing chimney): `Hold::cycle` counts their rounds and leaves
out one the hold has no room for. For beats that are parts of one story,
`Beats::motion_time` is the story's time (standing still in a hold) and
`Beats::scene_time` its inverse; `Beats::start` is when a beat starts.

- **Preview**: a normal gpui window with the canvas at its logical size,
  the transport bar below it and the inspector beside it (gpui-kit's
  components, `preview/`); playback follows the wall clock. Text is
  greyscale antialiased, as in the renders.
- **Render**: gpui's `HeadlessAppContext` (feature `test-support`) with the
  platform's GPU renderer, Metal on macOS and wgpu (Vulkan) on Linux,
  draws each frame into a texture at a scale factor of
  `height / canvas height` and reads it back. ffmpeg encodes the RGBA
  frames to BT.709 video. The renderers draw onto an opaque target, so a
  transparent frame is drawn twice, on black and on white: over black a
  pixel is its premultiplied colour, and white minus black is one minus
  its alpha (a difference matte). Text is shaped by the platform's text
  system (Core Text, or cosmic-text on Linux).

## Settings

An animation declares settings (`Animation::params`): numbers in a range,
colours, toggles and choices, each with an id, a label and a default; the
harness checks the declarations when it starts. The preview's inspector
shows a control for each in its Settings section, with Reset to go back to
the defaults and, once something differs, the `--set` arguments to copy.
`info` lists them, and `preview`, `render` and `frame` take
`--set id=value` (again for more), e.g.
`two-blinks-logo render --set colour=#1f5fbf --set wordmark=off`.
`frame(t, params)` reads them with `params.number("id")`, `color`,
`toggle` and `choice`. The holds of a scene's beats are settings too:
`two_reel::params::holds(&BEATS)` declares one per beat (id
`hold-<beat id>`, labelled `Hold: <beat name>`, 0 to 10 s, the beat's
default), `params.beats(&BEATS)` gives the timeline with their values.
Text (`id=value`) is how values travel: `--set` parses it and
`Params::assignments` prints it.

## In the browser

Each animation also builds for the browser: on wasm its `main` runs the
player of `two-reel-web` instead of the command line, and gpui draws with
WebGPU, or WebGL2 where the browser has no WebGPU. A page is the
player's `page/` and what [wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen)'s
command line makes of the binary; it must be the version of the
`wasm-bindgen` crate in `Cargo.lock`:

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
```

```bash
cargo build --release -p two-blinks-logo --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-name animation --out-dir target/page \
  target/wasm32-unknown-unknown/release/two-blinks-logo.wasm
cp crates/web/page/* crates/two-blinks-logo/assets/Sora-OFL.txt target/page/
python3 -m http.server -d target/page
```

The keys of the preview work (space, left and right, home and end, `l`).
A page that embeds the player (in a frame of the same origin) listens for
the event `two-reel-ready` before it sets the frame's `src`, or finds
`window.twoReel` of the frame already set, and then uses it. The player
sends it once its window opened; `two-reel-failed` (with the reason) when
it could not start: its fonts, its window, or no graphics (no WebGPU or
WebGL2) within 30 s.

| Function | What |
|---|---|
| `info()` | the animation as JSON: `title`, `duration` and `frames` (with the current settings), `fps`, `looping`, `width`, `height`, `backdrop`, `params` (its settings: `id`, `label`, `kind`, `default`; a number's `min`, `max`, `step`, `unit`; a choice's `options`) |
| `status()` | the playback as JSON: `t`, `playing`, `speed`, `looping`, `backdrop`, `duration` (with the current settings), `params` (values by id), `assignments` (the `--set` of those not at their default) |
| `play()`, `pause()`, `toggle()` | play from the current time, pause |
| `seek(t)`, `step(frames)` | go to `t` seconds; step frames and pause |
| `drawFrame(t)` | pause at `t` seconds; a promise that resolves once that frame is on the canvas, before the browser shows it: code that reads the canvas next, without awaiting anything else, gets this frame (e.g. to encode a video in the browser). The player's keys wait until then, and the page calls no function that changes the time meanwhile. Fails when a later `drawFrame` replaced it first |
| `setSpeed(factor)`, `setLooping(on)` | the playback speed, looping |
| `setBackdrop(name)` | `designed`, `black`, `white`, `checkerboard` or `#rrggbb` |
| `set("id=value")`, `resetSettings()` | a setting, as `--set` takes it; all back to their defaults |
| `setZoom(factor)` | the scale the embedding page shows the frame at (CSS), so that gpui draws at the pixels shown; `?zoom=` sets it at the start |

The canvas has the animation's size in CSS pixels, centred in the page.
To show it smaller or larger, the embedding page makes the frame that size
and scales it with CSS, and sets the same zoom: the player then reports a
device pixel ratio times the zoom, and hides the browser's own size of the
canvas in device pixels, so that gpui draws at the pixels shown. Under a
Content-Security-Policy, the page needs `script-src 'self'
'wasm-unsafe-eval'`; it has no inline script or style.

## Making an animation

In this workspace, a crate in `crates/<name>/` with a binary, like
`two-blinks-logo`; in a workspace of your own, the crates as git
dependencies:

```toml
[dependencies]
gpui = { package = "gpui-pre", version = "=0.3.15" }
two-reel = { git = "https://github.com/twoblinks/two-reel" }
two-reel-motion = { git = "https://github.com/twoblinks/two-reel" }

[target.'cfg(target_family = "wasm")'.dependencies]
two-reel-web = { git = "https://github.com/twoblinks/two-reel" }
```

Its `main` calls `two_reel::main` natively and `two_reel_web::run` on
wasm. `gpui` must be the version this workspace pins.

Fonts go into the crate's `assets/` with their licence: the Two Blinks
wordmark's Sora SemiBold is a static instance (weight 600) of Sora's
variable font from [google/fonts](https://github.com/google/fonts/tree/main/ofl/sora),
made with `fonttools varLib.instancer`, under the
[SIL Open Font License](crates/two-blinks-logo/assets/Sora-OFL.txt).

## gpui and gpui-kit

gpui is `gpui-pre`, the snapshot of Zed's gpui crates that
[gpui-kit](https://github.com/longbridge/gpui-kit) pins; both come from
crates.io (`gpui`, `gpui_platform`, `gpui-kit` in [Cargo.toml](Cargo.toml),
exact versions). `cargo update` takes the newest compatible versions of the
rest. To move on: take the `gpui-pre` version of the new gpui-kit release,
change all three, then `cargo update`.

## Development

The dev shell ([nix/](nix/), with [Nix](https://nixos.org/) and
[direnv](https://direnv.net/): `direnv allow` once) has the Rust toolchain,
gpui's libraries, ffmpeg, the linters and `menu`, which lists its
commands; `nix flake check "git+file:$PWD?dir=nix"` builds and tests
everything. Its features and the coding agents' rules
(AGENTS.md) come from the shared
[conventions](https://github.com/twoblinks/conventions).

The dev container ([.devcontainer/](.devcontainer/devcontainer.json))
has Nix and direnv, which load the dev shell in it, and the coding agents.
VS Code's "Reopen in Container" starts it; from the dev shell on the host,
`devc` does (`devc --help`). The image is built with Nix, so the host needs
Nix and Docker or Podman; on a Mac also a Linux builder for Nix, such as
nix-darwin's `nix.linux-builder`.

This repository is published from a private monorepo, where its history
continues and its CI runs; it has no CI of its own. A pull request here
is ported there by hand, keeping its author, and comes back with the
next publish.

## License

Apache-2.0 ([LICENSE](LICENSE)). The Sora font of the demo: SIL Open Font
License 1.1. The Two Blinks name and logo are the demo's subject, not part
of the licence's grant of trademark rights (section 6 of the licence).
