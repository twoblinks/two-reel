//! A harness for animations made with gpui: a preview window to play and
//! seek through an animation, and a renderer that writes it to a video
//! file without a window (`render`, for scripts and CI).
//!
//! An animation implements [`Animation`]: a pure function from the time to
//! the element tree of that frame. Its binary calls [`main`], which parses
//! the command line (`preview`, `render`, `frame`; `--help`).
//!
//! On wasm only the common part builds ([`Animation`], [`Backdrop`], the
//! settings and the frame arithmetic), for the browser player
//! (two-reel-web). Easing and keyframes are two-reel-motion's.

pub mod backdrop;
#[cfg(not(target_family = "wasm"))]
mod cli;
#[cfg_attr(
    target_family = "wasm",
    expect(
        dead_code,
        reason = "the crop's drag and zoom are the preview's, native only"
    )
)]
pub mod crop;
#[cfg(not(target_family = "wasm"))]
mod export;
pub mod params;
#[cfg(not(target_family = "wasm"))]
mod preview;
#[cfg(not(target_family = "wasm"))]
mod render;
/// The look of the preview's controls, for other windows of a program
/// that uses the harness.
#[cfg(not(target_family = "wasm"))]
pub mod ui;

use std::borrow::Cow;

use gpui::{AnyElement, Pixels, Size, px, size};

pub use backdrop::Backdrop;
#[cfg(not(target_family = "wasm"))]
pub use cli::main;
pub use crop::Crop;
pub use params::{Param, Params, Value};

/// An animation: what each frame shows, as a function of the time and its
/// settings.
///
/// `frame` must depend on `t` and `params` alone (no clocks, no state that
/// changes between calls): the preview seeks to any time and the renderer
/// draws frames in order, without a window, and both must show the same
/// picture.
pub trait Animation: 'static {
    /// The title: the preview window's, and the default name of the video
    /// file (in lower case, spaces replaced by `-`).
    fn title(&self) -> &str;

    /// The length in seconds with these settings' values: a setting may
    /// change it (the holds of a scene's beats, two-reel-motion's `beats`).
    fn duration(&self, params: &Params) -> f32;

    /// The size of the canvas in logical pixels. The renderer scales it to
    /// the video's height (`render --height`), the preview shows it as is.
    fn canvas(&self) -> Size<Pixels> {
        size(px(1280.), px(720.))
    }

    /// Frames per second of the video, and the step of the preview's
    /// frame-by-frame keys.
    fn fps(&self) -> u32 {
        60
    }

    /// Whether the end meets the start, so that the video loops without a
    /// seam: then the last frame (the same picture as the first) is left
    /// out.
    fn looping(&self) -> bool {
        false
    }

    /// The backdrop the animation was designed for. `frame` draws on a
    /// transparent canvas: the preview shows this backdrop behind it (or
    /// another, `b`), the renderer fills it in unless asked for
    /// transparency (`--background`).
    fn backdrop(&self) -> Backdrop {
        Backdrop::Black
    }

    /// Fonts that `frame` uses, as TTF or OTF data; loaded before the first
    /// frame.
    fn fonts(&self) -> Vec<Cow<'static, [u8]>> {
        Vec::new()
    }

    /// The font families that `frame` names. After loading the fonts, a
    /// family that the text system does not know is reported: gpui would
    /// otherwise fall back to another font without a word.
    fn font_families(&self) -> Vec<&'static str> {
        Vec::new()
    }

    /// Settings the animation offers (colours, sizes, timing): controls in
    /// the preview's inspector, `--set id=value` on the command line. Their
    /// values come to `frame`.
    fn params(&self) -> Vec<Param> {
        Vec::new()
    }

    /// The frame at `t` seconds, from 0 to [`Animation::duration`], with
    /// the settings' values, on a transparent canvas that it fills.
    /// Seeking and rendering a still can request any time directly, so
    /// compute the frame without relying on a previous call.
    fn frame(&self, t: f32, params: &Params) -> AnyElement;
}

