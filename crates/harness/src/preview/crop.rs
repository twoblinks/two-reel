//! The crop editor: a rectangle over the canvas to move and resize with
//! the pointer, and its section of the inspector (on and off, aspect ratio,
//! zoom, the numbers).

use std::{cell::Cell, rc::Rc};

use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, Div, Entity, EventEmitter, IntoElement,
    MouseButton, MouseDownEvent, Pixels, Point, SharedString, Size, Stateful, Subscription, Window,
    canvas, div, prelude::*, px,
};
use gpui_kit::component::{
    ActiveTheme as _, IndexPath, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{InputEvent, InputState, NumberInput},
    select::{Select, SelectEvent, SelectState},
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
    v_flex,
};

use crate::{
    crop::{Aspect, Crop, Grip, MIN_SIDE, drag},
    ui,
};

/// The side of a resize handle.
const HANDLE: f32 = 10.0;
/// The side of a handle's hit area, around the visible square.
const HANDLE_HIT: f32 = 18.0;
/// How far the pointer moves before a press outside the crop draws a new
/// one: a click with a little jitter keeps the crop.
const NEW_AFTER: f32 = 3.0;
/// The largest zoom the slider offers.
const MAX_ZOOM: f32 = 4.0;

/// Sent when the crop changed, or was turned on or off.
pub(super) struct CropChanged {
    /// Whether the player should take the keys back: not while typing in
    /// the crop's fields.
    pub(super) refocus: bool,
}

pub(super) struct CropEditor {
    canvas: Size<Pixels>,
    /// The crop, while cropping is on.
    crop: Option<Crop>,
    /// The crop to come back to when cropping is turned on again.
    last: Crop,
    /// Index into `Aspect::ALL`.
    aspect: usize,
    aspect_select: Entity<SelectState<Vec<SharedString>>>,
    /// x, y, width, height.
    fields: [Entity<InputState>; 4],
    zoom: Entity<SliderState>,
    drag: Option<Drag>,
    /// Where the canvas was painted, for mapping the pointer to it.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Set while the editor writes into its own fields and slider, so that
    /// their events do not come back as edits.
    syncing: bool,
    _subscriptions: Vec<Subscription>,
}

struct Drag {
    grip: Grip,
    start: Crop,
    from: (f32, f32),
    /// Whether the pointer has moved far enough to draw a new crop.
    started: bool,
}

impl EventEmitter<CropChanged> for CropEditor {}

impl CropEditor {
    pub(super) fn new(
        canvas: Size<Pixels>,
        start: Option<Crop>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let full = Crop::full(canvas);
        let crop = start.map(|c| c.clamped(canvas));
        let last = crop.unwrap_or_else(|| full.zoomed(1.25, canvas));
        let labels: Vec<SharedString> = Aspect::ALL.iter().map(|a| a.label().into()).collect();
        // The offered ratio the starting crop has (the canvas's first), or
        // free.
        let ratio = last.width / last.height;
        let aspect = (1..Aspect::ALL.len())
            .find(|i| {
                Aspect::ALL[*i]
                    .ratio(canvas)
                    .is_some_and(|r| (r - ratio).abs() < 0.01)
            })
            .unwrap_or(0);
        let aspect_select =
            cx.new(|cx| SelectState::new(labels, Some(IndexPath::new(aspect)), window, cx));
        let field = |window: &mut Window, cx: &mut Context<'_, Self>| {
            cx.new(|cx| InputState::new(window, cx).step(1.0).min(0.0))
        };
        let fields = [
            field(window, cx),
            field(window, cx),
            field(window, cx),
            field(window, cx),
        ];
        let zoom = cx.new(|_| {
            SliderState::new()
                .min(1.0)
                .max(MAX_ZOOM)
                .step(0.05)
                .default_value(1.0)
        });

