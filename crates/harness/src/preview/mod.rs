//! The preview: a window with the canvas, a transport bar below it and an
//! inspector on the right, built from gpui-kit's components (`ui`).
//!
//! Keys, while no control has the focus (using a control, a click on the
//! canvas or Escape gives it back): space plays and pauses, left and right
//! step one frame (with shift one second), home and end jump to the start
//! and the end, `l` turns looping on and off, `s` cycles the speed (1, 0.5,
//! 0.25, 0.1: slow motion for short moves), `b` the background, `c` the
//! crop, `e` opens the export. The inspector has the same settings;
//! dragging the timeline seeks and pauses.

mod crop;
mod export;
mod params;

use std::{rc::Rc, time::Instant};

use gpui::{
    Anchor, App, Bounds, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseMoveEvent,
    Rgba, SharedString, Subscription, TextRenderingMode, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, size,
};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, WindowExt as _,
        button::{Button, ButtonGroup, ButtonVariants as _},
        color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
        h_flex,
        kbd::Kbd,
        notification::Notification,
        progress::Progress,
        scroll::ScrollableElement as _,
        slider::{Slider, SliderEvent, SliderState},
        switch::Switch,
        v_flex,
    },
};

use self::{
    crop::{CropChanged, CropEditor},
    export::{ExportContext, ExportForm, ExportJob, ExportRequested, JobEnd},
    params::{ParamsChanged, ParamsPanel},
};
use crate::{
    Animation, Backdrop, Crop, Params,
    cli::{PreviewArgs, file_stem},
    fps_f32,
    render::stage,
    ui::{self, INSPECTOR_WIDTH, STAGE_PADDING, TRANSPORT_HEIGHT},
};

/// The playback speeds, with their labels.
const SPEEDS: [(f32, &str); 4] = [(1.0, "1×"), (0.5, "0.5×"), (0.25, "0.25×"), (0.1, "0.1×")];

/// The smallest window (or the window at 1:1, if smaller): the canvas is
/// clipped below its size.
const MIN_WINDOW: (f32, f32) = (960.0, 600.0);

/// Opens the preview and runs until its window is closed.
pub(crate) fn run(animation: impl Animation, args: &PreviewArgs) -> anyhow::Result<()> {
    let params = Params::with_assignments(animation.params(), &args.set)?;
    let (backdrop, crop) = (args.background, args.crop);
    let animation: Rc<dyn Animation> = Rc::new(animation);
    gpui_kit::application()
        .with_assets(ui::Assets)
        .run(move |cx: &mut App| {
            if let Err(error) = ui::init(cx) {
                fail(&error);
            }
            if let Err(error) = crate::load_fonts(animation.as_ref(), cx.text_system()) {
                fail(&error);
            }
            // Greyscale text, as the renderer draws it (its windows have no
            // subpixel text): the preview shows what the video will.
            cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
            let canvas = animation.canvas();
            let window_size = size(
                canvas.width + px(2.0 * STAGE_PADDING + INSPECTOR_WIDTH),
                canvas.height + px(2.0 * STAGE_PADDING + TRANSPORT_HEIGHT),
            );
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    window_size,
                    cx,
                ))),
                window_min_size: Some(size(
                    window_size.width.min(px(MIN_WINDOW.0)),
                    window_size.height.min(px(MIN_WINDOW.1)),
                )),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(animation.title().to_owned().into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                let view = cx.new(|cx| {
                    Player::new(
                        animation.clone(),
                        backdrop,
                        crop,
                        params.clone(),
                        window,
                        cx,
                    )
                });
                let focus = view.read(cx).focus.clone();
                window.focus(&focus, cx);
                view
            });
            if let Err(error) = opened {
                fail(&error.context("opening the preview window"));
            }
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
    Ok(())
}

/// Ends the process with the error: the event loop has no way to return
/// one, and on macOS it does not return at all.
fn fail(error: &anyhow::Error) -> ! {
    eprintln!("error: {error:#}");
    std::process::exit(1);
}

