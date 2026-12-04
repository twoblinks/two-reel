//! Export from the preview: a dialog with the choices `render` and `frame`
//! take on the command line, and the job that runs the animation's own
//! binary with them (`crate::export`), with its progress.

use std::{
    io::{BufRead as _, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::Duration,
};

use gpui::{
    App, ClipboardItem, Context, Entity, EventEmitter, IntoElement, SharedString, Subscription,
    Task, Window, div, prelude::*, px,
};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IndexPath, Sizable as _,
    button::{Button, ButtonVariants as _},
    form::{Field, Form},
    h_flex,
    input::{Input, InputEvent, InputState, NumberInput},
    select::{Select, SelectEvent, SelectState},
    switch::Switch,
    v_flex,
};

use crate::{
    Backdrop, Crop,
    export::{ExportSpec, Format, default_output, with_suffix},
    render::PROGRESS_ENV,
};

/// The heights offered, in pixels.
const HEIGHTS: [u32; 5] = [720, 1080, 1440, 2160, 4320];

/// What the preview shows when the dialog opens: the export starts from it.
#[derive(Clone, Debug)]
pub(super) struct ExportContext {
    /// The program's name for the command line (the animation's command).
    pub(super) program: String,
    /// The default file name's start.
    pub(super) stem: String,
    pub(super) fps: u32,
    pub(super) looping: bool,
    pub(super) duration: f32,
    /// The size the output shows, in logical pixels: the crop's or the
    /// canvas's.
    pub(super) size: (f32, f32),
    pub(super) backdrop: Backdrop,
    pub(super) crop: Option<Crop>,
    pub(super) set: Vec<String>,
    pub(super) at: f32,
}

/// Sent when the dialog's Export button is pressed.
pub(super) struct ExportRequested(pub(super) ExportSpec);

