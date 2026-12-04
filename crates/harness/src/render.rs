//! Rendering without a window: gpui's headless app with the platform's GPU
//! renderer (Metal on macOS, wgpu on Linux) draws each frame into a
//! texture and reads it back; ffmpeg encodes the frames.

use std::{
    io::{IsTerminal as _, Write as _},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::Arc,
};

use anyhow::{Context as _, bail, ensure};
use gpui::{
    AnyElement, AppContext as _, Context, HeadlessAppContext, IntoElement, Render, Window,
    WindowHandle, div, prelude::*, px, size,
};

use crate::{
    Animation, Backdrop, Crop, Params,
    backdrop::{Background, unmatte},
    cli::{Codec, FrameArgs, RenderArgs, dated_name, file_stem},
    frame_count, frame_time,
};

/// The view that shows one frame of the animation at the canvas's size.
pub(crate) struct Stage {
    pub(crate) animation: Rc<dyn Animation>,
    pub(crate) t: f32,
    pub(crate) backdrop: Backdrop,
    pub(crate) crop: Crop,
    pub(crate) params: Params,
}

impl Render for Stage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        stage(
            self.animation.as_ref(),
            self.t,
            self.backdrop,
            self.crop,
            &self.params,
        )
    }
}

/// The frame at `t` with `params` over `backdrop`, cropped: the backdrop fills the
/// parent, the frame is the canvas's size, placed so that the crop's top
/// left is at the parent's, and clipped to the parent.
pub(crate) fn stage(
    animation: &dyn Animation,
    t: f32,
    backdrop: Backdrop,
    crop: Crop,
    params: &Params,
) -> AnyElement {
    let canvas = animation.canvas();
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(backdrop.element()),
        )
        .child(
            div()
                .absolute()
                .top(px(-crop.y))
                .left(px(-crop.x))
                .w(canvas.width)
                .h(canvas.height)
                .overflow_hidden()
                .child(animation.frame(t, params)),
        )
        .into_any_element()
}

/// A headless app with one window that shows the crop of the animation's
/// canvas at a scale factor that makes it `height` device pixels high.
struct Renderer {
    cx: HeadlessAppContext,
    preferred: Backdrop,
    window: WindowHandle<Stage>,
    width: u32,
    height: u32,
}

impl Renderer {
    fn new(
        animation: Rc<dyn Animation>,
        height: u32,
        crop: Option<Crop>,
        params: Params,
    ) -> anyhow::Result<Self> {
        ensure!(height > 0, "the height must be positive");
        let canvas = animation.canvas();
        ensure!(
            f32::from(canvas.width) > 0.0 && f32::from(canvas.height) > 0.0,
            "the canvas is empty"
        );
        let crop = crop.unwrap_or_else(|| Crop::full(canvas));
        crop.check(canvas)?;
        let (canvas_width, canvas_height) = (crop.width, crop.height);
        // Video encoders want even sizes (4:2:0 chroma subsampling); the
        // scale follows the rounded height, and the window is the rounded
        // size, which the backdrop fills (`stage`).
        let height = round_even(u32_to_f32(height));
        let scale = u32_to_f32(height) / canvas_height;
        let width = even_width(canvas_width, canvas_height, height);

        let preferred = animation.backdrop();
        let platform = gpui_platform::current_platform(true);
        let mut cx =
            HeadlessAppContext::with_platform(platform.text_system(), Arc::new(()), || {
                gpui_platform::current_headless_renderer()
            });
        cx.update(|cx| crate::load_fonts(animation.as_ref(), cx.text_system()))?;
        let window = cx.open_window(
            size(
                px(u32_to_f32(width) / scale),
                px(u32_to_f32(height) / scale),
            ),
            |_, cx| {
                cx.new(|_| Stage {
                    animation,
                    t: 0.0,
                    backdrop: Backdrop::Black,
                    crop,
                    params,
                })
            },
        )?;
        cx.simulate_window_scale_factor_change(window.into(), scale);
        cx.run_until_parked();
        Ok(Self {
            cx,
            preferred,
            window,
            width,
            height,
        })
    }