struct Player {
    animation: Rc<dyn Animation>,
    focus: FocusHandle,
    /// The time shown, in seconds.
    t: f32,
    /// The length with the settings' values: again when one changes.
    duration: f32,
    /// While playing: when playback (re)started and from which time.
    playing: Option<(Instant, f32)>,
    looping: bool,
    /// Index into `SPEEDS`.
    speed: usize,
    /// The background shown behind the canvas.
    backdrop: Backdrop,
    /// The fixed choices: the animation's own first, then those that look
    /// different from it.
    presets: Vec<Backdrop>,
    /// The colour last picked (or given with `--background`), a choice of
    /// its own once there is one.
    custom: Option<Rgba>,
    picker: Entity<ColorPickerState>,
    timeline: Entity<SliderState>,
    crop: Entity<CropEditor>,
    params: Entity<ParamsPanel>,
    /// The export running, if any.
    export: Option<ExportJob>,
    /// The open export dialog's subscription.
    export_form: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl Player {
    fn new(
        animation: Rc<dyn Animation>,
        start: Option<Backdrop>,
        crop: Option<Crop>,
        params: Params,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let designed = animation.backdrop();
        let mut presets = vec![designed];
        for backdrop in [Backdrop::Black, Backdrop::White, Backdrop::Checkerboard] {
            if !presets.iter().any(|p| looks_alike(*p, backdrop)) {
                presets.push(backdrop);
            }
        }
        let backdrop = resolve(&presets, start.unwrap_or(designed));
        let custom = match backdrop {
            Backdrop::Color(color) if !presets.contains(&backdrop) => Some(color),
            _ => None,
        };
        // Seeded opaque, so that its sliders do not start at alpha 0; the
        // alpha it offers is ignored (a background is opaque).
        let seed = custom
            .or_else(|| designed.color())
            .unwrap_or(gpui::rgb(0x0033_6699));
        let picker = cx.new(|cx| ColorPickerState::new(window, cx).default_value(seed));
        let fps = fps_f32(animation.as_ref());
        let duration = animation.duration(&params);
        let timeline = cx.new(|_| SliderState::new().min(0.0).max(duration).step(1.0 / fps));
        let canvas = animation.canvas();
        let crop = cx.new(|cx| CropEditor::new(canvas, crop, window, cx));
        let params = cx.new(|cx| ParamsPanel::new(params, window, cx));
        let subscriptions = vec![
            // A settings control gives the keys back once changed (its
            // colour picker's hex field reports only when committed).
            cx.subscribe_in(&params, window, |this, _, _: &ParamsChanged, window, cx| {
                this.settings_changed(cx);
                this.refocus(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&crop, window, |this, _, event: &CropChanged, window, cx| {
                if event.refocus {
                    this.refocus(window, cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(
                &picker,
                window,
                |this, _, event: &ColorPickerEvent, window, cx| {
                    if let ColorPickerEvent::Change(Some(color)) = event {
                        // A background is opaque.
                        let color = Rgba {
                            a: 1.0,
                            ..(*color).into()
                        };
                        // A preset, if it looks like one.
                        this.backdrop = resolve(&this.presets, Backdrop::Color(color));
                        if !this.presets.contains(&this.backdrop) {
                            this.custom = Some(color);
                        }
                        this.refocus(window, cx);
                        cx.notify();
                    }
                },
            ),
            cx.subscribe_in(
                &timeline,
                window,
                |this, _, event: &SliderEvent, window, cx| match event {
                    SliderEvent::Change(value) => {
                        this.playing = None;
                        this.t = value.start().clamp(0.0, this.duration());
                        cx.notify();
                    }
                    SliderEvent::Release(_) => this.refocus(window, cx),
                },
            ),
        ];
        Self {
            animation,
            focus: cx.focus_handle(),
            t: 0.0,
            duration,
            playing: None,
            looping: true,
            speed: 0,
            backdrop,
            presets,
            custom,
            picker,
            timeline,
            crop,
            params,
            export: None,
            export_form: None,
            _subscriptions: subscriptions,
        }
    }

    fn duration(&self) -> f32 {
        self.duration
    }

    /// After a setting changed: the length again (a setting may change
    /// it), the timeline's end, and the time within it.
    fn settings_changed(&mut self, cx: &mut Context<'_, Self>) {
        let duration = self
            .animation
            .duration(self.params.read(cx).params())
            .max(0.0);
        if duration.to_bits() == self.duration.to_bits() {
            return;
        }
        self.duration = duration;
        self.timeline.update(cx, |timeline, cx| {
            // The slider's builder takes it by value.
            *timeline = std::mem::replace(timeline, SliderState::new()).max(duration);
            cx.notify();
        });
        self.seek(self.t);
    }

    /// Gives the keys back to the player after a control was used.
    fn refocus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    fn toggle_play(&mut self) {
        if self.playing.is_some() {
            self.playing = None;
        } else {
            if self.t >= self.duration() {
                self.t = 0.0;
            }
            self.playing = Some((Instant::now(), self.t));
        }
    }

    fn seek(&mut self, t: f32) {
        self.t = t.clamp(0.0, self.duration());
        if self.playing.is_some() {
            self.playing = Some((Instant::now(), self.t));
        }
    }

    /// Seeks to the frame nearest to `t` and pauses.
    fn step_to(&mut self, t: f32) {
        let fps = fps_f32(self.animation.as_ref());
        self.playing = None;
        self.seek((t * fps).round() / fps);
    }

    /// Steps `frames` frames (negative: back) and pauses.
    fn step_frames(&mut self, frames: f32) {
        self.step_to(self.t + frames / fps_f32(self.animation.as_ref()));
    }

    fn set_speed(&mut self, speed: usize) {
        self.speed = speed;
        // Continue from here at the new speed.
        self.seek(self.t);
    }

    /// The choices of background: the presets, then the custom colour.
    fn choices(&self) -> Vec<Backdrop> {
        let mut choices = self.presets.clone();
        choices.extend(self.custom.map(Backdrop::Color));
        choices
    }

    /// The next background after the one shown (`b`).
    fn cycle_backdrop(&mut self) {
        let choices = self.choices();
        let next = choices
            .iter()
            .position(|b| *b == self.backdrop)
            .map_or(0, |i| (i + 1) % choices.len());
        self.backdrop = choices[next];
    }

    /// What a background is called in the inspector.
    fn name(&self, backdrop: Backdrop) -> &'static str {
        if backdrop == self.presets[0] {
            "Designed"
        } else if Some(backdrop) == self.custom.map(Backdrop::Color) {
            "Custom"
        } else {
            match backdrop {
                Backdrop::Black => "Black",
                Backdrop::White => "White",
                Backdrop::Checkerboard => "Checkerboard",
                Backdrop::Color(_) => "Colour",
            }
        }
    }

    /// Advances the clock while playing.
    fn tick(&mut self) {
        let Some((started, from)) = self.playing else {
            return;
        };
        let duration = self.duration();
        let t = from + started.elapsed().as_secs_f32() * SPEEDS[self.speed].0;
        if t < duration {
            self.t = t;
        } else if self.looping && duration > 0.0 {
            self.t = t % duration;
        } else {
            self.t = duration;
            self.playing = None;
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        // Escape gives the keys back from a focused control.
        if event.keystroke.key == "escape" && !self.focus.is_focused(window) {
            self.refocus(window, cx);
            cx.stop_propagation();
            return;
        }
        // A focused control (a text field, a switch) has the keys.
        if !self.focus.is_focused(window) {
            return;
        }
        let step = if event.keystroke.modifiers.shift {
            fps_f32(self.animation.as_ref())
        } else {
            1.0
        };
        match event.keystroke.key.as_str() {
            "space" => self.toggle_play(),
            "left" => self.step_frames(-step),
            "right" => self.step_frames(step),
            "home" => self.step_to(0.0),
            "end" => self.step_to(self.duration()),
            "l" => self.looping = !self.looping,
            "b" => self.cycle_backdrop(),
            "s" => self.set_speed((self.speed + 1) % SPEEDS.len()),
            "e" => self.open_export(window, cx),
            "c" => self.crop.update(cx, |editor, cx| {
                let on = editor.crop().is_none();
                editor.toggle(on, window, cx);
            }),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The bar below the canvas: play, step, the timeline and the time.
    fn transport(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let animation = self.animation.as_ref();
        let fps = fps_f32(animation);
        let frame = (self.t * fps).round();
        // The frame at the end (of a loop: the first again).
        let last = (self.duration() * fps).round();
        let playing = self.playing.is_some();
        let theme = cx.theme();
        h_flex()
            .flex_none()
            .h(px(TRANSPORT_HEIGHT))
            .px(px(STAGE_PADDING))
            .gap_3()
            .border_t_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("step-back")
                            .ghost()
                            .small()
                            .icon(IconName::StepBack)
                            .tooltip("Previous frame (←)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step_frames(-1.0);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("play")
                            .primary()
                            .small()
                            .icon(if playing {
                                IconName::Pause
                            } else {
                                IconName::Play
                            })
                            .tooltip(if playing {
                                "Pause (Space)"
                            } else {
                                "Play (Space)"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_play();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("step-forward")
                            .ghost()
                            .small()
                            .icon(IconName::StepForward)
                            .tooltip("Next frame (→)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step_frames(1.0);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .child(Slider::new(&self.timeline).accessibility_label("Time")),
            )
            .child(
                h_flex()
                    .flex_none()
                    .min_w(px(232.))
                    .justify_end()
                    .gap_3()
                    .font_family(theme.mono_font_family.clone())
                    .text_sm()
                    .child(format!("{:.2} s / {:.2} s", self.t, self.duration()))
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(format!("{frame} / {last}")),
                    ),
            )
    }

    /// Opens the export dialog with the preview's state: background, crop,
    /// settings and, for a frame, the time shown.
    fn open_export(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.export.is_some() {
            return;
        }
        self.playing = None;
        let animation = self.animation.as_ref();
        let crop = self.crop.read(cx).crop();
        let canvas = animation.canvas();
        let size = crop.map_or((f32::from(canvas.width), f32::from(canvas.height)), |c| {
            (c.width, c.height)
        });
        let program = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| file_stem(animation));
        let context = ExportContext {
            program,
            stem: file_stem(animation),
            fps: animation.fps(),
            looping: animation.looping(),
            duration: self.duration,
            size,
            backdrop: self.backdrop,
            crop,
            set: self.params.read(cx).params().assignments(),
            // The frame shown, as the transport bar counts it.
            at: (self.t * fps_f32(animation)).round() / fps_f32(animation),
        };
        let form = cx.new(|cx| ExportForm::new(context, window, cx));
        self.export_form = Some(cx.subscribe_in(
            &form,
            window,
            |this, _, ExportRequested(spec), window, cx| {
                match ExportJob::start(spec, window, cx, Self::export_progress, Self::export_ended)
                {
                    Ok(job) => this.export = Some(job),
                    Err(error) => window.push_notification(
                        Notification::error(format!("Could not start the export: {error}")),
                        cx,
                    ),
                }
                cx.notify();
            },
        ));
        window.open_dialog(cx, move |dialog, _, cx| {
            let submit = form.clone();
            // The fields' problem shows in the dialog; Export waits for it.
            let invalid = form.read(cx).spec(cx).is_err();
            dialog
                .title("Export")
                .w(px(560.))
                .child(form.clone())
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("export-cancel")
                                .outline()
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("export-start")
                                .primary()
                                .label("Export")
                                .disabled(invalid)
                                .on_click(move |_, window, cx| {
                                    if submit.update(cx, ExportForm::submit) {
                                        window.close_dialog(cx);
                                    }
                                }),
                        ),
                )
        });
    }

    fn export_progress(&mut self, progress: f32, cx: &mut Context<'_, Self>) {
        if let Some(job) = &mut self.export {
            job.progress = progress;
            cx.notify();
        }
    }

    fn export_ended(&mut self, end: JobEnd, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.export = None;
        let note = match end {
            JobEnd::Wrote(path) => Notification::success(format!(
                "Wrote {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ))
            .action(move |_, _, _| {
                let path = path.clone();
                Button::new("export-show")
                    .outline()
                    .xsmall()
                    .label("Show")
                    .on_click(move |_, _, cx| cx.reveal_path(&path))
            }),
            JobEnd::Failed(message) => Notification::error(message)
                .title("Export failed")
                .autohide(false),
            JobEnd::Cancelled => Notification::info("Export cancelled"),
        };
        window.push_notification(note, cx);
        cx.notify();
    }

    /// The running export: its progress and a way to stop it.
    fn export_status(&self, cx: &mut Context<'_, Self>) -> Option<impl IntoElement + use<>> {
        let job = self.export.as_ref()?;
        let muted = cx.theme().muted_foreground;
        let name = job
            .output
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let percent = (job.progress * 100.0).round();
        Some(
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .justify_between()
                        .child(div().text_sm().child("Exporting"))
                        .child(
                            Button::new("export-stop")
                                .ghost()
                                .xsmall()
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, _, _| {
                                    if let Some(job) = &this.export {
                                        job.cancel();
                                    }
                                })),
                        ),
                )
                // One frame reports no progress until it is done.
                .child(
                    Progress::new("export-progress")
                        .value(percent)
                        .loading(job.single),
                )
                .child(
                    h_flex()
                        .justify_between()
                        .text_xs()
                        .text_color(muted)
                        .child(div().truncate().child(name))
                        .child(format!("{percent}%")),
                ),
        )
    }

    /// The panel on the right: what the animation is, its settings,
    /// background, crop and playback, and the shortcuts.
    fn inspector(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let animation = self.animation.as_ref();
        let canvas = animation.canvas();
        let summary = format!(
            "{:.2} s · {} fps · {} × {}{}",
            self.duration,
            animation.fps(),
            f32::from(canvas.width),
            f32::from(canvas.height),
            if animation.looping() {
                " · seamless loop"
            } else {
                ""
            },
        );
        let theme = cx.theme();
        let (muted, border, sidebar) = (theme.muted_foreground, theme.border, theme.sidebar);

        v_flex()
            .id("inspector")
            .flex_none()
            .w(px(INSPECTOR_WIDTH))
            .h_full()
            .border_l_1()
            .border_color(border)
            .bg(sidebar)
            .child(
                v_flex()
                    .p_4()
                    .gap_6()
                    .min_h_full()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child(SharedString::from(
                                                animation.title().to_owned(),
                                            )),
                                    )
                                    .child(
                                        Button::new("export")
                                            .outline()
                                            .small()
                                            .icon(IconName::Download)
                                            .label("Export…")
                                            .tooltip("Export a video or frames (E)")
                                            .disabled(self.export.is_some())
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_export(window, cx);
                                            })),
                                    ),
                            )
                            .child(div().text_xs().text_color(muted).child(summary)),
                    )
                    .children(self.export_status(cx))
                    .when(!self.params.read(cx).is_empty(), |inspector| {
                        inspector.child(self.params.update(cx, |panel, cx| panel.section(cx)))
                    })
                    .child(self.background_section(cx))
                    .child(self.crop.update(cx, |editor, cx| editor.section(cx)))
                    .child(self.playback_section(cx))
                    .child(div().flex_1())
                    .child(shortcuts(cx)),
            )
            .overflow_y_scrollbar()
    }

    fn background_section(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (border, primary, muted) = (theme.border, theme.primary, theme.muted_foreground);
        let radius = theme.radius;
        let mono = theme.mono_font_family.clone();
        let mut row = h_flex().gap_1();
        for (index, backdrop) in self.choices().into_iter().enumerate() {
            let selected = backdrop == self.backdrop;
            row = row.child(
                Button::new(("background", index))
                    .ghost()
                    .small()
                    .selected(selected)
                    .accessibility_label(self.name(backdrop))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.backdrop = backdrop;
                        this.refocus(window, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(18.))
                            .rounded(radius)
                            // The choice in use is outlined in the accent.
                            .border_1()
                            .when(selected, Styled::border_2)
                            .border_color(if selected { primary } else { border })
                            .overflow_hidden()
                            .child(backdrop.element_with_squares(4.5)),
                    ),
            );
        }
        let picker = ColorPicker::new(&self.picker)
            .small()
            .icon(IconName::Palette)
            .anchor(Anchor::TopLeft)
            .accessibility_label("Pick a background colour");
        let value = match self.backdrop {
            Backdrop::Checkerboard => "transparent".to_owned(),
            Backdrop::Black => "#000000".to_owned(),
            Backdrop::White => "#ffffff".to_owned(),
            Backdrop::Color(_) => self.backdrop.to_string(),
        };
        ui::section("Background").child(
            v_flex().gap_1().child(row.child(picker)).child(
                h_flex()
                    .gap_2()
                    .text_xs()
                    .child(self.name(self.backdrop))
                    .child(div().font_family(mono).text_color(muted).child(value)),
            ),
        )
    }

