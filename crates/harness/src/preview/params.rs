//! The animation's settings in the inspector: one control per setting
//! (`crate::params`), and a reset to the defaults.

use gpui::{
    ClipboardItem, Context, Entity, EventEmitter, IntoElement, Rgba, SharedString, Subscription,
    Window, div, prelude::*, px,
};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IndexPath, Sizable as _,
    button::{Button, ButtonVariants as _},
    color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
    h_flex,
    select::{Select, SelectEvent, SelectState},
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
    v_flex,
};

use crate::{
    Params, Value,
    params::{Kind, Param},
    ui,
};

/// Sent when a value changed.
pub(super) struct ParamsChanged;

/// The retained state of a setting's control.
enum Control {
    Number(Entity<SliderState>),
    Color(Entity<ColorPickerState>),
    Toggle,
    Choice(Entity<SelectState<Vec<SharedString>>>),
}

pub(super) struct ParamsPanel {
    params: Params,
    controls: Vec<Control>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ParamsChanged> for ParamsPanel {}

impl ParamsPanel {
    pub(super) fn new(params: Params, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let mut controls = Vec::new();
        let mut subscriptions = Vec::new();
        let declared: Vec<Param> = params.iter().map(|(p, _)| p.clone()).collect();
        for param in declared {
            // Owned: the controls' callbacks keep it.
            let id = param.id().to_owned();
            let control = match *param.kind() {
                Kind::Number { min, max, step, .. } => {
                    let value = params.number(&id);
                    let slider = cx.new(|_| {
                        SliderState::new()
                            .min(min)
                            .max(max)
                            .step(step)
                            .default_value(value)
                    });
                    subscriptions.push(cx.subscribe(
                        &slider,
                        move |this, _, event: &SliderEvent, cx| {
                            let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
                            this.set(&id, Value::Number(v.start()), cx);
                        },
                    ));
                    Control::Number(slider)
                }
                Kind::Color { .. } => {
                    let value = params.color(&id);
                    let picker =
                        cx.new(|cx| ColorPickerState::new(window, cx).default_value(value));
                    subscriptions.push(cx.subscribe(
                        &picker,
                        move |this, _, event: &ColorPickerEvent, cx| {
                            if let ColorPickerEvent::Change(Some(color)) = event {
                                // Settings' colours are opaque.
                                let color = Rgba {
                                    a: 1.0,
                                    ..(*color).into()
                                };
                                this.set(&id, Value::Color(color), cx);
                            }
                        },
                    ));
                    Control::Color(picker)
                }
                Kind::Toggle { .. } => Control::Toggle,
                Kind::Choice { options, .. } => {
                    let selected = params.choice(&id);
                    let labels: Vec<SharedString> =
                        options.iter().map(|(_, label)| (*label).into()).collect();
                    let index = options.iter().position(|(v, _)| *v == selected);
                    let select = cx
                        .new(|cx| SelectState::new(labels, index.map(IndexPath::new), window, cx));
                    subscriptions.push(cx.subscribe(
                        &select,
                        move |this, state, _: &SelectEvent<Vec<SharedString>>, cx| {
                            if let Some(index) = state.read(cx).selected_index(cx)
                                && let Some((value, _)) = options.get(index.row)
                            {
                                this.set(&id, Value::Choice(value), cx);
                            }
                        },
                    ));
                    Control::Choice(select)
                }
            };
            controls.push(control);
        }
        Self {
            params,
            controls,
            _subscriptions: subscriptions,
        }
    }

    /// The values.
    pub(super) fn params(&self) -> &Params {
        &self.params
    }

    /// Sets a value from a control; the controls only offer values the
    /// setting takes, so a refusal is ignored.
    fn set(&mut self, id: &str, value: Value, cx: &mut Context<'_, Self>) {
        if self.params.set(id, value).is_ok() {
            cx.emit(ParamsChanged);
            cx.notify();
        }
    }

