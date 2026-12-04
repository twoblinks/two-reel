//! The Two Blinks logo blinking, as on the landing page: the mark (two
//! bars) above the wordmark "TWO BLINKS" in Sora `SemiBold`. The bars blink
//! twice, quickly, then pause: the page's CSS animation `blink`, one 6 s
//! cycle of it, value for value:
//!
//! ```css
//! .mark rect { transform-origin: center; animation: blink 6s ease-in-out infinite; }
//! @keyframes blink {
//!   0%, 86%, 90%, 94%, 100% { transform: scaleY(1); }
//!   88%, 92% { transform: scaleY(0.08); }
//! }
//! ```
//!
//! The clip starts `PHASE` seconds into the cycle, so that the blinks come
//! one second in, and it loops without a seam.
//!
//! Sizes are the page's (`.mark` 120 px wide, the wordmark 2.4rem with
//! 0.32em tracking, 1.75rem between them), times `SCALE`.

use std::borrow::Cow;

use gpui::{
    AnyElement, Bounds, FontWeight, Path, PathBuilder, Pixels, Rgba, canvas, div, point,
    prelude::*, px, rgb, size,
};
use two_reel::{Animation, Backdrop, Param, Params};
use two_reel_motion::{CubicBezier, Keyframes};

/// The page's sizes, scaled for a 1280 x 720 canvas.
const SCALE: f32 = 2.0;
/// The mark's viewBox is 40 x 32 units, shown 120 px wide on the page.
const UNIT: f32 = 3.0 * SCALE;
const BAR_WIDTH: f32 = 15.0 * UNIT;
const BAR_HEIGHT: f32 = 32.0 * UNIT;
const BAR_GAP: f32 = 10.0 * UNIT;
const BAR_RADIUS: f32 = 1.4 * UNIT;
/// 2.4rem.
const FONT_SIZE: f32 = 38.4 * SCALE;
/// 0.32em.
const TRACKING: f32 = 0.32 * FONT_SIZE;
/// 1.75rem.
const GAP: f32 = 28.0 * SCALE;

/// The page's light theme: the backdrop the logo is made for, and its colour.
const BACKGROUND: u32 = 0x00fa_fafa;
const FOREGROUND: u32 = 0x0011_1111;

/// The page's cycle.
const CYCLE: f32 = 6.0;
/// The blinks start at 86% of the cycle; the clip starts 1 s before that.
const PHASE: f32 = 0.86 * CYCLE - 1.0;

const SORA: &[u8] = include_bytes!("../assets/Sora-SemiBold.ttf");

/// The easings the blink offers (`--set easing=...`), as CSS names them,
/// with their curves; the first is the page's.
const EASING_CURVES: [(&str, &str, CubicBezier); 3] = [
    ("ease-in-out", "Ease in-out", CubicBezier::EASE_IN_OUT),
    ("ease", "Ease", CubicBezier::EASE),
    ("linear", "Linear", CubicBezier::LINEAR),
];
/// `EASING_CURVES` as the setting's options.
const EASINGS: &[(&str, &str)] = &[
    (EASING_CURVES[0].0, EASING_CURVES[0].1),
    (EASING_CURVES[1].0, EASING_CURVES[1].1),
    (EASING_CURVES[2].0, EASING_CURVES[2].1),
];

/// The middle of the double blink, as a fraction of the cycle.
const BLINK_MIDDLE: f32 = 0.90;

struct Logo;

/// The blink as the settings shape it.
struct Blink {
    keyframes: Keyframes,
}

impl Blink {
    /// The page's blink (`depth` 0.92, `speed` 1, ease-in-out) or another:
    /// `depth` is how far the bars close (1: shut), `speed` shortens the
    /// blinks about their middle.
    fn new(depth: f32, speed: f32, easing: &str) -> Self {
        let closed = 1.0 - depth;
        let at = |offset: f32| BLINK_MIDDLE + (offset - BLINK_MIDDLE) / speed;
        // The setting takes only these names.
        let easing = EASING_CURVES
            .iter()
            .find(|(name, _, _)| *name == easing)
            .map_or(CubicBezier::EASE_IN_OUT, |(_, _, curve)| *curve);
        Self {
            keyframes: Keyframes::new(
                &[
                    (0.0, 1.0),
                    (at(0.86), 1.0),
                    (at(0.88), closed),
                    (at(0.90), 1.0),
                    (at(0.92), closed),
                    (at(0.94), 1.0),
                    (1.0, 1.0),
                ],
                easing,
            ),
        }
    }

