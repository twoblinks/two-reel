# two-reel

Turns a gpui element tree into a preview, a still frame or a video. Implement
`Animation` and pass it to `two_reel::main` for the native command line. The
[browser player](../web/README.md) uses the same trait.

`Animation::frame` draws a given time in seconds with the current `Params`.
Use `frame_count` and `frame_time` to enumerate frames. A loop leaves out the
final instant so the first frame plays just once per cycle.