/// Loads the animation's fonts into `text_system` and checks that its
/// families are known; prints a warning for one that is not.
///
/// # Errors
///
/// When the text system takes none of the fonts.
pub fn load_fonts(animation: &dyn Animation, text_system: &gpui::TextSystem) -> anyhow::Result<()> {
    use anyhow::Context as _;
    let fonts = animation.fonts();
    if !fonts.is_empty() {
        text_system
            .add_fonts(fonts)
            .context("loading the animation's fonts")?;
    }
    let known = text_system.all_font_names();
    for family in animation.font_families() {
        if !known.iter().any(|name| name == family) {
            eprintln!(
                "warning: the text system knows no font family {family:?}: text falls back to another font"
            );
        }
    }
    Ok(())
}

/// The number of frames of `animation` with the settings `params`: one at
/// 0 and one per `1/fps` up to and including the end, without the end when
/// it loops.
#[must_use]
pub fn frame_count(animation: &dyn Animation, params: &Params) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::as_conversions,
        reason = "a duration in seconds times fps fits u32 for any real animation"
    )]
    let frames = (animation.duration(params) * fps_f32(animation)).round() as u32;
    if animation.looping() {
        frames.max(1)
    } else {
        frames + 1
    }
}

/// The time of frame `index` with the settings `params`.
#[expect(
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "frame indexes stay far below 2^24"
)]
#[must_use]
pub fn frame_time(animation: &dyn Animation, params: &Params, index: u32) -> f32 {
    (index as f32 / fps_f32(animation)).min(animation.duration(params))
}

#[expect(
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "frame rates are small integers"
)]
fn fps_f32(animation: &dyn Animation) -> f32 {
    animation.fps() as f32
}

/// An animation for tests: as long as its setting `length`.
#[cfg(test)]
pub(crate) struct Settable;

#[cfg(test)]
impl Animation for Settable {
    fn title(&self) -> &'static str {
        "settable"
    }
    fn duration(&self, params: &Params) -> f32 {
        params.number("length")
    }
    fn params(&self) -> Vec<Param> {
        vec![Param::number("length", "Length", 1.0, 0.5..=4.0)]
    }
    fn frame(&self, _t: f32, _params: &Params) -> AnyElement {
        gpui::IntoElement::into_any_element(gpui::div())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{IntoElement as _, div};

    struct Fixed(f32, bool);

    impl Animation for Fixed {
        fn title(&self) -> &'static str {
            "fixed"
        }
        fn duration(&self, _params: &Params) -> f32 {
            self.0
        }
        fn looping(&self) -> bool {
            self.1
        }
        fn frame(&self, _t: f32, _params: &Params) -> AnyElement {
            div().into_any_element()
        }
    }

    #[test]
    fn frames_include_both_ends() {
        let a = Fixed(2.0, false);
        let p = Params::new(Vec::new());
        assert_eq!(frame_count(&a, &p), 121);
        assert!(frame_time(&a, &p, 0).abs() < f32::EPSILON);
        assert!((frame_time(&a, &p, 120) - 2.0).abs() < 1e-6);
        assert!((frame_time(&a, &p, 500) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn frames_follow_a_setting_of_the_length() {
        let mut p = Params::new(Settable.params());
        assert_eq!(frame_count(&Settable, &p), 61);
        assert!((frame_time(&Settable, &p, 500) - 1.0).abs() < 1e-6);
        p.assign("length=2.5").unwrap();
        assert_eq!(frame_count(&Settable, &p), 151);
        assert!((frame_time(&Settable, &p, 120) - 2.0).abs() < 1e-6);
        assert!((frame_time(&Settable, &p, 500) - 2.5).abs() < 1e-6);
    }

    #[test]
    fn loops_leave_out_the_end() {
        assert_eq!(
            frame_count(&Fixed(2.0, true), &Params::new(Vec::new())),
            120
        );
    }
}