    fn playback_section(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let speeds = ButtonGroup::new("speed")
            .small()
            .children(SPEEDS.iter().enumerate().map(|(i, (_, label))| {
                let selected = i == self.speed;
                Button::new(("speed", i))
                    .label(*label)
                    .min_w(px(44.))
                    .selected(selected)
                    // Filled, so that the speed in use differs from a
                    // hovered one.
                    .map(|button| {
                        if selected {
                            button.primary()
                        } else {
                            button.outline()
                        }
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_speed(i);
                        this.refocus(window, cx);
                        cx.notify();
                    }))
            }));
        ui::section("Playback")
            .child(ui::row("Speed", speeds))
            .child(ui::row(
                "Loop",
                Switch::new("loop")
                    .small()
                    .checked(self.looping)
                    .on_change(cx.listener(|this, value: &bool, window, cx| {
                        this.looping = *value;
                        this.refocus(window, cx);
                        cx.notify();
                    })),
            ))
    }
}

/// `backdrop`, or the preset that looks like it.
fn resolve(presets: &[Backdrop], backdrop: Backdrop) -> Backdrop {
    presets
        .iter()
        .copied()
        .find(|p| looks_alike(*p, backdrop))
        .unwrap_or(backdrop)
}

/// Whether two backgrounds look the same (within a few levels per
/// channel): only one of them is offered.
fn looks_alike(a: Backdrop, b: Backdrop) -> bool {
    match (a.color(), b.color()) {
        (Some(a), Some(b)) => {
            let close = |x: f32, y: f32| (x - y).abs() < 8.0 / 255.0;
            close(a.r, b.r) && close(a.g, b.g) && close(a.b, b.b)
        }
        _ => a == b,
    }
}

