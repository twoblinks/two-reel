//! The preview's look: gpui-kit's components in a dark theme with the
//! colours of `assets/theme.json`, and small layout
//! pieces the panels share.

use std::{borrow::Cow, rc::Rc};

use anyhow::Context as _;
use gpui::{
    App, AssetSource, Div, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
};
use gpui_kit::component::{ActiveTheme as _, Theme, ThemeConfig, v_flex};

const THEME: &str = include_str!("../assets/theme.json");

/// The width of the inspector on the right.
pub(crate) const INSPECTOR_WIDTH: f32 = 288.0;
/// The height of the transport bar below the canvas.
pub(crate) const TRANSPORT_HEIGHT: f32 = 52.0;
/// The space around the canvas.
pub(crate) const STAGE_PADDING: f32 = 16.0;

// The Lucide icons the preview uses beyond the components' own.
gpui_kit::assets::icon_assets!(ExtraIcons, [Download, Palette, StepBack, StepForward]);

/// gpui-kit's icons and the preview's extras (`ExtraIcons`).
#[derive(Clone, Copy, Debug)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// Initializes gpui-kit and applies the two-reel theme.
///
/// # Errors
///
/// When the theme does not parse.
pub fn init(cx: &mut App) -> anyhow::Result<()> {
    gpui_kit::init(cx);
    let config: ThemeConfig = serde_json::from_str(THEME).context("parsing the UI theme")?;
    let config = Rc::new(config);
    Theme::update(cx, |theme| theme.apply_config(&config));
    Ok(())
}

/// A section's title.
fn section_title(title: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(title.into())
}

/// A section of the inspector: a title above its content.
pub(crate) fn section(title: impl Into<SharedString>) -> Div {
    v_flex().gap_2().child(section_title(title))
}

/// A section whose title row ends with a control (a switch, Reset).
pub(crate) fn section_with(title: impl Into<SharedString>, trailing: impl IntoElement) -> Div {
    v_flex().gap_2().child(
        gpui_kit::component::h_flex()
            .justify_between()
            .child(section_title(title))
            .child(trailing),
    )
}

/// The width of a row's control: a slider and its readout, or a select.
pub(crate) const CONTROL_WIDTH: f32 = 168.0;
/// The width of a slider's readout.
const READOUT_WIDTH: f32 = 48.0;

/// A value shown next to its control: small, monospaced, muted, at the
/// trailing edge.
pub(crate) fn readout(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .w(px(READOUT_WIDTH))
        .flex_none()
        .text_xs()
        .text_right()
        .font_family(cx.theme().mono_font_family.clone())
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// A slider with its value, `CONTROL_WIDTH` wide.
pub(crate) fn slider_control(
    slider: impl IntoElement,
    value: impl Into<SharedString>,
    cx: &App,
) -> Div {
    gpui_kit::component::h_flex()
        .w(px(CONTROL_WIDTH))
        .gap_2()
        .child(div().flex_1().child(slider))
        .child(readout(value, cx))
}

/// A row of a section: a label at the start, the control at the end.
pub(crate) fn row(label: impl Into<SharedString>, control: impl IntoElement) -> Div {
    gpui_kit::component::h_flex()
        .min_h(px(28.))
        .justify_between()
        .gap_2()
        .child(div().text_sm().child(label.into()))
        .child(control)
}
