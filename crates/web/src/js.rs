//! The functions the page calls, exported with wasm-bindgen. Times are in
//! seconds; `info` and `status` return JSON text.
//!
//! Each fails (throws) before [`crate::run`] has started the player, and
//! when it could not (its fonts, its window).

use serde_json::{Value as Json, json};
use two_reel::{Backdrop, Param, frame_count, params::Kind};
use wasm_bindgen::prelude::*;

use crate::{Command, FAILED, OPENED, PLAYER, STARTING};

/// Resolves once the player opened its window (after the graphics
/// started); fails when it could not (its fonts, its window). The other
/// functions work before, but the player draws nothing yet.
///
/// # Errors
///
/// When the player did not start, or before `main` ran.
#[wasm_bindgen]
pub async fn ready() -> Result<(), JsError> {
    loop {
        if let Some(failed) = FAILED.with_borrow(Clone::clone) {
            return Err(JsError::new(&format!("the player did not start: {failed}")));
        }
        if OPENED.get() {
            return Ok(());
        }
        let receiver = STARTING
            .with_borrow(|starting| starting.as_ref().map(|(_, receiver)| receiver.clone()))
            .ok_or_else(|| JsError::new("the player has not started"))?;
        // Nothing is ever sent: this returns once the start closes it.
        let _ = receiver.recv().await;
    }
}

/// The animation, as JSON: `title`, `duration` and `frames` (the number
/// of frames of a render), both with the settings' current values (`set`
/// may change them), `fps`, `looping`, `width` and `height` (the
/// canvas in logical pixels), `backdrop` (the one it was designed for:
/// `black`, `white`, `checkerboard` or `#rrggbb`) and `params`, its
/// settings: each with `id`, `label`, `kind` (`number`, `color`, `toggle`,
/// `choice`) and `default` as text (as `set` takes it), a number with
/// `min`, `max`, `step` and `unit`, a choice with `options` (`value`,
/// `label`).
///
/// # Errors
///
/// Before the player started.
#[wasm_bindgen]
pub fn info() -> Result<String, JsError> {
    with_player(|player| {
        let animation = player.animation.as_ref();
        let params = player.params.borrow();
        let canvas = animation.canvas();
        json!({
            "title": animation.title(),
            "duration": animation.duration(&params),
            "fps": animation.fps(),
            "frames": frame_count(animation, &params),
            "looping": animation.looping(),
            "width": f32::from(canvas.width),
            "height": f32::from(canvas.height),
            "backdrop": animation.backdrop().to_string(),
            "params": animation.params().iter().map(describe).collect::<Vec<_>>(),
        })
        .to_string()
    })
}

/// A setting for [`info`].
fn describe(param: &Param) -> Json {
    let mut described = json!({
        "id": param.id(),
        "label": param.label(),
        "default": param.default_value().to_string(),
    });
    let kind = match param.kind() {
        Kind::Number {
            min,
            max,
            step,
            unit,
            ..
        } => json!({ "kind": "number", "min": min, "max": max, "step": step, "unit": unit }),
        Kind::Color { .. } => json!({ "kind": "color" }),
        Kind::Toggle { .. } => json!({ "kind": "toggle" }),
        Kind::Choice { options, .. } => json!({
            "kind": "choice",
            "options": options
                .iter()
                .map(|(value, label)| json!({ "value": value, "label": label }))
                .collect::<Vec<_>>(),
        }),
    };
    if let (Json::Object(described), Json::Object(kind)) = (&mut described, kind) {
        described.extend(kind);
    }
    described
}

/// Where the playback is, as JSON: `t`, `playing`, `speed`, `looping` and
/// `backdrop`, as of the last frame drawn, `duration`, the length with the
/// settings' current values, `params`, the settings' values as text by
/// id, and `assignments`, the `id=value` of those that differ from the
/// defaults (the preview's and renderer's `--set`).
///
/// # Errors
///
/// Before the player started.
#[wasm_bindgen]
pub fn status() -> Result<String, JsError> {
    with_player(|player| {
        let status = *player.status.borrow();
        json!({
            "t": status.t,
            "playing": status.playing,
            "speed": status.speed,
            "looping": status.looping,
            "backdrop": status.backdrop.to_string(),
            "duration": player.animation.duration(&player.params.borrow()),
            "params": player
                .params
                .borrow()
                .iter()
                .map(|(param, value)| (param.id().to_owned(), Json::String(value.to_string())))
                .collect::<serde_json::Map<_, _>>(),
            "assignments": player.params.borrow().assignments(),
        })
        .to_string()
    })
}

/// Plays from the current time (from the start, at the end).
///
/// # Errors
///
/// Before the player started.
#[wasm_bindgen]
pub fn play() -> Result<(), JsError> {
    send(Command::Play)
}

/// Pauses.
///
/// # Errors
///
/// Before the player started.
#[wasm_bindgen]
pub fn pause() -> Result<(), JsError> {
    send(Command::Pause)
}