/// The keyboard shortcuts, at the foot of the inspector.
fn shortcuts(cx: &App) -> impl IntoElement + use<> {
    let muted = cx.theme().muted_foreground;
    let line = |keys: &[&'static str], what: &'static str| {
        h_flex()
            .gap_2()
            .child(
                h_flex()
                    .w(px(88.))
                    .gap_1()
                    .children(keys.iter().map(|k| match *k {
                        "/" | "+" => div().text_color(muted).child(*k).into_any_element(),
                        _ => Kbd::label(*k).outline().into_any_element(),
                    })),
            )
            .child(div().text_color(muted).child(what))
    };
    ui::section("Shortcuts").child(
        v_flex()
            .gap_1()
            .text_xs()
            .child(line(&["Space"], "Play, pause"))
            .child(line(&["←", "/", "→"], "One frame"))
            .child(line(&["⇧", "+", "←", "/", "→"], "One second"))
            .child(line(&["Home", "/", "End"], "Start, end"))
            .child(line(&["L"], "Loop"))
            .child(line(&["S"], "Speed"))
            .child(line(&["B"], "Background"))
            .child(line(&["C"], "Crop on, off"))
            .child(line(&["E"], "Export"))
            .child(line(&["Esc"], "Keys back from a control")),
    )
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.tick();
        if self.playing.is_some() {
            window.request_animation_frame();
        }
        // The timeline follows the time; setting it sends no event back.
        let t = self.t;
        self.timeline.update(cx, |timeline, cx| {
            if (timeline.value().start() - t).abs() > f32::EPSILON {
                timeline.set_value(t, window, cx);
            }
        });
        let canvas = self.animation.canvas();
        let transport = self.transport(cx);
        let inspector = self.inspector(cx);
        let overlay = self.crop.update(cx, |editor, cx| editor.overlay(cx));

        h_flex()
            .id("player")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.on_key(event, window, cx);
            }))
            // Dragging the crop: on the whole window, so that the drag goes
            // on when the pointer leaves the canvas.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.crop.update(cx, |editor, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        editor.drag_to(event.position, window, cx);
                    } else {
                        editor.end_drag(cx);
                    }
                });
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.crop.update(cx, CropEditor::end_drag)),
            )
            .size_full()
            .items_start()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("stage")
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .p(px(STAGE_PADDING))
                            .bg(cx.theme().muted)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| this.refocus(window, cx)),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex_none()
                                    .w(canvas.width)
                                    .h(canvas.height)
                                    .child(stage(
                                        self.animation.as_ref(),
                                        self.t,
                                        self.backdrop,
                                        Crop::full(canvas),
                                        self.params.read(cx).params(),
                                    ))
                                    .child(overlay),
                            ),
                    )
                    .child(transport),
            )
            .child(inspector)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::rgb;

    #[test]
    fn near_white_looks_like_white() {
        assert!(looks_alike(
            Backdrop::Color(rgb(0x00fa_fafa)),
            Backdrop::White
        ));
        assert!(!looks_alike(
            Backdrop::Color(rgb(0x00e0_e0e0)),
            Backdrop::White
        ));
        assert!(!looks_alike(Backdrop::Checkerboard, Backdrop::White));
    }

    #[test]
    fn resolve_picks_the_preset_that_looks_alike() {
        let designed = Backdrop::Color(rgb(0x00fa_fafa));
        let presets = [designed, Backdrop::Black, Backdrop::Checkerboard];
        assert_eq!(resolve(&presets, Backdrop::White), designed);
        assert_eq!(
            resolve(&presets, Backdrop::Color(rgb(0x0002_0202))),
            Backdrop::Black
        );
        let blue = Backdrop::Color(rgb(0x0022_5588));
        assert_eq!(resolve(&presets, blue), blue);
    }
}