    /// The frame at `t` on `background`, as RGBA pixels with straight alpha,
    /// `width` x `height`. Transparent: drawn on black and on white, and the
    /// alpha taken from the difference (`unmatte`).
    fn frame(&mut self, t: f32, background: Background) -> anyhow::Result<image::RgbaImage> {
        let backdrop = match background {
            Background::Preferred => self.preferred,
            Background::Backdrop(backdrop) => backdrop,
            Background::Transparent => {
                let on_black = self.draw(t, Backdrop::Black)?;
                let on_white = self.draw(t, Backdrop::White)?;
                let pixels = unmatte(on_black.as_raw(), on_white.as_raw());
                return image::RgbaImage::from_raw(self.width, self.height, pixels)
                    .context("the matte has the wrong size");
            }
        };
        self.draw(t, backdrop)
    }

    /// The frame at `t` over `backdrop`, opaque.
    fn draw(&mut self, t: f32, backdrop: Backdrop) -> anyhow::Result<image::RgbaImage> {
        let window = self.window;
        let image = self
            .cx
            .update_window(window.into(), |root, window_cx, cx| {
                let stage = root
                    .downcast::<Stage>()
                    .map_err(|_| anyhow::anyhow!("the window's root is not the stage"))?;
                stage.update(cx, |stage, _| {
                    stage.t = t;
                    stage.backdrop = backdrop;
                });
                window_cx.refresh();
                window_cx.draw(cx).clear(cx);
                window_cx.render_to_image()
            })
            .context("drawing the frame")??;
        let (w, h) = image.dimensions();
        ensure!(
            (w, h) == (self.width, self.height),
            "the renderer drew {w} x {h} pixels, not {} x {}",
            self.width,
            self.height
        );
        Ok(image)
    }
}

/// `render`: every frame, into ffmpeg or PNG files.
pub(crate) fn video(animation: impl Animation, args: &RenderArgs) -> anyhow::Result<()> {
    let fps = args.fps.unwrap_or_else(|| animation.fps());
    ensure!(fps > 0, "the frame rate must be positive");
    let animation: Rc<dyn Animation> = Rc::new(Retimed {
        inner: animation,
        fps,
    });
    ensure!(
        args.crf.is_none() || args.codec != Codec::Prores,
        "--crf does not apply to --codec prores (its quality is the profile's)"
    );
    let transparent = args.background == Background::Transparent;
    ensure!(
        !transparent || args.png_dir.is_some() || args.codec == Codec::Prores,
        "--background transparent needs --codec prores (ProRes 4444 with alpha) or --png-dir: \
         {:?} has no alpha",
        args.codec
    );
    let params = Params::with_assignments(animation.params(), &args.set)?;
    let frames = frame_count(animation.as_ref(), &params);
    let time = |index| frame_time(animation.as_ref(), &params, index);
    let mut renderer = Renderer::new(animation.clone(), args.height, args.crop, params.clone())?;
    let progress = Progress::new(frames.saturating_mul(args.repeat));

    if let Some(dir) = &args.png_dir {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        for (n, index) in frame_indexes(frames, args.repeat).enumerate() {
            let image = renderer.frame(time(index), args.background)?;
            let path = dir.join(format!("frame-{n:06}.png"));
            image
                .save(&path)
                .with_context(|| format!("writing {}", path.display()))?;
            progress.frame(n)?;
        }
        progress.done(dir);
        return Ok(());
    }

    let output = args.output.clone().unwrap_or_else(|| {
        PathBuf::from(dated_name(
            &file_stem(animation.as_ref()),
            &format!(".{}", extension(args.codec)),
        ))
    });
    let mut ffmpeg = Ffmpeg::start(&output, renderer.width, renderer.height, fps, args)?;
    for (n, index) in frame_indexes(frames, args.repeat).enumerate() {
        let image = renderer.frame(time(index), args.background)?;
        ffmpeg.write(image.as_raw())?;
        progress.frame(n)?;
    }
    ffmpeg.finish()?;
    progress.done(&output);
    Ok(())
}