/// Plays when paused, pauses when playing.
///
/// # Errors
///
/// Before the player started.
#[wasm_bindgen]
pub fn toggle() -> Result<(), JsError> {
    send(Command::Toggle)
}

/// Seeks to `t` seconds (clamped to the animation); keeps playing if it
/// was.
///
/// # Errors
///
/// Before the player started, or for a time that is not a number.
#[wasm_bindgen]
pub fn seek(t: f32) -> Result<(), JsError> {
    if !t.is_finite() {
        return Err(JsError::new("seek: the time is not a number"));
    }
    send(Command::Seek(t))
}

/// Steps `frames` frames from the nearest frame (negative: back) and
/// pauses.
///
/// # Errors
///
/// Before the player started.
#[wasm_bindgen]
pub fn step(frames: i32) -> Result<(), JsError> {
    send(Command::Step(frames))
}

/// Pauses and shows the frame at `t` seconds (clamped to the animation).
/// Resolves once that frame is on the canvas, before the browser shows
/// it: what the page does next, without waiting for anything else, reads
/// this frame from the canvas (an export of the frames). The browser draws
/// frames only while the page is visible. Until then the player's keys
/// wait; the page's other functions (`seek`, `play`, ...) still change the
/// time, so the page calls none of them meanwhile.
///
/// # Errors
///
/// Before the player started, for a time that is not a number, or when
/// another `drawFrame` replaced this one before its frame was drawn.
#[wasm_bindgen(js_name = drawFrame)]
pub async fn draw_frame(t: f32) -> Result<(), JsError> {
    if !t.is_finite() {
        return Err(JsError::new("drawFrame: the time is not a number"));
    }
    let (request, drawn) = with_player(|player| player.frames.add())?;
    if let Err(error) = send(Command::Frame { t, request }) {
        with_player(|player| player.frames.forget(request))?;
        return Err(error);
    }
    match drawn.recv().await {
        Ok(true) => Ok(()),
        Ok(false) => Err(JsError::new(
            "drawFrame: replaced by a later drawFrame before its frame was drawn",
        )),
        // The player keeps the other end as long as the request waits.
        Err(_) => Err(JsError::new("drawFrame: the request was dropped")),
    }
}

/// Sets the playback speed: 1 is real time, 0.1 slow motion.
///
/// # Errors
///
/// Before the player started, or for a speed that is not above 0.
#[wasm_bindgen(js_name = setSpeed)]
pub fn set_speed(speed: f32) -> Result<(), JsError> {
    if !(speed.is_finite() && speed > 0.0) {
        return Err(JsError::new("setSpeed: the speed must be above 0"));
    }
    send(Command::Speed(speed))
}

/// Turns looping on or off.
///
/// # Errors
///
/// Before the player started.
#[wasm_bindgen(js_name = setLooping)]
pub fn set_looping(looping: bool) -> Result<(), JsError> {
    send(Command::Looping(looping))
}

/// Sets the backdrop: `designed` (the animation's own), `black`, `white`,
/// `checkerboard` or `#rrggbb`.
///
/// # Errors
///
/// Before the player started, or for another value.
#[wasm_bindgen(js_name = setBackdrop)]
pub fn set_backdrop(backdrop: &str) -> Result<(), JsError> {
    let backdrop = if backdrop == "designed" {
        with_player(|player| player.animation.backdrop())?
    } else {
        backdrop
            .parse::<Backdrop>()
            .map_err(|error| JsError::new(&format!("setBackdrop: {error}")))?
    };
    send(Command::Backdrop(backdrop))
}

/// Sets a setting from `id=value`, as the preview's `--set` takes it, and
/// draws again.
///
/// # Errors
///
/// Before the player started, or when the animation has no such setting or
/// it does not take the value.
#[wasm_bindgen]
pub fn set(assignment: &str) -> Result<(), JsError> {
    with_player(|player| player.params.borrow_mut().assign(assignment))?
        .map_err(|error| JsError::new(&format!("set: {error:#}")))?;
    send(Command::Redraw)
}

/// Every setting back to its default.
///
/// # Errors
///
/// Before the player started.
#[wasm_bindgen(js_name = resetSettings)]
pub fn reset_settings() -> Result<(), JsError> {
    with_player(|player| player.params.borrow_mut().reset())?;
    send(Command::Redraw)
}

/// Logs an error on the browser's console.
pub(crate) fn error(message: &str) {
    log(&format!("two-reel-web: {message}"));
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn log(message: &str);
}

fn with_player<T>(f: impl FnOnce(&crate::Handle) -> T) -> Result<T, JsError> {
    if let Some(failed) = FAILED.with_borrow(Clone::clone) {
        return Err(JsError::new(&format!("the player did not start: {failed}")));
    }
    PLAYER.with_borrow(|player| {
        player
            .as_ref()
            .map(f)
            .ok_or_else(|| JsError::new("the player has not started"))
    })
}

fn send(command: Command) -> Result<(), JsError> {
    with_player(|player| player.commands.try_send(command).is_ok())?
        .then_some(())
        .ok_or_else(|| JsError::new("the player has stopped"))
}
