//! Cropping: the part of the canvas a video or frame shows, and the aspect
//! ratios the preview offers for it.

use std::{fmt, str::FromStr};

use anyhow::{Context as _, ensure};
use gpui::{Pixels, Size};

/// A rectangle of the canvas in logical pixels: what the output shows. The
/// renderer scales it to the output's height, so a smaller crop zooms in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The smallest side of a crop, in logical pixels.
pub(crate) const MIN_SIDE: f32 = 16.0;

impl Crop {
    /// The whole canvas.
    #[must_use]
    pub fn full(canvas: Size<Pixels>) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: f32::from(canvas.width),
            height: f32::from(canvas.height),
        }
    }

    pub(crate) fn center(self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// The crop in whole logical pixels (as the fields and `--crop` show
    /// it), moved and shrunk to lie inside the canvas, at least `MIN_SIDE`
    /// on each side. Moving keeps the size where it fits.
    pub(crate) fn clamped(self, canvas: Size<Pixels>) -> Self {
        let (cw, ch) = (f32::from(canvas.width), f32::from(canvas.height));
        let width = self.width.round().clamp(MIN_SIDE.min(cw), cw);
        let height = self.height.round().clamp(MIN_SIDE.min(ch), ch);
        Self {
            x: self.x.round().clamp(0.0, (cw - width).max(0.0)),
            y: self.y.round().clamp(0.0, (ch - height).max(0.0)),
            width,
            height,
        }
    }

    /// A crop of `ratio` (width / height) about the centre of this one: as
    /// wide or as high as this one, the other side shrunk to the ratio,
    /// then fitted into the canvas.
    pub(crate) fn with_ratio(self, ratio: f32, canvas: Size<Pixels>) -> Self {
        let (cx, cy) = self.center();
        let (mut width, mut height) = (self.width, self.width / ratio);
        if height > self.height {
            height = self.height;
            width = height * ratio;
        }
        let (cw, ch) = (f32::from(canvas.width), f32::from(canvas.height));
        let fit = (cw / width).min(ch / height).min(1.0);
        width *= fit;
        height *= fit;
        Self {
            x: cx - width / 2.0,
            y: cy - height / 2.0,
            width,
            height,
        }
        .clamped(canvas)
    }

    /// The crop at `zoom` (1: the largest crop of this ratio that fits the
    /// canvas, 2: half its width and height), about this crop's centre.
    pub(crate) fn zoomed(self, zoom: f32, canvas: Size<Pixels>) -> Self {
        let ratio = self.width / self.height;
        let largest = Self::full(canvas).with_ratio(ratio, canvas);
        let (width, height) = (largest.width / zoom, largest.height / zoom);
        let (cx, cy) = self.center();
        Self {
            x: cx - width / 2.0,
            y: cy - height / 2.0,
            width,
            height,
        }
        .clamped(canvas)
    }

    /// The zoom of this crop: the largest crop of its ratio over its width.
    pub(crate) fn zoom(self, canvas: Size<Pixels>) -> f32 {
        let largest = Self::full(canvas).with_ratio(self.width / self.height, canvas);
        largest.width / self.width
    }

    /// Checks that the crop lies inside the canvas.
    pub(crate) fn check(self, canvas: Size<Pixels>) -> anyhow::Result<()> {
        let (cw, ch) = (f32::from(canvas.width), f32::from(canvas.height));
        ensure!(
            self.width > 0.0 && self.height > 0.0,
            "the crop {self} is empty"
        );
        ensure!(
            self.x >= 0.0
                && self.y >= 0.0
                && self.x + self.width <= cw + 0.01
                && self.y + self.height <= ch + 0.01,
            "the crop {self} is not inside the canvas (0,0,{cw},{ch})"
        );
        Ok(())
    }
}

impl fmt::Display for Crop {
    /// `x,y,width,height`, the form `--crop` takes, with at most two
    /// decimals.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = |v: f32| {
            let s = format!("{v:.2}");
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        };
        write!(
            f,
            "{},{},{},{}",
            n(self.x),
            n(self.y),
            n(self.width),
            n(self.height)
        )
    }
}

impl FromStr for Crop {
    type Err = anyhow::Error;

    /// `x,y,width,height` in logical pixels of the canvas.
    fn from_str(s: &str) -> anyhow::Result<Self> {
        let parts: Vec<f32> = s
            .split(',')
            .map(|p| p.trim().parse::<f32>())
            .collect::<Result<_, _>>()
            .with_context(|| format!("not a crop: {s:?} (x,y,width,height)"))?;
        let [x, y, width, height] = parts[..] else {
            anyhow::bail!("not a crop: {s:?} (x,y,width,height: four numbers)");
        };
        ensure!(
            [x, y, width, height].iter().all(|v| v.is_finite()),
            "not a crop: {s:?}"
        );
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }
}

