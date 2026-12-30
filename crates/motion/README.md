# two-reel-motion

Computes animation values at a given time without a renderer or a clock. [The
logo](../two-blinks-logo/README.md) uses `Keyframes` and `CubicBezier` to
reproduce a CSS blink.

Use `Track::at` for a sequence of moves and holds. Implement `Lerp` to
interpolate a custom value. `Beats` divides a scene into actions with
adjustable pauses.