/// `frame`: one frame as a PNG file.
pub(crate) fn frame(animation: impl Animation, args: &FrameArgs) -> anyhow::Result<()> {
    let params = Params::with_assignments(animation.params(), &args.set)?;
    let duration = animation.duration(&params);
    ensure!(
        (0.0..=duration).contains(&args.at),
        "--at {} is outside the animation (0 to {duration} s)",
        args.at,
    );
    let animation: Rc<dyn Animation> = Rc::new(animation);
    let mut renderer = Renderer::new(animation.clone(), args.height, args.crop, params)?;
    let image = renderer.frame(args.at, args.background)?;
    let output = args.output.clone().unwrap_or_else(|| {
        PathBuf::from(dated_name(
            &format!("{}-{}s", file_stem(animation.as_ref()), args.at),
            ".png",
        ))
    });
    image
        .save(&output)
        .with_context(|| format!("writing {}", output.display()))?;
    eprintln!("wrote {}", output.display());
    Ok(())
}

/// The animation at another frame rate (`render --fps`).
struct Retimed<A: Animation> {
    inner: A,
    fps: u32,
}

impl<A: Animation> Animation for Retimed<A> {
    fn title(&self) -> &str {
        self.inner.title()
    }
    fn duration(&self, params: &Params) -> f32 {
        self.inner.duration(params)
    }
    fn canvas(&self) -> gpui::Size<gpui::Pixels> {
        self.inner.canvas()
    }
    fn fps(&self) -> u32 {
        self.fps
    }
    fn looping(&self) -> bool {
        self.inner.looping()
    }
    fn backdrop(&self) -> Backdrop {
        self.inner.backdrop()
    }
    fn fonts(&self) -> Vec<std::borrow::Cow<'static, [u8]>> {
        self.inner.fonts()
    }
    fn font_families(&self) -> Vec<&'static str> {
        self.inner.font_families()
    }
    fn params(&self) -> Vec<crate::Param> {
        self.inner.params()
    }
    fn frame(&self, t: f32, params: &Params) -> AnyElement {
        self.inner.frame(t, params)
    }
}

/// The frame indexes of `repeat` plays of `frames` frames.
fn frame_indexes(frames: u32, repeat: u32) -> impl Iterator<Item = u32> {
    (0..repeat).flat_map(move |_| 0..frames)
}

fn extension(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 | Codec::H265 | Codec::Av1 => "mp4",
        Codec::Prores => "mov",
    }
}

/// ffmpeg reading raw RGBA frames from its standard input. It writes to
/// `<output>.partial.<ext>`, renamed to `output` once it succeeded: a render
/// that fails leaves no short video under the name, nor replaces an earlier
/// one. Dropped without `finish`, it stops ffmpeg and removes the file.
struct Ffmpeg {
    child: Child,
    partial: PathBuf,
    output: PathBuf,
    finished: bool,
}

impl Drop for Ffmpeg {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_file(&self.partial);
        }
    }
}

/// `dir/name.ext` as `dir/name.partial.ext`: ffmpeg picks the container by
/// the extension.
pub(crate) fn partial_path(output: &Path) -> PathBuf {
    let stem = output.file_stem().unwrap_or_default().to_string_lossy();
    let name = match output.extension() {
        Some(ext) => format!("{stem}.partial.{}", ext.to_string_lossy()),
        None => format!("{stem}.partial"),
    };
    output.with_file_name(name)
}

impl Ffmpeg {
    fn start(
        output: &Path,
        width: u32,
        height: u32,
        fps: u32,
        args: &RenderArgs,
    ) -> anyhow::Result<Self> {
        let mut command = Command::new("ffmpeg");
        command.args(["-hide_banner", "-loglevel", "error", "-y"]);
        // The input: sRGB pixels, full range.
        command
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
            .arg(format!("{width}x{height}"))
            .arg("-r")
            .arg(fps.to_string())
            .args(["-i", "-"]);
        command.args(codec_args(
            args.codec,
            args.crf,
            args.background == Background::Transparent,
        ));
        // Tag the colours as BT.709 (HD and UHD video), which players and
        // YouTube assume for untagged video anyway.
        command.args([
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
        ]);
        if output.extension().is_none() {
            command.args([
                "-f",
                if args.codec == Codec::Prores {
                    "mov"
                } else {
                    "mp4"
                },
            ]);
        }
        let partial = partial_path(output);
        command.arg(&partial);
        let child = command
            .stdin(Stdio::piped())
            .spawn()
            .context("starting ffmpeg (is it on PATH?)")?;
        Ok(Self {
            child,
            partial,
            output: output.to_owned(),
            finished: false,
        })
    }