/// What a drag on the crop holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grip {
    /// The inside: moves the crop.
    Move,
    /// A handle: moves the named edges.
    Resize {
        left: bool,
        right: bool,
        top: bool,
        bottom: bool,
    },
    /// Outside the crop: draws a new one from where the drag started.
    New,
}

/// Where a side of a resized crop stays put.
#[derive(Clone, Copy)]
enum Anchor {
    /// The start (left or top) edge, here.
    Start(f32),
    /// The end (right or bottom) edge, here.
    End(f32),
    /// The centre, here.
    Center(f32),
}

impl Anchor {
    /// The longest side that fits between the anchor and the canvas's edges.
    fn room(self, length: f32) -> f32 {
        match self {
            Self::Start(a) => length - a,
            Self::End(a) => a,
            Self::Center(a) => 2.0 * a.min(length - a),
        }
    }

    /// The start of a side of `size` at this anchor.
    fn place(self, size: f32) -> f32 {
        match self {
            Self::Start(a) => a,
            Self::End(a) => a - size,
            Self::Center(a) => a - size / 2.0,
        }
    }
}

/// A crop of `width` x `height` at the anchors, shrunk (keeping its ratio)
/// to fit the canvas, at least `MIN_SIDE` on its shorter side.
fn anchored(width: f32, height: f32, ax: Anchor, ay: Anchor, canvas: Size<Pixels>) -> Crop {
    let (cw, ch) = (f32::from(canvas.width), f32::from(canvas.height));
    let fit = (ax.room(cw) / width).min(ay.room(ch) / height).min(1.0);
    let grow = (MIN_SIDE / width.min(height)).max(1.0);
    let k = fit.max(0.0) * grow;
    let (width, height) = (width * k, height * k);
    Crop {
        x: ax.place(width),
        y: ay.place(height),
        width,
        height,
    }
    .clamped(canvas)
}

/// The crop after dragging `grip` of `start` from `from` to `to` (canvas
/// coordinates), keeping `ratio` (width / height) if there is one, inside
/// the canvas.
pub(crate) fn drag(
    start: Crop,
    grip: Grip,
    from: (f32, f32),
    to: (f32, f32),
    ratio: Option<f32>,
    canvas: Size<Pixels>,
) -> Crop {
    let (cw, ch) = (f32::from(canvas.width), f32::from(canvas.height));
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    match grip {
        Grip::Move => Crop {
            x: start.x + dx,
            y: start.y + dy,
            ..start
        }
        .clamped(canvas),
        Grip::New => {
            let (fx, fy) = (from.0.clamp(0.0, cw), from.1.clamp(0.0, ch));
            let mut width = dx.abs().max(MIN_SIDE);
            let mut height = dy.abs().max(MIN_SIDE);
            if let Some(ratio) = ratio {
                if width / height > ratio {
                    height = width / ratio;
                } else {
                    width = height * ratio;
                }
            }
            let ax = if dx < 0.0 {
                Anchor::End(fx)
            } else {
                Anchor::Start(fx)
            };
            let ay = if dy < 0.0 {
                Anchor::End(fy)
            } else {
                Anchor::Start(fy)
            };
            anchored(width, height, ax, ay, canvas)
        }
        Grip::Resize {
            left,
            right,
            top,
            bottom,
        } => {
            let (mut l, mut r) = (start.x, start.x + start.width);
            let (mut t, mut b) = (start.y, start.y + start.height);
            if left {
                l = (l + dx).clamp(0.0, r - MIN_SIDE);
            }
            if right {
                r = (r + dx).clamp(l + MIN_SIDE, cw);
            }
            if top {
                t = (t + dy).clamp(0.0, b - MIN_SIDE);
            }
            if bottom {
                b = (b + dy).clamp(t + MIN_SIDE, ch);
            }
            let Some(ratio) = ratio else {
                return Crop {
                    x: l,
                    y: t,
                    width: r - l,
                    height: b - t,
                }
                .clamped(canvas);
            };
            // A corner follows the axis the pointer moved further along (a
            // vertical move counts `ratio` times), so that a straight
            // vertical pull resizes too. (With a locked ratio the preview
            // offers only the corners; an edge alone still works here, from
            // that edge's side.)
            let by_width = (r - l, (r - l) / ratio);
            let by_height = ((b - t) * ratio, b - t);
            let (width, height) = match (left || right, top || bottom) {
                (true, true) if dx.abs() >= dy.abs() * ratio => by_width,
                (true, false) => by_width,
                _ => by_height,
            };
            let ax = if left {
                Anchor::End(r)
            } else if right {
                Anchor::Start(l)
            } else {
                Anchor::Center(start.center().0)
            };
            let ay = if top {
                Anchor::End(b)
            } else if bottom {
                Anchor::Start(t)
            } else {
                Anchor::Center(start.center().1)
            };
            anchored(width, height, ax, ay, canvas)
        }
    }
}

