//! Easing curves and keyframes, with the meaning they have in CSS, so that
//! an animation from a web page can be carried over value for value.

/// A CSS `cubic-bezier(x1, y1, x2, y2)` timing function.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

impl CubicBezier {
    /// CSS `linear`.
    pub const LINEAR: Self = Self::new(0.0, 0.0, 1.0, 1.0);
    /// CSS `ease`.
    pub const EASE: Self = Self::new(0.25, 0.1, 0.25, 1.0);
    /// CSS `ease-in`.
    pub const EASE_IN: Self = Self::new(0.42, 0.0, 1.0, 1.0);
    /// CSS `ease-out`.
    pub const EASE_OUT: Self = Self::new(0.0, 0.0, 0.58, 1.0);
    /// CSS `ease-in-out`.
    pub const EASE_IN_OUT: Self = Self::new(0.42, 0.0, 0.58, 1.0);
    /// Past the end, then back to it: something popping into view
    /// (easings.net's `easeOutBack`).
    pub const EASE_OUT_BACK: Self = Self::new(0.34, 1.56, 0.64, 1.0);

    /// The curve through (0, 0), (x1, y1), (x2, y2) and (1, 1). As in CSS,
    /// `x1` and `x2` must lie in 0..=1.
    #[must_use]
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    /// The eased progress for `x` (the elapsed fraction), clamped to 0..=1.
    #[must_use]
    pub fn apply(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.0 || x >= 1.0 {
            return x;
        }
        let s = self.solve_x(x);
        bezier(self.y1, self.y2, s)
    }

    /// The eased progress of `t` through `start..end`: 0 before it, 1
    /// after it.
    #[must_use]
    pub fn between(&self, t: f32, start: f32, end: f32) -> f32 {
        self.apply(progress(t, start, end))
    }

    /// The curve's parameter whose x is `x`: Newton's method, then
    /// bisection where the slope is too flat.
    fn solve_x(&self, x: f32) -> f32 {
        let mut s = x;
        for _ in 0..8 {
            let error = bezier(self.x1, self.x2, s) - x;
            if error.abs() < 1e-6 {
                return s;
            }
            let slope = bezier_slope(self.x1, self.x2, s);
            if slope.abs() < 1e-6 {
                break;
            }
            s -= error / slope;
        }
        let (mut low, mut high) = (0.0_f32, 1.0_f32);
        s = x;
        for _ in 0..40 {
            let value = bezier(self.x1, self.x2, s);
            if (value - x).abs() < 1e-6 {
                break;
            }
            if value < x {
                low = s;
            } else {
                high = s;
            }
            s = f32::midpoint(low, high);
        }
        s
    }
}

/// One coordinate of the curve with end points 0 and 1 at parameter `s`.
fn bezier(p1: f32, p2: f32, s: f32) -> f32 {
    let r = 1.0 - s;
    3.0 * r * r * s * p1 + 3.0 * r * s * s * p2 + s * s * s
}

fn bezier_slope(p1: f32, p2: f32, s: f32) -> f32 {
    let r = 1.0 - s;
    3.0 * r * r * p1 + 6.0 * r * s * (p2 - p1) + 3.0 * s * s * (1.0 - p2)
}

/// Linear interpolation from `a` to `b`.
#[must_use]
pub fn lerp(a: f32, b: f32, progress: f32) -> f32 {
    a + (b - a) * progress
}

/// The progress of `t` through `start..end`, clamped to 0..=1.
#[must_use]
pub fn progress(t: f32, start: f32, end: f32) -> f32 {
    if end <= start {
        return if t < start { 0.0 } else { 1.0 };
    }
    ((t - start) / (end - start)).clamp(0.0, 1.0)
}

/// A CSS `@keyframes` track of one number: `(offset, value)` pairs,
/// offsets in 0..=1 of the cycle, with one timing function applied to every
/// segment between two keyframes, as `animation-timing-function` does.
#[derive(Clone, Debug)]
pub struct Keyframes {
    frames: Vec<(f32, f32)>,
    easing: CubicBezier,
}

impl Keyframes {
    /// The track from keyframes in any order.
    ///
    /// # Panics
    ///
    /// When `frames` is empty.
    #[must_use]
    pub fn new(frames: &[(f32, f32)], easing: CubicBezier) -> Self {
        assert!(!frames.is_empty(), "keyframes need at least one frame");
        let mut frames = frames.to_vec();
        frames.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { frames, easing }
    }

    /// The value at `offset` (0..=1 of the cycle); before the first and after
    /// the last keyframe, their values.
    #[must_use]
    pub fn at(&self, offset: f32) -> f32 {
        let first = self.frames[0];
        if offset <= first.0 {
            return first.1;
        }
        for pair in self.frames.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if offset <= b.0 {
                let p = self.easing.apply(progress(offset, a.0, b.0));
                return lerp(a.1, b.1, p);
            }
        }
        self.frames[self.frames.len() - 1].1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn linear_is_identity() {
        for i in 0..=10 {
            let x = f32::from(u8::try_from(i).unwrap()) / 10.0;
            assert!(close(CubicBezier::LINEAR.apply(x), x));
        }
    }

    #[test]
    fn ease_in_out_is_symmetric() {
        let e = CubicBezier::EASE_IN_OUT;
        assert!(close(e.apply(0.5), 0.5));
        assert!(close(e.apply(0.25) + e.apply(0.75), 1.0));
        // Slow at the ends.
        assert!(e.apply(0.1) < 0.1);
        assert!(e.apply(0.9) > 0.9);
    }

    #[test]
    fn ease_matches_browsers() {
        // Chrome's value of `ease` at 0.25: 0.4085.
        assert!((CubicBezier::EASE.apply(0.25) - 0.4085).abs() < 2e-3);
    }

    #[test]
    fn between_eases_and_holds() {
        let e = CubicBezier::EASE_IN_OUT;
        assert!(close(e.between(0.0, 1.0, 3.0), 0.0));
        assert!(close(e.between(2.0, 1.0, 3.0), 0.5));
        assert!(close(e.between(5.0, 1.0, 3.0), 1.0));
        assert!(close(e.between(1.5, 1.0, 3.0), e.apply(0.25)));
    }

    #[test]
    fn back_out_overshoots_and_settles() {
        let e = CubicBezier::EASE_OUT_BACK;
        assert!(e.apply(0.7) > 1.0);
        assert!(close(e.apply(1.0), 1.0));
    }

    #[test]
    fn keyframes_interpolate_and_hold() {
        let k = Keyframes::new(&[(0.0, 1.0), (0.5, 0.0), (1.0, 1.0)], CubicBezier::LINEAR);
        assert!(close(k.at(-1.0), 1.0));
        assert!(close(k.at(0.25), 0.5));
        assert!(close(k.at(0.5), 0.0));
        assert!(close(k.at(0.75), 0.5));
        assert!(close(k.at(2.0), 1.0));
    }
}
