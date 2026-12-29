//! Values that move from step to step: a [`Track`] holds a value from
//! one step until the next starts, and eases between them.

use crate::easing::CubicBezier;

/// A value that moves to another: `self` at 0, `to` at 1.
pub trait Lerp {
    /// Interpolate from this value to `to`. The caller supplies progress
    /// along the transition, after applying the easing curve.
    #[must_use]
    fn lerp(&self, to: &Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        crate::easing::lerp(*self, *to, t)
    }
}

impl<T: Lerp, const N: usize> Lerp for [T; N] {
    fn lerp(&self, to: &Self, t: f32) -> Self {
        std::array::from_fn(|i| self[i].lerp(&to[i], t))
    }
}

/// A step of a [`Track`]: from `at` seconds on, the track moves to
/// `value` in `ease` seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step<T> {
    pub at: f32,
    pub ease: f32,
    pub value: T,
}

/// A value over time, in steps: from a step's `at` on, it moves from the
/// step before (settled by then) to the step's value in `ease` seconds,
/// easing in and out. The first step's value holds until the second
/// starts; its `ease` is unused.
#[derive(Clone, Debug)]
pub struct Track<T> {
    steps: Vec<Step<T>>,
}

impl<T> Track<T> {
    /// The track of `steps`, `(at, ease, value)` each, in the order of
    /// their `at`.
    ///
    /// # Panics
    ///
    /// When `steps` is empty or out of order.
    #[must_use]
    pub fn new(steps: Vec<(f32, f32, T)>) -> Self {
        assert!(!steps.is_empty(), "a track needs at least one step");
        assert!(
            steps.windows(2).all(|w| w[0].0 <= w[1].0),
            "a track's steps go in the order of their time"
        );
        let steps = steps
            .into_iter()
            .map(|(at, ease, value)| Step { at, ease, value })
            .collect();
        Self { steps }
    }

    /// The steps, in order.
    #[must_use]
    pub fn steps(&self) -> &[Step<T>] {
        &self.steps
    }

    /// Where the track is at `t`: the value it comes from, the one it moves
    /// to, and how far it is, eased (0..=1). Before the second step both
    /// are the first, at 1.
    #[must_use]
    pub fn segment(&self, t: f32) -> (&T, &T, f32) {
        let i = self
            .steps
            .iter()
            .rposition(|s| s.at <= t)
            .unwrap_or_default();
        let now = &self.steps[i];
        if i == 0 {
            return (&now.value, &now.value, 1.0);
        }
        let p = CubicBezier::EASE_IN_OUT.between(t, now.at, now.at + now.ease);
        (&self.steps[i - 1].value, &now.value, p)
    }
}

impl<T: Lerp> Track<T> {
    /// The value at `t`.
    #[must_use]
    pub fn at(&self, t: f32) -> T {
        let (before, now, p) = self.segment(t);
        before.lerp(now, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn holds_then_eases_to_each_step() {
        let track = Track::new(vec![(0.0, 0.0, 1.0), (2.0, 1.0, 3.0), (5.0, 0.0, 0.0)]);
        assert!(close(track.at(-1.0), 1.0));
        assert!(close(track.at(1.9), 1.0));
        assert!(close(track.at(2.5), 2.0));
        assert!(close(
            track.at(2.25),
            1.0 + 2.0 * CubicBezier::EASE_IN_OUT.apply(0.25)
        ));
        assert!(close(track.at(4.0), 3.0));
        // No easing time: a jump.
        assert!(close(track.at(5.0), 0.0));
    }

    #[test]
    fn segment_names_both_ends() {
        let track = Track::new(vec![(0.0, 0.0, 'a'), (1.0, 2.0, 'b')]);
        assert_eq!(track.segment(0.5), (&'a', &'a', 1.0));
        let (from, to, p) = track.segment(2.0);
        assert_eq!((from, to), (&'a', &'b'));
        assert!(close(p, 0.5));
    }

    #[test]
    #[should_panic(expected = "order")]
    fn steps_must_be_in_order() {
        let _ = Track::new(vec![(1.0, 0.0, 1.0), (0.0, 0.0, 2.0)]);
    }

    #[test]
    fn arrays_lerp_by_element() {
        let a = [0.0_f32, 10.0];
        assert_eq!(a.lerp(&[2.0, 20.0], 0.5), [1.0, 15.0]);
    }
}