    fn write(&mut self, rgba: &[u8]) -> anyhow::Result<()> {
        let stdin = self.child.stdin.as_mut().context("ffmpeg's input")?;
        stdin
            .write_all(rgba)
            .context("writing a frame to ffmpeg (it stopped, see its message above)")
    }

    fn finish(mut self) -> anyhow::Result<()> {
        drop(self.child.stdin.take());
        let status = self.child.wait().context("waiting for ffmpeg")?;
        if !status.success() {
            bail!("ffmpeg failed writing {} ({status})", self.output.display());
        }
        std::fs::rename(&self.partial, &self.output).with_context(|| {
            format!(
                "renaming {} to {}",
                self.partial.display(),
                self.output.display()
            )
        })?;
        self.finished = true;
        Ok(())
    }
}

/// ffmpeg's arguments for the encoder, from the RGBA input: the conversion
/// to BT.709 YUV, then the codec. `alpha`: keep the alpha channel
/// (`ProRes` 4444).
fn codec_args(codec: Codec, crf: Option<u8>, alpha: bool) -> Vec<String> {
    let (pix_fmt, encoder): (&str, &[&str]) = match codec {
        Codec::H264 => (
            "yuv420p",
            &[
                "-c:v",
                "libx264",
                "-preset",
                "slow",
                "-tune",
                "animation",
                "-movflags",
                "+faststart",
            ],
        ),
        Codec::H265 => (
            "yuv420p10le",
            &[
                "-c:v",
                "libx265",
                "-preset",
                "slow",
                "-tag:v",
                "hvc1",
                "-x265-params",
                "log-level=error",
                "-movflags",
                "+faststart",
            ],
        ),
        Codec::Av1 => (
            "yuv420p10le",
            &[
                "-c:v",
                "libsvtav1",
                "-preset",
                "4",
                "-movflags",
                "+faststart",
            ],
        ),
        Codec::Prores if alpha => (
            "yuva444p10le",
            &[
                "-c:v",
                "prores_ks",
                "-profile:v",
                "4",
                "-alpha_bits",
                "16",
                "-vendor",
                "apl0",
            ],
        ),
        Codec::Prores => (
            "yuv422p10le",
            &["-c:v", "prores_ks", "-profile:v", "3", "-vendor", "apl0"],
        ),
    };
    let mut args = vec![
        "-vf".to_owned(),
        format!("scale=out_color_matrix=bt709:out_range=tv,format={pix_fmt}"),
    ];
    args.extend(encoder.iter().map(|&a| a.to_owned()));
    let crf = match codec {
        Codec::H264 => Some(crf.unwrap_or(16)),
        Codec::H265 => Some(crf.unwrap_or(18)),
        Codec::Av1 => Some(crf.unwrap_or(22)),
        Codec::Prores => None,
    };
    if let Some(crf) = crf {
        args.extend(["-crf".to_owned(), crf.to_string()]);
    }
    args
}

/// Set to `lines` (the preview's export does): progress as a line per
/// frame on standard error, `progress <done> <frames>`.
pub(crate) const PROGRESS_ENV: &str = "TWO_REEL_PROGRESS";

/// Progress on standard error: one updated line on a terminal, nothing
/// else (or lines, `PROGRESS_ENV`).
struct Progress {
    frames: u32,
    terminal: bool,
    lines: bool,
}

impl Progress {
    fn new(frames: u32) -> Self {
        Self {
            frames,
            terminal: std::io::stderr().is_terminal(),
            lines: std::env::var(PROGRESS_ENV).is_ok_and(|v| v == "lines"),
        }
    }

    /// Fails in `lines` mode when the reader is gone: the preview that
    /// started the export closed, so the export stops (and its unfinished
    /// file goes, `Ffmpeg`'s drop).
    fn frame(&self, index: usize) -> anyhow::Result<()> {
        if self.lines {
            writeln!(std::io::stderr(), "progress {} {}", index + 1, self.frames)
                .context("reporting progress: the preview that started this export is gone")?;
        } else if self.terminal {
            eprint!("\rframe {}/{}", index + 1, self.frames);
        }
        Ok(())
    }