pub(super) struct ExportForm {
    context: ExportContext,
    format: Format,
    format_select: Entity<SelectState<Vec<SharedString>>>,
    height_select: Entity<SelectState<Vec<SharedString>>>,
    fps: Entity<InputState>,
    repeat: Entity<InputState>,
    crf: Entity<InputState>,
    transparent: bool,
    output: Entity<InputState>,
    /// Whether the output path was typed: then a change of format only
    /// changes its extension.
    output_edited: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ExportRequested> for ExportForm {}

impl ExportForm {
    pub(super) fn new(
        context: ExportContext,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let format = Format::Video(crate::cli::Codec::H264);
        let labels = Format::ALL
            .iter()
            .map(|(_, l)| SharedString::from(*l))
            .collect();
        let format_select =
            cx.new(|cx| SelectState::new(labels, Some(IndexPath::new(0)), window, cx));
        let heights = HEIGHTS
            .iter()
            .map(|h| SharedString::from(format!("{h} px")))
            .collect();
        let height_select =
            cx.new(|cx| SelectState::new(heights, Some(IndexPath::new(3)), window, cx));
        let number =
            |value: String, min: f64, max: f64, window: &mut Window, cx: &mut Context<'_, Self>| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(value)
                        .min(min)
                        .max(max)
                        .step(1.0)
                })
            };
        let fps = number(context.fps.to_string(), 1.0, 240.0, window, cx);
        let repeat = number("1".to_owned(), 1.0, 1000.0, window, cx);
        let crf = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Codec's")
                .min(0.0)
                .max(51.0)
                .step(1.0)
        });
        let dir = std::env::current_dir().unwrap_or_default();
        let path = default_output(&dir, &context.stem, format, context.at);
        let output =
            cx.new(|cx| InputState::new(window, cx).default_value(path.display().to_string()));
        let subscriptions = vec![
            cx.subscribe_in(
                &format_select,
                window,
                |this, state, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                    if let Some(index) = state.read(cx).selected_index(cx) {
                        this.set_format(Format::ALL[index.row].0, window, cx);
                    }
                },
            ),
            cx.subscribe(
                &height_select,
                |_, _, _: &SelectEvent<Vec<SharedString>>, cx| {
                    cx.notify();
                },
            ),
            cx.subscribe(&output, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.output_edited = true;
                    cx.notify();
                }
            }),
        ];
        let mut subscriptions = subscriptions;
        for input in [&fps, &repeat, &crf] {
            subscriptions.push(cx.subscribe(input, |_, _, _: &InputEvent, cx| cx.notify()));
        }
        Self {
            context,
            format,
            format_select,
            height_select,
            fps,
            repeat,
            crf,
            transparent: false,
            output,
            output_edited: false,
            _subscriptions: subscriptions,
        }
    }

    fn set_format(&mut self, format: Format, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.format = format;
        if !format.has_alpha() {
            self.transparent = false;
        }
        // The quality's "+" stops at the codec's largest CRF.
        let max_crf = if format == Format::Video(crate::cli::Codec::Av1) {
            63.0
        } else {
            51.0
        };
        self.crf
            .update(cx, |input, cx| input.set_max(Some(max_crf), window, cx));
        let current = PathBuf::from(self.output.read(cx).value().to_string());
        let path = if self.output_edited {
            with_suffix(&current, format)
        } else {
            let dir = current.parent().map_or_else(PathBuf::new, PathBuf::from);
            default_output(&dir, &self.context.stem, format, self.context.at)
        };
        let edited = self.output_edited;
        self.output.update(cx, |input, cx| {
            input.set_value(path.display().to_string(), window, cx);
        });
        // Setting it is not typing it.
        self.output_edited = edited;
        cx.notify();
    }

    fn height(&self, cx: &App) -> u32 {
        self.height_select
            .read(cx)
            .selected_index(cx)
            .and_then(|i| HEIGHTS.get(i.row).copied())
            .unwrap_or(2160)
    }

    /// The export the fields describe, or what is wrong with them.
    pub(super) fn spec(&self, cx: &App) -> Result<ExportSpec, String> {
        let number = |input: &Entity<InputState>, name: &str| -> Result<Option<u32>, String> {
            let text = input.read(cx).value();
            let text = text.trim();
            if text.is_empty() {
                return Ok(None);
            }
            text.parse::<u32>()
                .map(Some)
                .map_err(|_| format!("{name}: not a whole number"))
        };
        let fps = number(&self.fps, "Frame rate")?.filter(|f| *f != self.context.fps);
        if fps == Some(0) {
            return Err("Frame rate: at least 1".to_owned());
        }
        let repeat = number(&self.repeat, "Repeat")?.unwrap_or(1).max(1);
        // x264 and x265 take CRF 0 to 51, SVT-AV1 0 to 63.
        let max_crf = if self.format == Format::Video(crate::cli::Codec::Av1) {
            63
        } else {
            51
        };
        let crf = number(&self.crf, "Quality")?
            .map(|c| {
                u8::try_from(c)
                    .ok()
                    .filter(|c| *c <= max_crf)
                    .ok_or_else(|| format!("Quality: 0 to {max_crf}"))
            })
            .transpose()?;
        let output = resolve_path(self.output.read(cx).value().trim())?;
        Ok(ExportSpec {
            format: self.format,
            output,
            height: self.height(cx),
            fps,
            repeat,
            crf,
            background: (!self.transparent).then_some(self.context.backdrop),
            crop: self.context.crop,
            set: self.context.set.clone(),
            at: self.context.at,
        })
    }

    /// Asks the platform for a path to save to.
    fn choose(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let current = PathBuf::from(self.output.read(cx).value().to_string());
        let dir = current.parent().map_or_else(PathBuf::new, PathBuf::from);
        let name = current
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        let answer = cx.prompt_for_new_path(&dir, name.as_deref());
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = answer.await {
                this.update_in(cx, |this, window, cx| {
                    this.output.update(cx, |input, cx| {
                        input.set_value(path.display().to_string(), window, cx);
                    });
                    this.output_edited = true;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// Sends the export to the player, if the fields are valid.
    pub(super) fn submit(&mut self, cx: &mut Context<'_, Self>) -> bool {
        match self.spec(cx) {
            Ok(spec) => {
                cx.emit(ExportRequested(spec));
                true
            }
            Err(_) => false,
        }
    }

    /// Pixels, frames and time of the export, for the summary line.
    fn summary(&self, spec: Option<&ExportSpec>, cx: &App) -> String {
        let height = self.height(cx);
        let (w, h) = self.context.size;
        // As the renderer rounds: even sizes.
        let width = crate::render::even_width(w, h, height);
        let height = height / 2 * 2;
        // What is already at the path: a file is replaced; a folder of
        // frames is written into, and frames beyond the new ones stay.
        let existing = match spec.map(|s| s.output.as_path()) {
            Some(path) if path.is_dir() => " · writes into the existing folder",
            Some(path) if path.exists() => " · replaces the existing file",
            _ => "",
        };
        if self.format == Format::Frame {
            return format!(
                "{width} × {height} px · the frame at {:.2} s{existing}",
                self.context.at
            );
        }
        let fps = spec.and_then(|s| s.fps).unwrap_or(self.context.fps);
        let repeat = spec.map_or(1, |s| s.repeat);
        let seconds = self.context.duration * f32::from(u16::try_from(repeat).unwrap_or(1));
        format!("{width} × {height} px · {fps} fps · {seconds:.2} s{existing}")
    }

    /// The fields, for the format chosen.
    fn form(&self, cx: &mut Context<'_, Self>) -> Form {
        let muted = cx.theme().muted_foreground;
        let format = self.format;
        let mut form = Form::new()
            .label_layout(gpui::Axis::Horizontal)
            .label_width(px(96.))
            .child(
                Field::new()
                    .label("Format")
                    .child(Select::new(&self.format_select)),
            )
            .child(
                Field::new()
                    .label("Height")
                    .child(Select::new(&self.height_select)),
            );
        if format.is_sequence() {
            form = form.child(Field::new().label("Frame rate").child(
                NumberInput::new(&self.fps).suffix(div().text_xs().text_color(muted).child("fps")),
            ));
            if self.context.looping {
                form = form.child(
                    Field::new()
                        .label("Repeat")
                        .description("Plays of the loop, one after the other")
                        .child(NumberInput::new(&self.repeat)),
                );
            }
        }
        if format.has_crf() {
            form = form.child(
                Field::new()
                    .label("Quality")
                    .description("CRF: lower is better and larger")
                    .child(NumberInput::new(&self.crf)),
            );
        }
        form = form
            .child(
                Field::new()
                    .label("Transparent")
                    .when(!format.has_alpha(), |field| {
                        field.description("ProRes and PNG keep transparency")
                    })
                    .child(
                        Switch::new("export-transparent")
                            .checked(self.transparent)
                            .disabled(!format.has_alpha())
                            .on_change(cx.listener(|this, value: &bool, _, cx| {
                                this.transparent = *value;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                Field::new().label("Save to").child(
                    h_flex()
                        .gap_2()
                        .w_full()
                        .child(div().flex_1().child(Input::new(&self.output)))
                        .child(
                            Button::new("export-choose")
                                .outline()
                                .label("Choose…")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.choose(window, cx);
                                })),
                        ),
                ),
            );

        form
    }
}

impl Render for ExportForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let form = self.form(cx);
        let theme = cx.theme();
        let (muted, danger, mono) = (
            theme.muted_foreground,
            theme.danger,
            theme.mono_font_family.clone(),
        );
        let (radius, code_bg) = (theme.radius, theme.muted);
        let spec = self.spec(cx);
        let command = match &spec {
            Ok(spec) => spec.command_line(&self.context.program),
            Err(problem) => problem.clone(),
        };
        let copy_text = command.clone();
        let valid = spec.is_ok();
        let summary = self.summary(spec.as_ref().ok(), cx);

        v_flex()
            .gap_4()
            .child(form)
            .child(div().text_sm().text_color(muted).child(summary))
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(div().text_xs().text_color(muted).child("Command line"))
                            .child(
                                Button::new("export-copy")
                                    .ghost()
                                    .xsmall()
                                    .label("Copy")
                                    .disabled(!valid)
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy_text.clone(),
                                        ));
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .p_2()
                            .rounded(radius)
                            .bg(code_bg)
                            .font_family(mono)
                            .text_xs()
                            .when(!valid, |d| d.text_color(danger))
                            .child(command),
                    ),
            )
    }
}