    fn from_params(params: &Params) -> Self {
        Self::new(
            params.number("depth") / 100.0,
            params.number("speed"),
            params.choice("easing"),
        )
    }

    /// The bars' vertical scale at `t` seconds into the clip.
    fn bar_scale(&self, t: f32) -> f32 {
        self.keyframes.at(((t + PHASE) % CYCLE) / CYCLE)
    }
}

impl Animation for Logo {
    fn title(&self) -> &'static str {
        "Two Blinks logo"
    }

    fn duration(&self, _params: &Params) -> f32 {
        CYCLE
    }

    fn looping(&self) -> bool {
        true
    }

    fn backdrop(&self) -> Backdrop {
        Backdrop::Color(rgb(BACKGROUND))
    }

    fn fonts(&self) -> Vec<Cow<'static, [u8]>> {
        vec![Cow::Borrowed(SORA)]
    }

    fn font_families(&self) -> Vec<&'static str> {
        vec!["Sora"]
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::color("colour", "Colour", FOREGROUND),
            Param::toggle("wordmark", "Wordmark", true),
            Param::number("depth", "Blink depth", 92.0, 0.0..=100.0)
                .step(1.0)
                .unit("%"),
            Param::number("speed", "Blink speed", 1.0, 0.5..=2.0)
                .step(0.05)
                .unit("×"),
            Param::choice("easing", "Easing", "ease-in-out", EASINGS),
        ]
    }

    fn frame(&self, t: f32, params: &Params) -> AnyElement {
        let fg = params.color("colour");
        let scale = Blink::from_params(params).bar_scale(t);
        let line =
            |word: &str| {
                let letters: Vec<_> = word.chars().collect();
                let last = letters.len() - 1;
                div().flex().flex_row().justify_center().children(
                    letters.into_iter().enumerate().map(|(i, c)| {
                        div()
                            .when(i < last, |d| d.mr(px(TRACKING)))
                            .child(c.to_string())
                    }),
                )
            };

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(GAP))
            .text_color(fg)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(BAR_GAP))
                    .h(px(BAR_HEIGHT))
                    .items_center()
                    .child(bar(fg, scale))
                    .child(bar(fg, scale)),
            )
            .when(params.toggle("wordmark"), |logo| {
                logo.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .font_family("Sora")
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(FONT_SIZE))
                        .line_height(px(1.25 * FONT_SIZE))
                        .child(line("TWO"))
                        .child(line("BLINKS")),
                )
            })
            .into_any_element()
    }
}

/// One bar of the mark, scaled vertically about its centre, as CSS's
/// `scaleY` does it (`transform-box: fill-box; transform-origin: center`):
/// the corners' vertical radius shrinks with the bar, so a closed bar is a
/// thin slit, not a pill. Drawn as a path, since gpui's corner radii are
/// circular.
fn bar(color: Rgba, scale: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let height = BAR_HEIGHT * scale;
            let bar = Bounds {
                origin: point(
                    bounds.origin.x,
                    bounds.origin.y + px((BAR_HEIGHT - height) / 2.0),
                ),
                size: size(px(BAR_WIDTH), px(height)),
            };
            if let Some(path) = rounded_rect(bar, BAR_RADIUS, BAR_RADIUS * scale) {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(BAR_WIDTH))
    .h(px(BAR_HEIGHT))
}

