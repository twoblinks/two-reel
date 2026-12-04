//! What the preview's export makes, as the command line that makes it: the
//! preview runs its own binary with these arguments (`render` or `frame`),
//! so an export from the preview and one from a script are the same.

use std::path::{Path, PathBuf};

use clap::ValueEnum as _;

use crate::{Backdrop, Crop, cli::Codec};

/// What to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    /// A video file in this codec.
    Video(Codec),
    /// Every frame as a PNG file in a directory.
    PngSequence,
    /// One frame as a PNG file.
    Frame,
}

impl Format {
    /// The choices the preview offers, with their labels.
    pub(crate) const ALL: [(Self, &'static str); 6] = [
        (Self::Video(Codec::H264), "MP4 · H.264"),
        (Self::Video(Codec::H265), "MP4 · H.265"),
        (Self::Video(Codec::Av1), "MP4 · AV1"),
        (Self::Video(Codec::Prores), "MOV · ProRes"),
        (Self::PngSequence, "PNG sequence"),
        (Self::Frame, "PNG of this frame"),
    ];

    /// The file name's ending: an extension, or none for a directory.
    pub(crate) fn suffix(self) -> &'static str {
        match self {
            Self::Video(Codec::Prores) => ".mov",
            Self::Video(_) => ".mp4",
            Self::PngSequence => "",
            Self::Frame => ".png",
        }
    }

    /// Whether the output can keep transparency.
    pub(crate) fn has_alpha(self) -> bool {
        !matches!(self, Self::Video(c) if c != Codec::Prores)
    }

    /// Whether the codec takes a quality (CRF).
    pub(crate) fn has_crf(self) -> bool {
        matches!(self, Self::Video(c) if c != Codec::Prores)
    }

    /// Whether it writes the whole animation (and so takes a frame rate and
    /// repeats).
    pub(crate) fn is_sequence(self) -> bool {
        self != Self::Frame
    }
}

/// An export: the format, where it goes, and the preview's settings.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ExportSpec {
    pub(crate) format: Format,
    pub(crate) output: PathBuf,
    pub(crate) height: u32,
    /// None: the animation's.
    pub(crate) fps: Option<u32>,
    pub(crate) repeat: u32,
    /// None: the codec's.
    pub(crate) crf: Option<u8>,
    /// None: transparent.
    pub(crate) background: Option<Backdrop>,
    pub(crate) crop: Option<Crop>,
    /// `id=value` of the settings that differ from their defaults.
    pub(crate) set: Vec<String>,
    /// The time of `Format::Frame`.
    pub(crate) at: f32,
}

impl ExportSpec {
    /// The arguments to the animation's binary.
    pub(crate) fn args(&self) -> Vec<String> {
        let mut args = Vec::new();
        let path = self.output.display().to_string();
        match self.format {
            Format::Frame => {
                args.extend(["frame".to_owned(), "--at".to_owned(), seconds(self.at)]);
                args.extend(["--output".to_owned(), path]);
            }
            Format::PngSequence => {
                args.extend(["render".to_owned(), "--png-dir".to_owned(), path]);
            }
            Format::Video(codec) => {
                let name = codec
                    .to_possible_value()
                    .map_or_else(String::new, |v| v.get_name().to_owned());
                args.extend(["render".to_owned(), "--codec".to_owned(), name]);
                args.extend(["--output".to_owned(), path]);
            }
        }
        args.extend(["--height".to_owned(), self.height.to_string()]);
        if self.format.is_sequence() {
            if let Some(fps) = self.fps {
                args.extend(["--fps".to_owned(), fps.to_string()]);
            }
            if self.repeat > 1 {
                args.extend(["--repeat".to_owned(), self.repeat.to_string()]);
            }
        }
        if let (true, Some(crf)) = (self.format.has_crf(), self.crf) {
            args.extend(["--crf".to_owned(), crf.to_string()]);
        }
        let background = match self.background {
            Some(backdrop) => backdrop.to_string(),
            None => "transparent".to_owned(),
        };
        args.extend(["--background".to_owned(), background]);
        if let Some(crop) = self.crop {
            args.extend(["--crop".to_owned(), crop.to_string()]);
        }
        for assignment in &self.set {
            args.extend(["--set".to_owned(), assignment.clone()]);
        }
        args
    }