/// A typed path as the export uses it: `~` expanded, made absolute (the
/// preview's directory), and its directory checked.
fn resolve_path(text: &str) -> Result<PathBuf, String> {
    if text.is_empty() {
        return Err("Save to: a path".to_owned());
    }
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "Save to: no home directory for ~".to_owned())
    };
    let path = if text == "~" {
        home()?
    } else if let Some(rest) = text.strip_prefix("~/") {
        home()?.join(rest)
    } else if text.starts_with('~') {
        return Err("Save to: ~user is not supported; give the full path".to_owned());
    } else {
        PathBuf::from(text)
    };
    let path = std::path::absolute(&path).map_err(|e| format!("Save to: {e}"))?;
    match path.parent() {
        Some(dir) if !dir.is_dir() => Err(format!(
            "Save to: the folder {} does not exist",
            dir.display()
        )),
        _ => Ok(path),
    }
}

/// A running export: the child process and what it reported.
pub(super) struct ExportJob {
    pub(super) output: PathBuf,
    /// Whether it writes one frame (no progress to report).
    pub(super) single: bool,
    process: Arc<Process>,
    /// Done frames over all, 0 to 1.
    pub(super) progress: f32,
    _task: Task<()>,
}

/// The render process (with ffmpeg, its child, in its process group) and
/// what the job knows about it.
struct Process {
    child: Mutex<Child>,
    /// Set by `cancel`: an end by a signal is then a cancel, not a crash.
    cancelled: AtomicBool,
    /// Set when its standard error closed: every process that held it,
    /// ffmpeg included, has exited.
    closed: AtomicBool,
}

