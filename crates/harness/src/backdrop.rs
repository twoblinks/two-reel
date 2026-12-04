//! What is behind an animation: animations draw on a transparent canvas and
//! name the backdrop they were designed for; the preview shows any backdrop,
//! the renderer either fills one in or keeps the transparency.

use std::{fmt, str::FromStr};

use anyhow::{bail, ensure};
use gpui::{AnyElement, Bounds, Pixels, Rgba, canvas, div, fill, point, prelude::*, px, rgb, size};

/// A backdrop behind the animation's canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Backdrop {
    Black,
    White,
    /// One colour.
    Color(Rgba),
    /// Light and dark grey squares, where transparency shows.
    Checkerboard,
}

/// The side of a checkerboard square, in logical pixels.
const CHECKER: f32 = 16.0;

impl Backdrop {
    /// The backdrop as an element filling its parent.
    #[must_use]
    pub fn element(self) -> AnyElement {
        self.element_with_squares(CHECKER)
    }

    /// The backdrop filling its parent, a checkerboard in squares of
    /// `square` logical pixels (a small swatch needs small ones).
    pub(crate) fn element_with_squares(self, square: f32) -> AnyElement {
        match self.color() {
            Some(color) => div().size_full().bg(color).into_any_element(),
            None => canvas(
                |_, _, _| {},
                move |bounds, (), window, _| checkerboard(bounds, square, window),
            )
            .size_full()
            .into_any_element(),
        }
    }

    /// The colour of a solid backdrop.
    #[must_use]
    pub fn color(self) -> Option<Rgba> {
        match self {
            Self::Black => Some(rgb(0x0000_0000)),
            Self::White => Some(rgb(0x00ff_ffff)),
            Self::Color(color) => Some(color),
            Self::Checkerboard => None,
        }
    }
}

fn checkerboard(bounds: Bounds<Pixels>, square: f32, window: &mut gpui::Window) {
    let (light, dark) = (rgb(0x00cc_cccc), rgb(0x0099_9999));
    window.paint_quad(fill(bounds, light));
    let columns = squares(f32::from(bounds.size.width), square);
    let rows = squares(f32::from(bounds.size.height), square);
    for row in 0..rows {
        for column in 0..columns {
            if (row + column) % 2 == 1 {
                let origin = point(
                    bounds.origin.x + px(f32::from(column) * square),
                    bounds.origin.y + px(f32::from(row) * square),
                );
                window.paint_quad(fill(
                    Bounds::new(origin, size(px(square), px(square))),
                    dark,
                ));
            }
        }
    }
}

/// How many checkerboard squares of `square` cover `length`.
fn squares(length: f32, square: f32) -> u16 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::as_conversions,
        reason = "canvas sizes are positive and far below 2^16 squares"
    )]
    let count = (length / square).ceil().max(0.0) as u16;
    count
}

impl fmt::Display for Backdrop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Black => f.write_str("black"),
            Self::White => f.write_str("white"),
            Self::Checkerboard => f.write_str("checkerboard"),
            Self::Color(c) => write!(f, "#{:06x}", rgb_value(*c)),
        }
    }
}

/// `c` as 0xrrggbb.
fn rgb_value(c: Rgba) -> u32 {
    let channel = |v: f32| -> u32 {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::as_conversions,
            reason = "a channel in 0..=1 times 255 fits u32"
        )]
        let byte = (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        byte
    };
    channel(c.r) << 16 | channel(c.g) << 8 | channel(c.b)
}

impl FromStr for Backdrop {
    type Err = anyhow::Error;

    /// `black`, `white`, `checkerboard` or a colour `#rrggbb`.
    fn from_str(s: &str) -> anyhow::Result<Self> {
        match s {
            "black" => Ok(Self::Black),
            "white" => Ok(Self::White),
            "checkerboard" => Ok(Self::Checkerboard),
            _ => {
                let Some(hex) = s.strip_prefix('#') else {
                    bail!("not a backdrop: {s:?} (black, white, checkerboard or #rrggbb)");
                };
                ensure!(
                    hex.len() == 6,
                    "not a colour: {s:?} (#rrggbb, six hex digits)"
                );
                let value = u32::from_str_radix(hex, 16)
                    .map_err(|_| anyhow::anyhow!("not a colour: {s:?} (#rrggbb)"))?;
                Ok(Self::Color(rgb(value)))
            }
        }
    }
}

/// The background of rendered frames: the animation's backdrop, another
/// one, or none (transparent pixels).
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Background {
    Preferred,
    Transparent,
    Backdrop(Backdrop),
}

#[cfg(not(target_family = "wasm"))]
impl FromStr for Background {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> anyhow::Result<Self> {
        match s {
            "preferred" => Ok(Self::Preferred),
            "transparent" => Ok(Self::Transparent),
            _ => Ok(Self::Backdrop(s.parse()?)),
        }
    }
}

/// The straight-alpha pixels behind two renders of the same frame, one on
/// black and one on white: a difference matte. gpui blends premultiplied
/// colour over the target in the target's encoding, so over black a pixel is
/// its premultiplied colour, and white minus black is `1 - alpha`.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn unmatte(on_black: &[u8], on_white: &[u8]) -> Vec<u8> {
    on_black
        .as_chunks::<4>()
        .0
        .iter()
        .zip(on_white.as_chunks::<4>().0)
        .flat_map(|(b, w)| {
            // The mean over the channels: they agree up to rounding.
            let coverage: u16 = (0..3)
                .map(|i| 255 - u16::from(w[i].saturating_sub(b[i])))
                .sum::<u16>();
            let alpha = u8::try_from((coverage + 1) / 3).unwrap_or(u8::MAX);
            let straight = |c: u8| -> u8 {
                if alpha == 0 {
                    0
                } else {
                    let value = (u16::from(c) * 255 + u16::from(alpha) / 2) / u16::from(alpha);
                    u8::try_from(value).unwrap_or(u8::MAX)
                }
            };
            [straight(b[0]), straight(b[1]), straight(b[2]), alpha]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints() {
        for s in ["black", "white", "checkerboard", "#fafafa"] {
            assert_eq!(s.parse::<Backdrop>().unwrap().to_string(), s);
        }
        assert!("#fff".parse::<Backdrop>().is_err());
        assert!("blue".parse::<Backdrop>().is_err());
        assert_eq!(
            "transparent".parse::<Background>().unwrap(),
            Background::Transparent
        );
    }

    #[test]
    fn unmatte_recovers_alpha() {
        // Opaque red, nothing, and black at half coverage.
        let black = [255, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let white = [255, 0, 0, 255, 255, 255, 255, 255, 128, 128, 128, 255];
        let out = unmatte(&black, &white);
        assert_eq!(&out[0..4], &[255, 0, 0, 255]);
        assert_eq!(out[7], 0);
        assert_eq!(&out[8..12], &[0, 0, 0, 127]);
    }

    #[test]
    fn unmatte_unpremultiplies() {
        // White at half coverage: 128 over black, 255 over white.
        let out = unmatte(&[128, 128, 128, 255], &[255, 255, 255, 255]);
        assert_eq!(out[3], 128);
        assert_eq!(out[0], 255);
    }
}
