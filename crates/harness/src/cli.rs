//! The command line of every animation binary.

use std::{io::Write as _, path::PathBuf};

use clap::{Parser, Subcommand, ValueEnum};

use crate::{Animation, Backdrop, Crop, backdrop::Background, frame_count, preview, render};

#[derive(Debug, Parser)]
#[command(about = "Preview an animation, or render it to a video file")]
pub(crate) struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Open a window that plays the animation, with a timeline to seek
    /// (the default).
    Preview(PreviewArgs),
    /// Render the animation to a video file, without a window.
    Render(RenderArgs),
    /// Render one frame to a PNG file, without a window.
    Frame(FrameArgs),
    /// Print the animation's length, frame rate, canvas size and settings.
    Info(InfoArgs),
}

#[derive(Debug, clap::Args)]
pub(crate) struct InfoArgs {
    /// Set one of the animation's settings: id=value; the length is the
    /// one with these values. Again for more.
    #[arg(short, long = "set", value_name = "ID=VALUE")]
    pub(crate) set: Vec<String>,
}

#[derive(Debug, Default, clap::Args)]
pub(crate) struct PreviewArgs {
    /// The backdrop to start with: black, white, checkerboard or #rrggbb;
    /// default: the animation's. `b` cycles through them.
    #[arg(long, value_parser = parse_backdrop)]
    pub(crate) background: Option<Backdrop>,
    /// The crop to start with: x,y,width,height in the canvas's logical
    /// pixels.
    #[arg(long, value_parser = parse_crop)]
    pub(crate) crop: Option<Crop>,
    /// Set one of the animation's settings: id=value (`info` lists them);
    /// again for more.
    #[arg(short, long = "set", value_name = "ID=VALUE")]
    pub(crate) set: Vec<String>,
}

#[derive(Debug, clap::Args)]
pub(crate) struct RenderArgs {
    /// What is behind the animation: preferred (the animation's backdrop),
    /// black, white, checkerboard, #rrggbb, or transparent (with --codec
    /// prores or --png-dir).
    #[arg(long, default_value = "preferred", value_parser = parse_background)]
    pub(crate) background: Background,
    /// The video file; default: the title and the date and time, with the
    /// codec's extension (two-blinks-logo-20261201-090507.mp4).
    #[arg(short, long)]
    pub(crate) output: Option<PathBuf>,
    /// The video's height in pixels; the width follows the canvas (or the
    /// crop).
    #[arg(long, default_value_t = 2160)]
    pub(crate) height: u32,
    /// Show only this part of the canvas, scaled to the height: x,y,width,height
    /// in the canvas's logical pixels (`info` prints its size).
    #[arg(long, value_parser = parse_crop)]
    pub(crate) crop: Option<Crop>,
    /// Set one of the animation's settings: id=value (`info` lists them);
    /// again for more.
    #[arg(short, long = "set", value_name = "ID=VALUE")]
    pub(crate) set: Vec<String>,
    /// Frames per second; default: the animation's.
    #[arg(long)]
    pub(crate) fps: Option<u32>,
    /// Play the animation this many times in a row: a longer clip of a
    /// looping animation.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    pub(crate) repeat: u32,
    #[arg(long, value_enum, default_value_t = Codec::H264)]
    pub(crate) codec: Codec,
    /// ffmpeg's quality setting (CRF; lower is better and larger); default:
    /// the codec's (h264 16, h265 18, av1 22). Not for prores.
    #[arg(long)]
    pub(crate) crf: Option<u8>,
    /// Write the frames as PNG files into this directory instead of a
    /// video (frame-000000.png, ...).
    #[arg(long, conflicts_with_all = ["output", "codec", "crf"])]
    pub(crate) png_dir: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Codec {
    /// H.264 (libx264), plays everywhere; for uploading.
    H264,
    /// H.265 (libx265), smaller at the same quality.
    H265,
    /// AV1 (SVT-AV1), smallest; slower to encode.
    Av1,
    /// `ProRes` 422 HQ in a .mov, for editing in a video editor.
    Prores,
}

#[derive(Debug, clap::Args)]
pub(crate) struct FrameArgs {
    /// The time in seconds.
    #[arg(long, default_value_t = 0.0)]
    pub(crate) at: f32,
    /// The PNG file; default: <title>-<at>s-<date>-<time>.png.
    #[arg(short, long)]
    pub(crate) output: Option<PathBuf>,
    /// The image's height in pixels.
    #[arg(long, default_value_t = 2160)]
    pub(crate) height: u32,
    /// Show only this part of the canvas, scaled to the height: x,y,width,height
    /// in the canvas's logical pixels (`info` prints its size).
    #[arg(long, value_parser = parse_crop)]
    pub(crate) crop: Option<Crop>,
    /// Set one of the animation's settings: id=value (`info` lists them);
    /// again for more.
    #[arg(short, long = "set", value_name = "ID=VALUE")]
    pub(crate) set: Vec<String>,
    /// What is behind the animation: preferred, black, white, checkerboard,
    /// #rrggbb or transparent.
    #[arg(long, default_value = "preferred", value_parser = parse_background)]
    pub(crate) background: Background,
}

fn parse_backdrop(s: &str) -> Result<Backdrop, String> {
    s.parse().map_err(|e: anyhow::Error| e.to_string())
}

fn parse_crop(s: &str) -> Result<Crop, String> {
    s.parse().map_err(|e: anyhow::Error| e.to_string())
}

fn parse_background(s: &str) -> Result<Background, String> {
    s.parse().map_err(|e: anyhow::Error| e.to_string())
}

/// The entry point of an animation's binary: parses the command line and
/// runs the command. Exits the process with a message on errors.
pub fn main(animation: impl Animation) {
    let cli = Cli::parse();
    if let Err(error) = crate::params::validate(&animation.params()) {
        eprintln!("error: the animation's settings: {error:#}");
        std::process::exit(1);
    }
    let result = match cli
        .command
        .unwrap_or_else(|| Command::Preview(PreviewArgs::default()))
    {
        Command::Preview(args) => preview::run(animation, &args),
        Command::Render(args) => render::video(animation, &args),
        Command::Frame(args) => render::frame(animation, &args),
        Command::Info(args) => info(&animation, &args, &mut std::io::stdout().lock()),
    };
    if let Err(error) = result {
        // Standard error may be gone (an export whose preview closed).
        let _ = writeln!(std::io::stderr(), "error: {error:#}");
        std::process::exit(1);
    }
}

/// `info`: what the animation is; its length with the settings of `args`.
fn info(
    animation: &dyn Animation,
    args: &InfoArgs,
    out: &mut impl std::io::Write,
) -> anyhow::Result<()> {
    let values = crate::Params::with_assignments(animation.params(), &args.set)?;
    let canvas = animation.canvas();
    writeln!(out, "title     {}", animation.title())?;
    writeln!(out, "duration  {:.3} s", animation.duration(&values))?;
    writeln!(
        out,
        "frames    {} at {} fps",
        frame_count(animation, &values),
        animation.fps()
    )?;
    writeln!(
        out,
        "canvas    {} x {} logical pixels",
        f32::from(canvas.width),
        f32::from(canvas.height)
    )?;
    writeln!(out, "backdrop  {}", animation.backdrop())?;
    writeln!(
        out,
        "looping   {}",
        if animation.looping() { "yes" } else { "no" }
    )?;
    let params = animation.params();
    if !params.is_empty() {
        writeln!(out, "settings  (--set id=value)")?;
        let width = params
            .iter()
            .map(|p| p.id().len())
            .max()
            .unwrap_or(0)
            .max(12);
        for param in &params {
            let unit = match param.kind() {
                crate::params::Kind::Number { unit, .. } => *unit,
                _ => "",
            };
            writeln!(
                out,
                "  {:<width$} {} (default {}{unit}{})",
                param.id(),
                param.label(),
                param.default_value(),
                describe(param.kind()),
            )?;
        }
    }
    Ok(())
}

/// The range or options of a setting, for `info`.
fn describe(kind: &crate::params::Kind) -> String {
    use crate::params::Kind;
    match kind {
        Kind::Number { min, max, unit, .. } => format!(", {min} to {max}{unit}"),
        Kind::Color { .. } => ", #rrggbb".to_owned(),
        Kind::Toggle { .. } => ", on or off".to_owned(),
        Kind::Choice { options, .. } => {
            let values: Vec<_> = options.iter().map(|(v, _)| *v).collect();
            format!(", {}", values.join(" | "))
        }
    }
}

/// `<stem>-<date>-<time><suffix>`, local time: a default name that sorts
/// by when it was made and does not overwrite an earlier one.
pub(crate) fn dated_name(stem: &str, suffix: &str) -> String {
    dated_name_at(stem, suffix, &jiff::ZonedDateTime::now())
}

fn dated_name_at(stem: &str, suffix: &str, at: &jiff::ZonedDateTime) -> String {
    format!("{stem}-{}{suffix}", at.strftime("%Y%m%d-%H%M%S"))
}

/// The default file name for `animation`: its title in lower case, words
/// joined by `-`.
pub(crate) fn file_stem(animation: &dyn Animation) -> String {
    let stem: String = animation
        .title()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let parts: Vec<&str> = stem.split('-').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        "animation".to_owned()
    } else {
        parts.join("-")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AnyElement, IntoElement as _, div};