    fn done(&self, output: &Path) {
        if self.terminal {
            eprint!("\r\x1b[K");
        }
        // Standard error may be gone (an export whose preview closed).
        let _ = writeln!(
            std::io::stderr(),
            "wrote {} ({} frames)",
            output.display(),
            self.frames
        );
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "pixel sizes stay far below 2^24"
)]
fn u32_to_f32(value: u32) -> f32 {
    value as f32
}

/// The width of an output `height` pixels high that shows `w` x `h`
/// logical pixels, as `Renderer::new` sizes it.
pub(crate) fn even_width(w: f32, h: f32, height: u32) -> u32 {
    let height = round_even(u32_to_f32(height));
    round_even(w * u32_to_f32(height) / h)
}

/// `value` rounded to an even number of pixels, at least 2.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::as_conversions,
    reason = "pixel sizes are positive and far below u32::MAX"
)]
fn round_even(value: f32) -> u32 {
    let half = (value / 2.0).round().max(1.0) as u32;
    half * 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settable;

    #[test]
    fn frame_at_is_checked_against_the_length_with_the_settings() {
        let args = |at: f32, set: &[&str]| FrameArgs {
            at,
            output: None,
            height: 100,
            crop: None,
            set: set.iter().map(|s| (*s).to_owned()).collect(),
            background: Background::Preferred,
        };
        let error = frame(Settable, &args(2.0, &[])).unwrap_err().to_string();
        assert!(
            error.contains("outside the animation (0 to 1 s)"),
            "{error}"
        );
        let error = frame(Settable, &args(3.0, &["length=2.5"]))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("outside the animation (0 to 2.5 s)"),
            "{error}"
        );
    }

    /// An `Ffmpeg` whose child is `program` (instead of ffmpeg), writing
    /// `dir/out.mp4` through a partial file that already exists.
    fn fake(dir: &Path, program: &str) -> Ffmpeg {
        let output = dir.join("out.mp4");
        let partial = partial_path(&output);
        std::fs::write(&partial, b"video").unwrap();
        let child = Command::new(program).stdin(Stdio::piped()).spawn().unwrap();
        Ffmpeg {
            child,
            partial,
            output,
            finished: false,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("two-reel-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finish_renames_the_partial_file() {
        let dir = temp_dir("finish");
        fake(&dir, "true").finish().unwrap();
        assert_eq!(std::fs::read(dir.join("out.mp4")).unwrap(), b"video");
        assert!(!dir.join("out.partial.mp4").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failure_leaves_no_video() {
        let dir = temp_dir("fail");
        assert!(fake(&dir, "false").finish().is_err());
        assert!(!dir.join("out.mp4").exists());
        assert!(!dir.join("out.partial.mp4").exists());
        // Dropped without finishing (an error while rendering).
        drop(fake(&dir, "true"));
        assert!(!dir.join("out.partial.mp4").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn partial_keeps_the_extension() {
        assert_eq!(
            partial_path(Path::new("out/logo.mp4")),
            PathBuf::from("out/logo.partial.mp4")
        );
        assert_eq!(
            partial_path(Path::new("logo")),
            PathBuf::from("logo.partial")
        );
    }

    #[test]
    fn sizes_are_even() {
        assert_eq!(round_even(2160.0), 2160);
        assert_eq!(round_even(1079.0), 1080);
        assert_eq!(round_even(0.2), 2);
    }

    #[test]
    fn h264_defaults() {
        let args = codec_args(Codec::H264, None, false);
        assert!(args.windows(2).any(|w| w == ["-crf", "16"]));
        assert!(args.iter().any(|a| a.ends_with("format=yuv420p")));
    }

    #[test]
    fn prores_has_no_crf() {
        assert!(!codec_args(Codec::Prores, Some(10), false).contains(&"-crf".to_owned()));
    }

    #[test]
    fn prores_keeps_alpha() {
        let args = codec_args(Codec::Prores, None, true);
        assert!(args.iter().any(|a| a.ends_with("format=yuva444p10le")));
        assert!(args.windows(2).any(|w| w == ["-profile:v", "4"]));
    }
}