impl Process {
    /// Kills the render and ffmpeg: the whole process group on Unix (a
    /// killed render does not stop its ffmpeg), the render elsewhere.
    fn kill(&self) {
        let Ok(mut child) = self.child.lock() else {
            return;
        };
        // The group id is the render's id (`process_group(0)`).
        #[cfg(unix)]
        let _ = rustix::process::kill_process_group(
            rustix::process::Pid::from_child(&child),
            rustix::process::Signal::KILL,
        );
        let _ = child.kill();
    }
}

/// How an export ended.
pub(super) enum JobEnd {
    Wrote(PathBuf),
    Failed(String),
    Cancelled,
}

impl ExportJob {
    /// Starts `spec` with this program; `on_end` gets the result.
    pub(super) fn start<V: 'static>(
        spec: &ExportSpec,
        window: &mut Window,
        cx: &mut Context<'_, V>,
        on_progress: fn(&mut V, f32, &mut Context<'_, V>),
        on_end: fn(&mut V, JobEnd, &mut Window, &mut Context<'_, V>),
    ) -> std::io::Result<Self> {
        let program_path = program()?;
        let mut command = Command::new(&program_path);
        // Its name in messages and `ps`, not `/proc/self/exe`.
        #[cfg(unix)]
        if let Ok(exe) = std::env::current_exe()
            && let Some(name) = exe.file_name()
        {
            std::os::unix::process::CommandExt::arg0(&mut command, name);
        }
        command
            .args(spec.args())
            .env(PROGRESS_ENV, "lines")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn()?;
        let stderr = child.stderr.take();
        let process = Arc::new(Process {
            child: Mutex::new(child),
            cancelled: AtomicBool::new(false),
            closed: AtomicBool::new(stderr.is_none()),
        });
        let (lines, receiver) = mpsc::channel::<String>();
        if let Some(stderr) = stderr {
            let process = process.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if lines.send(line).is_err() {
                        break;
                    }
                }
                process.closed.store(true, Ordering::SeqCst);
            });
        }
        let output = spec.output.clone();
        let task = cx.spawn_in(window, {
            let process = process.clone();
            let output = output.clone();
            async move |this, cx| {
                let end = poll(&process, &receiver, &output, &this, cx, on_progress).await;
                this.update_in(cx, |view, window, cx| on_end(view, end, window, cx))
                    .ok();
            }
        });
        Ok(Self {
            output,
            single: spec.format == Format::Frame,
            process,
            progress: 0.0,
            _task: task,
        })
    }

    /// Stops the export; it ends as cancelled.
    pub(super) fn cancel(&self) {
        self.process.cancelled.store(true, Ordering::SeqCst);
        self.process.kill();
    }
}

impl Drop for ExportJob {
    /// The preview closed while exporting: stop the render too.
    fn drop(&mut self) {
        let running = self
            .process
            .child
            .lock()
            .is_ok_and(|mut child| matches!(child.try_wait(), Ok(None)));
        if running {
            self.cancel();
            if let Ok(mut child) = self.process.child.lock() {
                let _ = child.wait();
            }
            // The job's task, which would remove it, goes with the job.
            remove_partial(&self.output);
        }
    }
}

/// This program, to run the export with. On Linux `/proc/self/exe`, which
/// still works after the binary was rebuilt while the preview runs.
fn program() -> std::io::Result<PathBuf> {
    let proc = PathBuf::from("/proc/self/exe");
    if cfg!(target_os = "linux") && proc.exists() {
        Ok(proc)
    } else {
        std::env::current_exe()
    }
}