/// The aspect ratios the preview offers for a crop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Aspect {
    /// Any ratio.
    Free,
    /// The canvas's.
    Canvas,
    /// Width to height.
    Ratio(u16, u16),
}

impl Aspect {
    pub(crate) const ALL: [Self; 7] = [
        Self::Free,
        Self::Canvas,
        Self::Ratio(16, 9),
        Self::Ratio(4, 3),
        Self::Ratio(1, 1),
        Self::Ratio(4, 5),
        Self::Ratio(9, 16),
    ];

    /// Width over height, or none for `Free`.
    pub(crate) fn ratio(self, canvas: Size<Pixels>) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Canvas => Some(f32::from(canvas.width) / f32::from(canvas.height)),
            Self::Ratio(w, h) => Some(f32::from(w) / f32::from(h)),
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Free => "Free".to_owned(),
            Self::Canvas => "Canvas".to_owned(),
            Self::Ratio(w, h) => format!("{w}:{h}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{px, size};

    fn canvas() -> Size<Pixels> {
        size(px(1280.), px(720.))
    }

    fn close(a: Crop, b: Crop) -> bool {
        [
            (a.x, b.x),
            (a.y, b.y),
            (a.width, b.width),
            (a.height, b.height),
        ]
        .iter()
        .all(|(p, q)| (p - q).abs() < 0.01)
    }

    #[test]
    fn parses_and_prints() {
        let crop: Crop = "10, 20.5,300,200".parse().unwrap();
        assert_eq!(crop.to_string(), "10,20.5,300,200");
        assert!("1,2,3".parse::<Crop>().is_err());
        assert!("a,b,c,d".parse::<Crop>().is_err());
    }

    #[test]
    fn check_rejects_outside() {
        assert!(Crop::full(canvas()).check(canvas()).is_ok());
        let outside: Crop = "1000,0,400,100".parse().unwrap();
        assert!(outside.check(canvas()).is_err());
    }

    #[test]
    fn clamps_into_the_canvas() {
        let crop: Crop = "-50,600,400,300".parse().unwrap();
        let clamped = crop.clamped(canvas());
        assert!(close(clamped, "0,420,400,300".parse().unwrap()));
    }

    #[test]
    fn ratio_shrinks_about_the_centre() {
        let square = Crop::full(canvas()).with_ratio(1.0, canvas());
        assert!(close(square, "280,0,720,720".parse().unwrap()));
    }

    #[test]
    fn zoom_round_trips() {
        let crop = Crop::full(canvas()).zoomed(2.0, canvas());
        assert!(close(crop, "320,180,640,360".parse().unwrap()));
        assert!((crop.zoom(canvas()) - 2.0).abs() < 1e-4);
    }

    #[test]
    fn drag_moves_inside_the_canvas() {
        let start: Crop = "100,100,200,100".parse().unwrap();
        let moved = drag(
            start,
            Grip::Move,
            (0.0, 0.0),
            (5000.0, -50.0),
            None,
            canvas(),
        );
        assert!(close(moved, "1080,50,200,100".parse().unwrap()));
    }

    #[test]
    fn drag_resizes_freely_and_with_a_ratio() {
        let start: Crop = "100,100,200,100".parse().unwrap();
        let corner = Grip::Resize {
            left: false,
            right: true,
            top: false,
            bottom: true,
        };
        let down = drag(start, corner, (0.0, 0.0), (0.0, 50.0), Some(2.0), canvas());
        assert!(close(down, "100,100,300,150".parse().unwrap()), "{down:?}");
        let up = drag(start, corner, (0.0, 0.0), (0.0, -50.0), Some(2.0), canvas());
        assert!(close(up, "100,100,100,50".parse().unwrap()), "{up:?}");
        let free = drag(start, corner, (0.0, 0.0), (100.0, 10.0), None, canvas());
        assert!(close(free, "100,100,300,110".parse().unwrap()));
        let locked = drag(
            start,
            corner,
            (0.0, 0.0),
            (100.0, 10.0),
            Some(2.0),
            canvas(),
        );
        assert!(close(locked, "100,100,300,150".parse().unwrap()));
        // Dragging past the canvas keeps the ratio and the anchor.
        let big = drag(
            start,
            corner,
            (0.0, 0.0),
            (5000.0, 0.0),
            Some(2.0),
            canvas(),
        );
        assert!(close(big, "100,100,1180,590".parse().unwrap()));
    }

    #[test]
    fn drag_draws_a_new_crop_in_any_direction() {
        let start = Crop::full(canvas());
        let new = drag(
            start,
            Grip::New,
            (500.0, 400.0),
            (300.0, 300.0),
            Some(1.0),
            canvas(),
        );
        assert!(close(new, "300,200,200,200".parse().unwrap()));
    }
}