    /// Every setting back to its default, controls included.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.params.reset();
        let declared: Vec<Param> = self.params.iter().map(|(p, _)| p.clone()).collect();
        for (control, param) in self.controls.iter().zip(&declared) {
            let id = param.id();
            match control {
                Control::Number(slider) => {
                    let n = self.params.number(id);
                    slider.update(cx, |s, cx| s.set_value(n, window, cx));
                }
                Control::Color(picker) => {
                    let c = self.params.color(id);
                    picker.update(cx, |p, cx| p.set_value(c, window, cx));
                }
                Control::Choice(select) => {
                    let selected = self.params.choice(id);
                    if let Kind::Choice { options, .. } = param.kind() {
                        let index = options.iter().position(|(v, _)| *v == selected);
                        select.update(cx, |s, cx| {
                            s.set_selected_index(index.map(IndexPath::new), window, cx);
                        });
                    }
                }
                // The switch reads the value when it renders.
                Control::Toggle => {}
            }
        }
        cx.emit(ParamsChanged);
        cx.notify();
    }

    /// The inspector's section; nothing when the animation has no settings.
    pub(super) fn section(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let assignments = self.params.assignments();
        let mut rows = v_flex().gap_2();
        let declared: Vec<Param> = self.params.iter().map(|(p, _)| p.clone()).collect();
        for (index, (param, control)) in declared.iter().zip(&self.controls).enumerate() {
            let id = param.id().to_owned();
            let element = match control {
                Control::Number(slider) => {
                    let unit = match param.kind() {
                        Kind::Number { unit, .. } => *unit,
                        _ => "",
                    };
                    ui::slider_control(
                        Slider::new(slider).accessibility_label(param.label()),
                        format!("{}{unit}", Value::Number(self.params.number(&id))),
                        cx,
                    )
                    .into_any_element()
                }
                Control::Color(picker) => h_flex()
                    .gap_2()
                    .child(ui::readout(
                        Value::Color(self.params.color(&id)).to_string(),
                        cx,
                    ))
                    .child(
                        ColorPicker::new(picker)
                            .small()
                            .accessibility_label(param.label()),
                    )
                    .into_any_element(),
                Control::Choice(select) => div()
                    .w(px(ui::CONTROL_WIDTH))
                    .child(Select::new(select).small())
                    .into_any_element(),
                Control::Toggle => Switch::new(("param", index))
                    .small()
                    .checked(self.params.toggle(&id))
                    .on_change(cx.listener(move |this, value: &bool, _, cx| {
                        this.set(&id, Value::Toggle(*value), cx);
                    }))
                    .into_any_element(),
            };
            rows = rows.child(ui::row(param.label(), element));
        }
        let reset = Button::new("params-reset")
            .ghost()
            .xsmall()
            .label("Reset")
            .tooltip("Every setting back to its default")
            .disabled(assignments.is_empty())
            .on_click(cx.listener(|this, _, window, cx| this.reset(window, cx)));
        let section = ui::section_with("Settings", reset).child(rows);
        if assignments.is_empty() {
            return section;
        }
        // The changed settings as the command line takes them.
        let arguments: Vec<String> = assignments
            .iter()
            .map(|a| format!("--set {}", shlex::try_quote(a).unwrap_or_else(|_| a.into())))
            .collect();
        let copied = arguments.join(" ");
        let (muted, mono) = (
            cx.theme().muted_foreground,
            cx.theme().mono_font_family.clone(),
        );
        section.child(
            h_flex()
                .justify_between()
                .items_start()
                .gap_2()
                .child(
                    // One unbroken piece per argument; the row wraps
                    // between them.
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .gap_x_2()
                        .text_xs()
                        .font_family(mono)
                        .text_color(muted)
                        .children(
                            arguments
                                .into_iter()
                                .map(|argument| div().whitespace_nowrap().child(argument)),
                        ),
                )
                .child(
                    Button::new("params-copy")
                        .flex_none()
                        .ghost()
                        .xsmall()
                        .label("Copy")
                        .tooltip("Copy the --set arguments for render, frame and preview")
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                        }),
                ),
        )
    }

    /// Whether the animation has settings at all.
    pub(super) fn is_empty(&self) -> bool {
        self.controls.is_empty()
    }
}