/// Follows the child's progress until it exits.
async fn poll<V: 'static>(
    process: &Process,
    receiver: &Receiver<String>,
    output: &std::path::Path,
    this: &gpui::WeakEntity<V>,
    cx: &mut gpui::AsyncWindowContext,
    on_progress: fn(&mut V, f32, &mut Context<'_, V>),
) -> JobEnd {
    let mut log: Vec<String> = Vec::new();
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        let mut progress = None;
        while let Ok(line) = receiver.try_recv() {
            match parse_progress(&line) {
                Some(p) => progress = Some(p),
                None => log.push(line),
            }
        }
        if let Some(p) = progress
            && this
                .update(cx, |view, cx| on_progress(view, p, cx))
                .is_err()
        {
            return JobEnd::Cancelled;
        }
        let status = match process.child.lock() {
            Ok(mut child) => child.try_wait(),
            Err(_) => return JobEnd::Failed("The export's process is gone.".to_owned()),
        };
        match status {
            Ok(None) => {}
            Ok(Some(status)) if status.success() => return JobEnd::Wrote(output.to_owned()),
            Ok(Some(status)) => {
                // Wait until its standard error closes (ffmpeg exited too,
                // and the last lines are read), a few seconds at most.
                for _ in 0..50 {
                    if process.closed.load(Ordering::SeqCst) {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                }
                if process.cancelled.load(Ordering::SeqCst) {
                    remove_partial(output);
                    return JobEnd::Cancelled;
                }
                while let Ok(line) = receiver.try_recv() {
                    log.push(line);
                }
                return JobEnd::Failed(failure(&log, &status.to_string()));
            }
            Err(error) => return JobEnd::Failed(error.to_string()),
        }
    }
}

/// What to tell about a failed export: the render's error, without its
/// `error: ` and its pointer to ffmpeg's message, and ffmpeg's message
/// (the lines before it).
fn failure(log: &[String], status: &str) -> String {
    let Some(at) = log.iter().rposition(|l| l.starts_with("error")) else {
        let tail: Vec<&str> = log.iter().rev().take(3).rev().map(String::as_str).collect();
        return if tail.is_empty() {
            format!("The render ended with {status}.")
        } else {
            tail.join("\n")
        };
    };
    let error = log[at]
        .trim_start_matches("error: ")
        .replace(" (it stopped, see its message above)", "");
    let before: Vec<&str> = log[at.saturating_sub(3)..at]
        .iter()
        .map(String::as_str)
        .filter(|l| !l.trim().is_empty())
        .collect();
    if before.is_empty() {
        error
    } else {
        format!("{}\n{error}", before.join("\n"))
    }
}

/// `progress <done> <frames>` as done over frames.
fn parse_progress(line: &str) -> Option<f32> {
    let mut words = line.strip_prefix("progress ")?.split(' ');
    let done: u32 = words.next()?.parse().ok()?;
    let frames: u32 = words.next()?.parse().ok()?;
    let ratio = f64::from(done) / f64::from(frames.max(1));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "a ratio in 0..=1"
    )]
    let ratio = ratio as f32;
    Some(ratio)
}

/// A killed render leaves ffmpeg's partial file: remove it.
fn remove_partial(output: &std::path::Path) {
    let _ = std::fs::remove_file(crate::render::partial_path(output));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_resolved() {
        let dir = std::env::temp_dir();
        let typed = dir.join("x.mp4");
        assert_eq!(resolve_path(&typed.display().to_string()), Ok(typed));
        assert!(resolve_path("/nope/nowhere/x.mp4").is_err());
        assert!(resolve_path("").is_err());
        assert!(resolve_path("x.mp4").unwrap().is_absolute());
        // Where the home folder exists (not in Nix's build sandbox).
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
            && home.is_dir()
        {
            assert_eq!(resolve_path("~"), Ok(home.clone()));
            assert_eq!(resolve_path("~/x.mp4"), Ok(home.join("x.mp4")));
        }
        assert!(resolve_path("~someone/x.mp4").is_err());
    }

    #[test]
    fn failure_shows_ffmpegs_message() {
        let log = [
            "Error opening output /nope/x.partial.mp4: No such file or directory".to_owned(),
            "error: writing a frame to ffmpeg (it stopped, see its message above): Broken pipe"
                .to_owned(),
        ];
        assert_eq!(
            failure(&log, "exit status: 1"),
            "Error opening output /nope/x.partial.mp4: No such file or directory\n\
             writing a frame to ffmpeg: Broken pipe"
        );
        assert_eq!(
            failure(&[], "signal: 9"),
            "The render ended with signal: 9."
        );
    }

    #[test]
    fn progress_lines() {
        assert!((parse_progress("progress 30 120").unwrap() - 0.25).abs() < 1e-6);
        assert!(parse_progress("wrote x.mp4").is_none());
        assert!(parse_progress("progress x 1").is_none());
    }
}