/// `bounds` with elliptical corners (radii `rx`, `ry`), from cubic Béziers.
/// None for an empty rectangle.
fn rounded_rect(bounds: Bounds<Pixels>, rx: f32, ry: f32) -> Option<Path> {
    // The control point distance of a quarter ellipse.
    const K: f32 = 0.552_284_8;
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let rx = rx.min(width / 2.0);
    let ry = ry.min(height / 2.0);
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (right, bottom) = (left + width, top + height);
    let at = |x: f32, y: f32| point(px(x), px(y));
    let mut path = PathBuilder::fill();
    path.move_to(at(left + rx, top));
    path.line_to(at(right - rx, top));
    path.cubic_bezier_to(
        at(right, top + ry),
        at(right - rx + K * rx, top),
        at(right, top + ry - K * ry),
    );
    path.line_to(at(right, bottom - ry));
    path.cubic_bezier_to(
        at(right - rx, bottom),
        at(right, bottom - ry + K * ry),
        at(right - rx + K * rx, bottom),
    );
    path.line_to(at(left + rx, bottom));
    path.cubic_bezier_to(
        at(left, bottom - ry),
        at(left + rx - K * rx, bottom),
        at(left, bottom - ry + K * ry),
    );
    path.line_to(at(left, top + ry));
    path.cubic_bezier_to(
        at(left + rx, top),
        at(left, top + ry - K * ry),
        at(left + rx - K * rx, top),
    );
    path.close();
    path.build().ok()
}

fn main() {
    #[cfg(not(target_family = "wasm"))]
    two_reel::main(Logo);
    #[cfg(target_family = "wasm")]
    two_reel_web::run(Logo);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn blinks_twice_one_second_in() {
        let logo = Blink::new(0.92, 1.0, "ease-in-out");
        // 2% of the cycle per keyframe step: 0.12 s.
        let step = 0.02 * CYCLE;
        assert!(close(logo.bar_scale(0.0), 1.0));
        assert!(close(logo.bar_scale(1.0), 1.0));
        assert!(close(logo.bar_scale(1.0 + step), 0.08));
        assert!(close(logo.bar_scale(1.0 + 2.0 * step), 1.0));
        assert!(close(logo.bar_scale(1.0 + 3.0 * step), 0.08));
        assert!(close(logo.bar_scale(1.0 + 4.0 * step), 1.0));
        // Half way into the first close, eased: half closed.
        assert!(close(logo.bar_scale(1.0 + step / 2.0), 0.54));
        // Open for the rest of the cycle, and the end meets the start.
        assert!(close(logo.bar_scale(3.0), 1.0));
        assert!(close(logo.bar_scale(CYCLE), logo.bar_scale(0.0)));
    }

    #[test]
    fn settings_shape_the_blink() {
        // Shut at the first close, and faster: closed half as long after
        // the middle of the double blink.
        let shut = Blink::new(1.0, 2.0, "linear");
        let middle = BLINK_MIDDLE * CYCLE - PHASE;
        assert!(close(shut.bar_scale(middle - 0.02 * CYCLE / 2.0), 0.0));
        assert!(close(shut.bar_scale(middle), 1.0));
        // The page's blink is the default, at the blinks' keyframes and over
        // the cycle.
        let params = Params::new(Logo.params());
        let default = Blink::from_params(&params);
        let page = Blink::new(0.92, 1.0, "ease-in-out");
        let keyframes = (0..=4_u8).map(|k| 1.0 + f32::from(k) * 0.02 * CYCLE);
        let samples = (0..=60_u8).map(|step| f32::from(step) * CYCLE / 60.0);
        for t in keyframes.chain(samples) {
            assert!(close(default.bar_scale(t), page.bar_scale(t)), "{t}");
        }
    }

    #[test]
    fn settings_are_valid() {
        two_reel::params::validate(&Logo.params()).unwrap();
    }

    #[test]
    fn easings_differ() {
        let middle = 1.0 + 0.01 * CYCLE;
        let scales: Vec<f32> = EASINGS
            .iter()
            .map(|(name, _)| Blink::new(1.0, 1.0, name).bar_scale(middle + 0.03))
            .collect();
        assert!(
            scales.windows(2).all(|w| (w[0] - w[1]).abs() > 1e-3),
            "{scales:?}"
        );
    }
}