    struct Titled(&'static str);

    impl Animation for Titled {
        fn title(&self) -> &str {
            self.0
        }
        fn duration(&self, _params: &crate::Params) -> f32 {
            1.0
        }
        fn frame(&self, _t: f32, _params: &crate::Params) -> AnyElement {
            div().into_any_element()
        }
    }

    #[test]
    fn info_prints_the_length_with_the_settings() {
        let printed = |set: &[&str]| {
            let args = InfoArgs {
                set: set.iter().map(|s| (*s).to_owned()).collect(),
            };
            let mut out = Vec::new();
            info(&crate::Settable, &args, &mut out).unwrap();
            String::from_utf8(out).unwrap()
        };
        assert!(printed(&[]).contains("duration  1.000 s\nframes    61 at 60 fps"));
        let longer = printed(&["length=2.5"]);
        assert!(
            longer.contains("duration  2.500 s\nframes    151 at 60 fps"),
            "{longer}"
        );
    }

    #[test]
    fn file_stem_is_lower_case_and_dashed() {
        assert_eq!(file_stem(&Titled("Two Blinks: Logo")), "two-blinks-logo");
        assert_eq!(file_stem(&Titled("  ")), "animation");
    }

    #[test]
    fn dated_names_sort_by_time() {
        // 2026-12-01 09:05:07 UTC, without a time zone database (Nix's
        // build sandbox has none).
        let at = jiff::Timestamp::from_second(1_796_115_907)
            .unwrap()
            .to_zoned_datetime(jiff::tz::TimeZone::UTC);
        assert_eq!(
            dated_name_at("two-blinks-logo", ".mp4", &at),
            "two-blinks-logo-20261201-090507.mp4"
        );
    }

    #[test]
    fn cli_parses() {
        use clap::CommandFactory as _;
        Cli::command().debug_assert();
    }
}
