//! Movement over time, for animations whose frame is a function of the
//! time: easing curves and keyframes as CSS has them ([`easing`]),
//! values that move from step to step ([`track`]), and scenes made of
//! beats, each with a hold of adjustable length after it ([`beats`]).
//!
//! No dependencies, so that the harness, the animations and any
//! drawing code they share can all use it.

pub mod beats;
pub mod easing;
pub mod track;

pub use beats::{Beat, Beats, Hold, Moment};
pub use easing::{CubicBezier, Keyframes, lerp, progress};
pub use track::{Lerp, Step, Track};