    /// The command line, quoted for a POSIX shell, with `program` first.
    pub(crate) fn command_line(&self, program: &str) -> String {
        let words: Vec<String> = std::iter::once(program.to_owned())
            .chain(self.args())
            .collect();
        shlex::try_join(words.iter().map(String::as_str)).unwrap_or_else(|_| words.join(" "))
    }
}

/// The default output: `<stem>-<date>-<time><suffix>` in `dir`.
pub(crate) fn default_output(dir: &Path, stem: &str, format: Format, at: f32) -> PathBuf {
    let stem = match format {
        Format::Frame => format!("{stem}-{}s", seconds(at)),
        _ => stem.to_owned(),
    };
    dir.join(crate::cli::dated_name(&stem, format.suffix()))
}

/// Seconds with at most three decimals, no trailing zeros: `1.5`, `0.017`.
pub(crate) fn seconds(t: f32) -> String {
    let s = format!("{t:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `path` with the format's suffix in place of the one it has (a video's
/// extension, a frame's `.png`, none for a directory of frames).
pub(crate) fn with_suffix(path: &Path, format: Format) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let known = [".mp4", ".mov", ".png"];
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let base = if known.iter().any(|k| name.ends_with(k)) {
        stem.into_owned()
    } else {
        name.into_owned()
    };
    path.with_file_name(format!("{base}{}", format.suffix()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser as _;

    fn spec(format: Format) -> ExportSpec {
        ExportSpec {
            format,
            output: PathBuf::from("/tmp/out dir/logo.mp4"),
            height: 1080,
            fps: Some(30),
            repeat: 2,
            crf: Some(20),
            background: Some(Backdrop::Black),
            crop: Some("10,20,640,360".parse().unwrap()),
            set: vec!["colour=#ff0000".to_owned()],
            at: 1.5,
        }
    }

    /// Every format gives arguments the command line takes.
    #[test]
    fn args_parse() {
        for (format, _) in Format::ALL {
            let mut spec = spec(format);
            spec.background = if format.has_alpha() {
                None
            } else {
                Some(Backdrop::White)
            };
            let args = spec.args();
            let words = std::iter::once("anim".to_owned()).chain(args.clone());
            crate::cli::Cli::try_parse_from(words)
                .unwrap_or_else(|e| panic!("{format:?}: {args:?}: {e}"));
        }
    }

    #[test]
    fn video_args() {
        let args = spec(Format::Video(Codec::H265)).args();
        assert_eq!(&args[..3], ["render", "--codec", "h265"]);
        assert!(args.windows(2).any(|w| w == ["--crf", "20"]));
        assert!(args.windows(2).any(|w| w == ["--crop", "10,20,640,360"]));
        assert!(args.windows(2).any(|w| w == ["--set", "colour=#ff0000"]));
        // ProRes has no CRF.
        let prores = spec(Format::Video(Codec::Prores)).args();
        assert!(!prores.iter().any(|a| a == "--crf"));
    }

    #[test]
    fn command_line_quotes() {
        let line = spec(Format::Frame).command_line("two-blinks-logo");
        assert!(
            line.starts_with("two-blinks-logo frame --at 1.5 --output '/tmp/out dir/logo.mp4'")
        );
        assert!(line.contains("'colour=#ff0000'"));
    }

    #[test]
    fn suffix_follows_the_format() {
        let p = Path::new("/x/logo-20261201-090507.mp4");
        assert_eq!(
            with_suffix(p, Format::Video(Codec::Prores)),
            PathBuf::from("/x/logo-20261201-090507.mov")
        );
        assert_eq!(
            with_suffix(p, Format::PngSequence),
            PathBuf::from("/x/logo-20261201-090507")
        );
        assert_eq!(
            with_suffix(Path::new("/x/frames"), Format::Frame),
            PathBuf::from("/x/frames.png")
        );
    }
}
