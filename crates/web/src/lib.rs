//! Plays an animation in the browser: gpui's web platform draws it into a
//! canvas that fills the page, and the page controls the playback through
//! the functions this crate exports to JavaScript (`info`, `status`,
//! `play`, `pause`, `seek`, ...; [`js`]).
//!
//! An animation's `main` calls [`run`] on wasm, where natively it calls
//! `two_reel::main`. The page shows the animation's canvas, centred,
//! on its backdrop; it draws nothing else. Controls are the embedding
//! page's, and the keys work as in the preview: space plays and pauses,
//! left and right step a frame (with shift a second), home and end jump to
//! the ends, `l` toggles looping.
//!
//! Natively the crate is empty: only the wasm build uses it.

#![cfg(target_family = "wasm")]

pub mod js;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::{App, Context, FocusHandle, KeyDownEvent, Window, WindowOptions, div, prelude::*, rgb};
use two_reel::{Animation, Backdrop, Params, frame_count, frame_time, load_fonts, params};
use web_time::Instant;

/// What the page asks the player to do.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Command {
    Play,
    Pause,
    Toggle,
    /// Seek to a time in seconds; keeps playing if it was.
    Seek(f32),
    /// Step this many frames (negative: back) and pause.
    Step(i32),
    Speed(f32),
    Looping(bool),
    Backdrop(Backdrop),
    /// The settings changed ([`js::set`]): the time within the length
    /// again, and draw.
    Redraw,
    /// Show the frame at this time, paused; request `request` hears once
    /// it is on the canvas ([`js::draw_frame`]).
    Frame {
        t: f32,
        request: u64,
    },
}

/// The player's state that the page reads ([`js::status`]).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Status {
    t: f32,
    playing: bool,
    speed: f32,
    looping: bool,
    backdrop: Backdrop,
}

thread_local! {
    /// The running player: set by [`run`]. Browsers run wasm on one thread.
    static PLAYER: RefCell<Option<Handle>> = const { RefCell::new(None) };
    /// Why the player did not start (its fonts, its window): the exported
    /// functions fail with it.
    static FAILED: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Whether the window opened.
    static OPENED: Cell<bool> = const { Cell::new(false) };
    /// Closed once the player opened its window or failed: [`js::ready`]
    /// waits for it. gpui opens the window after the graphics started, well
    /// after `main` returned.
    static STARTING: RefCell<Option<(async_channel::Sender<()>, async_channel::Receiver<()>)>> =
        const { RefCell::new(None) };
}

/// Records why the player did not start, logs it, and ends the start.
fn fail(message: String) {
    js::error(&message);
    FAILED.with_borrow_mut(|failed| *failed = Some(message));
    started();
}

/// Ends the start: wakes [`js::ready`].
fn started() {
    STARTING.with_borrow(|starting| {
        if let Some((sender, _)) = starting {
            sender.close();
        }
    });
}

/// The page's requests for a frame ([`js::draw_frame`]) that wait for
/// their draw.
#[derive(Default)]
struct FrameRequests {
    /// The number of the last request.
    last: Cell<u64>,
    /// Each with where its outcome goes: true once its frame is drawn,
    /// false when a later request replaced it before.
    waiting: RefCell<Vec<(u64, async_channel::Sender<bool>)>>,
}

impl FrameRequests {
    /// A new request: its number, and where its outcome arrives.
    fn add(&self) -> (u64, async_channel::Receiver<bool>) {
        let request = self.last.get() + 1;
        self.last.set(request);
        let (sender, receiver) = async_channel::bounded(1);
        self.waiting.borrow_mut().push((request, sender));
        (request, receiver)
    }

    /// The request never reached the player: nothing will tell it.
    fn forget(&self, request: u64) {
        self.waiting
            .borrow_mut()
            .retain(|(waiting, _)| *waiting != request);
    }

    /// The frame of `request` is drawn: tells it, and the earlier ones
    /// that they were replaced.
    fn drawn(&self, request: u64) {
        self.waiting.borrow_mut().retain(|(waiting, sender)| {
            if *waiting > request {
                return true;
            }
            // The receiver may be gone (the page dropped the promise).
            let _ = sender.try_send(*waiting == request);
            false
        });
    }
}

