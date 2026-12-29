# two-reel-web

Plays a [two-reel](../harness/README.md) animation in a browser canvas. Call
`two_reel_web::run` once from the animation's WebAssembly entry point. The
player loads the fonts and starts at time zero. Use `await ready()` in the
page to wait for the player window to open.

The embedding page can read `info()` and `status()` as JSON and control
playback with `play()`, `pause()`, `seek(seconds)` and `step(frames)`. See
[the JavaScript bindings](src/js.rs) for settings and error conditions.
