# two-blinks-logo

Renders the Two Blinks wordmark and two blinking bars in a six-second loop.
[`Logo`](src/main.rs) implements `Animation` with
[keyframes](../motion/README.md) timed to match the landing page.

The native binary calls [`two_reel::main`](../harness/README.md) for
`preview`, `frame` and `render`. The WebAssembly build passes the same logo to
[`two_reel_web::run`](../web/README.md).