/// What the exported functions reach of the running player.
struct Handle {
    animation: Rc<dyn Animation>,
    /// The values of the animation's settings, shared with the view.
    params: Rc<RefCell<Params>>,
    commands: async_channel::Sender<Command>,
    status: Rc<RefCell<Status>>,
    frames: Rc<FrameRequests>,
}

/// Plays `animation` in the page: sets up gpui's web platform, loads the
/// animation's fonts and opens the window, the canvas that fills the page.
/// Starts playing at 0 s, looping if the animation loops.
///
/// # Panics
///
/// When called twice: a page has one window, so one player.
pub fn run(animation: impl Animation) {
    gpui_platform::web_init();
    let animation: Rc<dyn Animation> = Rc::new(animation);
    let (commands, received) = async_channel::unbounded();
    STARTING.with_borrow_mut(|starting| *starting = Some(async_channel::bounded(1)));
    let params = Rc::new(RefCell::new(Params::new(animation.params())));
    let status = Rc::new(RefCell::new(Status {
        t: 0.0,
        playing: true,
        speed: 1.0,
        looping: animation.looping(),
        backdrop: animation.backdrop(),
    }));
    let frames = Rc::new(FrameRequests::default());
    PLAYER.with_borrow_mut(|player| {
        assert!(
            player.is_none(),
            "two_reel_web::run: a page plays one animation"
        );
        *player = Some(Handle {
            animation: Rc::clone(&animation),
            params: Rc::clone(&params),
            commands,
            status: Rc::clone(&status),
            frames: Rc::clone(&frames),
        });
    });
    if let Err(error) = params::validate(&animation.params()) {
        fail(format!("the animation's settings: {error:#}"));
        return;
    }
    gpui_platform::single_threaded_web().run(move |cx: &mut App| {
        if let Err(error) = load_fonts(animation.as_ref(), cx.text_system()) {
            fail(format!("{error:#}"));
            return;
        }
        let opened = cx.open_window(WindowOptions::default(), |window, cx| {
            cx.new(|cx| {
                let player = Player::new(animation, params, status, frames, cx);
                window.focus(&player.focus, cx);
                player
            })
        });
        let window = match opened {
            Ok(window) => window,
            Err(error) => {
                fail(format!("opening the player's window: {error:#}"));
                return;
            }
        };
        OPENED.set(true);
        started();
        // The page's commands, applied in gpui's loop, each followed by a
        // redraw.
        cx.spawn(async move |cx| {
            while let Ok(command) = received.recv().await {
                let applied = window.update(cx, |player, window, cx| {
                    player.apply(command);
                    if let Command::Frame { request, .. } = command {
                        player.tell_when_drawn(request, window, cx);
                    }
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        })
        .detach();
    });
}

/// The view: the animation's frame at the current time.
struct Player {
    animation: Rc<dyn Animation>,
    params: Rc<RefCell<Params>>,
    status: Rc<RefCell<Status>>,
    frames: Rc<FrameRequests>,
    /// The frame request the time is of, until its frame is drawn: the
    /// keys wait meanwhile, so that the frame is that time's.
    requested: Option<u64>,
    t: f32,
    /// While playing: when the clock started, and the time it started at.
    playing: Option<(Instant, f32)>,
    speed: f32,
    looping: bool,
    backdrop: Backdrop,
    focus: FocusHandle,
}

impl Player {
    fn new(
        animation: Rc<dyn Animation>,
        params: Rc<RefCell<Params>>,
        status: Rc<RefCell<Status>>,
        frames: Rc<FrameRequests>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let looping = animation.looping();
        let backdrop = animation.backdrop();
        Self {
            animation,
            params,
            status,
            frames,
            requested: None,
            t: 0.0,
            playing: Some((Instant::now(), 0.0)),
            speed: 1.0,
            looping,
            backdrop,
            focus: cx.focus_handle(),
        }
    }

    /// The length with the settings' current values (`set` may change
    /// it).
    fn duration(&self) -> f32 {
        self.animation.duration(&self.params.borrow())
    }

    fn apply(&mut self, command: Command) {
        // From the time now, not the last frame drawn.
        self.tick();
        match command {
            Command::Play => self.play(),
            Command::Pause => self.playing = None,
            Command::Toggle => {
                if self.playing.is_some() {
                    self.playing = None;
                } else {
                    self.play();
                }
            }
            Command::Seek(t) => self.seek(t),
            Command::Step(frames) => self.step(frames),
            Command::Speed(speed) => {
                self.speed = speed;
                // Continue from here at the new speed.
                self.seek(self.t);
            }
            Command::Looping(looping) => self.looping = looping,
            Command::Backdrop(backdrop) => self.backdrop = backdrop,
            // A setting may have changed the length.
            Command::Redraw => self.seek(self.t),
            Command::Frame { t, request } => {
                self.playing = None;
                self.t = t.clamp(0.0, self.duration());
                self.requested = Some(request);
            }
        }
    }

    fn play(&mut self) {
        if self.playing.is_none() {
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

    /// Tells `request` once its frame is on the canvas: from the start of
    /// gpui's next frame, which draws what changed and presents it before
    /// it returns to the browser. The page hears of it only after that (a
    /// promise). Not from `render`: gpui also renders without presenting
    /// (before it dispatches a key or a tap), and its next frame then only
    /// presents. A request that a later one replaced hears from that one.
    fn tell_when_drawn(&self, request: u64, window: &Window, cx: &mut Context<'_, Self>) {
        let player = cx.entity();
        window.on_next_frame(move |_, cx| {
            player.update(cx, |player, _| {
                if player.requested == Some(request) {
                    player.requested = None;
                    player.frames.drawn(request);
                }
            });
        });
    }

    /// Steps `frames` frames from the frame nearest to the time, and pauses.
    fn step(&mut self, frames: i32) {
        let animation = self.animation.as_ref();
        let params = self.params.borrow();
        let last = frame_count(animation, &params).saturating_sub(1);
        // The length of one frame.
        let frame = frame_time(animation, &params, 1);
        let current = if frame > 0.0 {
            (self.t / frame).round()
        } else {
            0.0
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::as_conversions,
            reason = "frame numbers stay far below 2^24"
        )]
        let current = current as i64;
        let index = u32::try_from((current + i64::from(frames)).clamp(0, i64::from(last)))
            .unwrap_or_default();
        let t = frame_time(animation, &params, index);
        drop(params);
        self.playing = None;
        self.t = t;
    }

    /// Advances the clock while playing.
    fn tick(&mut self) {
        let Some((started, from)) = self.playing else {
            return;
        };
        let duration = self.duration();
        let t = from + started.elapsed().as_secs_f32() * self.speed;
        if t < duration {
            self.t = t;
        } else if self.looping && duration > 0.0 {
            self.t = t % duration;
            // Count from the start of this round: turning looping off ends
            // it, and the clock keeps its precision.
            self.playing = Some((Instant::now(), self.t));
        } else {
            self.t = duration;
            self.playing = None;
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<'_, Self>) {
        if self.requested.is_some() {
            return;
        }
        let second = if event.keystroke.modifiers.shift {
            i32::try_from(self.animation.fps()).unwrap_or(i32::MAX)
        } else {
            1
        };
        match event.keystroke.key.as_str() {
            "space" => self.apply(Command::Toggle),
            "left" => self.step(-second),
            "right" => self.step(second),
            "home" => {
                self.playing = None;
                self.t = 0.0;
            }
            "end" => {
                self.playing = None;
                self.t = self.duration();
            }
            "l" => self.looping = !self.looping,
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.tick();
        if self.playing.is_some() {
            window.request_animation_frame();
        }
        *self.status.borrow_mut() = Status {
            t: self.t,
            playing: self.playing.is_some(),
            speed: self.speed,
            looping: self.looping,
            backdrop: self.backdrop,
        };
        let canvas = self.animation.canvas();
        div()
            .id("player")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            // Around the canvas, when the page is larger: the page's own
            // dark grey.
            .bg(rgb(0x001d_2127))
            .child(
                div()
                    .flex_none()
                    .relative()
                    .w(canvas.width)
                    .h(canvas.height)
                    .overflow_hidden()
                    .child(div().absolute().size_full().child(self.backdrop.element()))
                    .child(
                        div()
                            .absolute()
                            .size_full()
                            .child(self.animation.frame(self.t, &self.params.borrow())),
                    ),
            )
    }
}