        let mut subscriptions = vec![
            cx.subscribe_in(
                &aspect_select,
                window,
                |this, state, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                    if let Some(index) = state.read(cx).selected_index(cx) {
                        this.set_aspect(index.row, window, cx);
                    }
                },
            ),
            cx.subscribe_in(&zoom, window, |this, _, event: &SliderEvent, window, cx| {
                if this.syncing {
                    return;
                }
                // The slider keeps the keys while it changes (arrow keys
                // step it), and gives them back when released.
                let (value, release) = match event {
                    SliderEvent::Change(value) => (value, false),
                    SliderEvent::Release(value) => (value, true),
                };
                if let Some(crop) = this.crop {
                    let zoomed = crop.zoomed(value.start(), this.canvas).clamped(this.canvas);
                    this.crop = Some(zoomed);
                    this.last = zoomed;
                    this.sync(window, cx);
                    Self::changed(release, cx);
                }
            }),
        ];
        for (index, field) in fields.iter().enumerate() {
            subscriptions.push(cx.subscribe_in(
                field,
                window,
                move |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change if !this.syncing => this.typed(index, window, cx),
                    // Show what the typing came to.
                    InputEvent::Blur | InputEvent::PressEnter { .. } => this.sync(window, cx),
                    _ => {}
                },
            ));
        }
        let mut editor = Self {
            canvas,
            crop,
            last,
            aspect,
            aspect_select,
            fields,
            zoom,
            drag: None,
            bounds: Rc::default(),
            syncing: false,
            _subscriptions: subscriptions,
        };
        editor.sync(window, cx);
        editor
    }

    fn changed(refocus: bool, cx: &mut Context<'_, Self>) {
        cx.emit(CropChanged { refocus });
        cx.notify();
    }

    /// The crop while cropping is on.
    pub(super) fn crop(&self) -> Option<Crop> {
        self.crop
    }

    fn ratio(&self) -> Option<f32> {
        Aspect::ALL[self.aspect].ratio(self.canvas)
    }

    fn shown(&self) -> Crop {
        self.crop.unwrap_or(self.last)
    }

    /// Turns cropping on (with the last crop) or off.
    pub(super) fn toggle(&mut self, on: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        if on == self.crop.is_some() {
            return;
        }
        self.crop = on.then_some(self.last);
        self.sync(window, cx);
        Self::changed(true, cx);
    }

    fn set(&mut self, crop: Crop, window: &mut Window, cx: &mut Context<'_, Self>) {
        let crop = crop.clamped(self.canvas);
        self.crop = Some(crop);
        self.last = crop;
        self.sync(window, cx);
        Self::changed(true, cx);
    }

    fn set_aspect(&mut self, index: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.aspect = index.min(Aspect::ALL.len() - 1);
        if let (Some(ratio), Some(crop)) = (self.ratio(), self.crop) {
            self.set(crop.with_ratio(ratio, self.canvas), window, cx);
        }
        cx.notify();
    }

    /// The fields after typing in field `index` (x, y, width, height):
    /// the crop they give, without rewriting the field being typed in.
    /// With a locked ratio, a typed width sets the height and the other way
    /// round. A size below the smallest crop waits for more digits.
    fn typed(&mut self, index: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut values = [0.0_f32; 4];
        for (value, field) in values.iter_mut().zip(&self.fields) {
            match field.read(cx).value().trim().parse::<f32>() {
                Ok(v) if v.is_finite() => *value = v,
                _ => return,
            }
        }
        let [x, y, mut width, mut height] = values;
        if (index == 2 && width < MIN_SIDE) || (index == 3 && height < MIN_SIDE) {
            return;
        }
        if let Some(ratio) = self.ratio() {
            match index {
                2 => height = width / ratio,
                3 => width = height * ratio,
                _ => {}
            }
        }
        let crop = Crop {
            x,
            y,
            width,
            height,
        }
        .clamped(self.canvas);
        self.crop = Some(crop);
        self.last = crop;
        // The other fields show what the typing came to; the one typed in
        // keeps its text (and the keys: the typing goes on).
        self.sync_except(Some(index), window, cx);
        Self::changed(false, cx);
    }

    /// Writes the crop into the fields and the zoom slider.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.sync_except(None, window, cx);
    }

    /// `sync`, leaving out field `skip`.
    fn sync_except(
        &mut self,
        skip: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let crop = self.shown();
        let values = [crop.x, crop.y, crop.width, crop.height];
        self.syncing = true;
        for (index, (field, value)) in self.fields.iter().zip(values).enumerate() {
            if Some(index) == skip {
                continue;
            }
            let text = format!("{}", value.round());
            field.update(cx, |state, cx| {
                if state.value() != text {
                    state.set_value(text, window, cx);
                }
            });
        }
        let zoom = crop.zoom(self.canvas).clamp(1.0, MAX_ZOOM);
        self.zoom
            .update(cx, |slider, cx| slider.set_value(zoom, window, cx));
        self.syncing = false;
    }

    /// The pointer in canvas coordinates.
    fn to_canvas(&self, position: Point<Pixels>) -> (f32, f32) {
        let origin = self.bounds.get().origin;
        (
            f32::from(position.x - origin.x),
            f32::from(position.y - origin.y),
        )
    }

    fn start_drag(&mut self, grip: Grip, position: Point<Pixels>, cx: &mut Context<'_, Self>) {
        let Some(start) = self.crop else {
            return;
        };
        self.drag = Some(Drag {
            grip,
            start,
            from: self.to_canvas(position),
            started: grip != Grip::New,
        });
        cx.notify();
    }

    /// Follows the pointer while dragging; false when not dragging.
    pub(super) fn drag_to(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let to = self.to_canvas(position);
        let Some(d) = &mut self.drag else {
            return false;
        };
        if !d.started {
            if (to.0 - d.from.0).hypot(to.1 - d.from.1) < NEW_AFTER {
                return true;
            }
            d.started = true;
        }
        let crop = drag(d.start, d.grip, d.from, to, self.ratio(), self.canvas);
        self.set(crop, window, cx);
        true
    }

    pub(super) fn end_drag(&mut self, cx: &mut Context<'_, Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// The editor over the canvas: the area outside the crop dimmed, its
    /// outline, thirds while dragging, and handles. Nothing while cropping
    /// is off.
    pub(super) fn overlay(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let bounds = self.bounds.clone();
        let root = div()
            .id("crop-overlay")
            .absolute()
            .top_0()
            .left_0()
            .w(self.canvas.width)
            .h(self.canvas.height)
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            );
        let Some(crop) = self.crop else {
            return root;
        };
        let theme = cx.theme();
        let (dim, ring) = (theme.overlay, theme.ring);
        let (cw, ch) = (f32::from(self.canvas.width), f32::from(self.canvas.height));
        let rect = |x: f32, y: f32, w: f32, h: f32| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w.max(0.0)))
                .h(px(h.max(0.0)))
        };
        let (right, bottom) = (crop.x + crop.width, crop.y + crop.height);
        let mut root = root
            .cursor(CursorStyle::Crosshair)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let (x, y) = this.to_canvas(event.position);
                    let inside = (crop.x..=right).contains(&x) && (crop.y..=bottom).contains(&y);
                    this.start_drag(
                        if inside { Grip::Move } else { Grip::New },
                        event.position,
                        cx,
                    );
                }),
            )
            // Dimmed outside: above, below, left, right.
            .child(rect(0.0, 0.0, cw, crop.y).bg(dim))
            .child(rect(0.0, bottom, cw, ch - bottom).bg(dim))
            .child(rect(0.0, crop.y, crop.x, crop.height).bg(dim))
            .child(rect(right, crop.y, cw - right, crop.height).bg(dim))
            .child(
                rect(crop.x, crop.y, crop.width, crop.height)
                    .cursor(match self.drag {
                        Some(Drag {
                            grip: Grip::Move, ..
                        }) => CursorStyle::ClosedHand,
                        _ => CursorStyle::OpenHand,
                    })
                    .border_1()
                    .border_color(ring),
            );
        if self.drag.is_some() {
            for f in [1.0 / 3.0, 2.0 / 3.0] {
                root = root
                    .child(
                        rect(crop.x + crop.width * f, crop.y, 1.0, crop.height)
                            .bg(ring.opacity(0.5)),
                    )
                    .child(
                        rect(crop.x, crop.y + crop.height * f, crop.width, 1.0)
                            .bg(ring.opacity(0.5)),
                    );
            }
        }
        self.handles(root, crop, cx)
    }

    /// The resize handles on the crop: the corners, and with a free ratio
    /// the middles of the edges.
    fn handles(
        &self,
        mut root: Stateful<Div>,
        crop: Crop,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let (ring, handle) = (theme.ring, theme.foreground);
        let rect = |x: f32, y: f32, w: f32, h: f32| {
            div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
        };
        let locked = self.ratio().is_some();
        // Where on the crop, as fractions of its width and height: the
        // corners first, then the middles of the edges.
        let places: [(u8, u8); 8] = [
            (0, 0),
            (2, 0),
            (0, 2),
            (2, 2),
            (1, 0),
            (1, 2),
            (0, 1),
            (2, 1),
        ];
        for (index, (fx, fy)) in places.into_iter().enumerate() {
            // A locked ratio is kept by the corners alone.
            if locked && index >= 4 {
                continue;
            }
            let x = crop.x + crop.width * f32::from(fx) / 2.0;
            let y = crop.y + crop.height * f32::from(fy) / 2.0;
            let grip = Grip::Resize {
                left: fx == 0,
                right: fx == 2,
                top: fy == 0,
                bottom: fy == 2,
            };
            let cursor = match (fx, fy) {
                (0, 0) | (2, 2) => CursorStyle::ResizeUpLeftDownRight,
                (0, 2) | (2, 0) => CursorStyle::ResizeUpRightDownLeft,
                (1, _) => CursorStyle::ResizeUpDown,
                _ => CursorStyle::ResizeLeftRight,
            };
            root = root.child(
                // A larger, invisible hit area around the visible square.
                rect(
                    x - HANDLE_HIT / 2.0,
                    y - HANDLE_HIT / 2.0,
                    HANDLE_HIT,
                    HANDLE_HIT,
                )
                .id(("crop-handle", index))
                .flex()
                .items_center()
                .justify_center()
                .cursor(cursor)
                .child(
                    div()
                        .size(px(HANDLE))
                        .bg(handle)
                        .border_1()
                        .border_color(ring),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.start_drag(grip, event.position, cx);
                    }),
                ),
            );
        }
        root
    }

    /// The inspector's section.
    pub(super) fn section(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let on = self.crop.is_some();
        let switch = Switch::new("crop")
            .small()
            .checked(on)
            .on_change(cx.listener(|this, value: &bool, window, cx| {
                this.toggle(*value, window, cx);
            }));
        let section = ui::section_with("Crop", switch);
        if !on {
            return section;
        }
        let crop = self.shown();
        let muted = cx.theme().muted_foreground;
        let mono = cx.theme().mono_font_family.clone();
        let field = |index: usize, label: &'static str| {
            div().flex_1().child(
                NumberInput::new(&self.fields[index])
                    .small()
                    .stepper(false)
                    .accessibility_label(label)
                    .prefix(div().text_xs().text_color(muted).child(label)),
            )
        };
        let argument = format!("--crop {crop}");
        let copied = argument.clone();
        section
            .child(ui::row(
                "Aspect",
                div()
                    .w(px(ui::CONTROL_WIDTH))
                    .child(Select::new(&self.aspect_select).small()),
            ))
            .child(ui::row(
                "Zoom",
                ui::slider_control(
                    Slider::new(&self.zoom).accessibility_label("Zoom"),
                    format!("{:.2}×", crop.zoom(self.canvas)),
                    cx,
                ),
            ))
            .child(
                v_flex()
                    .gap_2()
                    .child(h_flex().gap_2().child(field(0, "X")).child(field(1, "Y")))
                    .child(h_flex().gap_2().child(field(2, "W")).child(field(3, "H"))),
            )
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_family(mono)
                            .text_color(muted)
                            .truncate()
                            .child(argument),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .child(
                                Button::new("crop-copy")
                                    .ghost()
                                    .xsmall()
                                    .label("Copy")
                                    .tooltip("Copy the --crop argument for render and frame")
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copied.clone(),
                                        ));
                                    }),
                            )
                            .child(
                                Button::new("crop-reset")
                                    .ghost()
                                    .xsmall()
                                    .label("Reset")
                                    .tooltip("The whole canvas")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let full = Crop::full(this.canvas);
                                        this.aspect = 1;
                                        this.aspect_select.update(cx, |select, cx| {
                                            select.set_selected_index(
                                                Some(IndexPath::new(1)),
                                                window,
                                                cx,
                                            );
                                        });
                                        this.set(full, window, cx);
                                    })),
                            ),
                    ),
            )
    }
}
