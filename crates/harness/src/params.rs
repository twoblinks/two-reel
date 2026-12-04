//! Settings of an animation (its colours, sizes, timing): declared by the
//! animation ([`crate::Animation::params`]), shown as controls in the
//! preview's inspector, set on the command line with `--set id=value`, and
//! passed to [`crate::Animation::frame`].

use std::{borrow::Cow, fmt, ops::RangeInclusive};

use anyhow::{Context as _, bail, ensure};
use gpui::{Rgba, rgb};
use two_reel_motion::{Beat, Beats};

/// A setting an animation offers: its id (for `--set`), a label for the
/// inspector and what kind of value it takes, with its default.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    id: Cow<'static, str>,
    label: Cow<'static, str>,
    kind: Kind,
}

/// The kinds of values, with their defaults.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A number in a range, shown as a slider.
    Number {
        default: f32,
        min: f32,
        max: f32,
        step: f32,
        /// Shown after the value (`"×"`, `"%"`, `" px"`).
        unit: &'static str,
    },
    /// An opaque colour.
    Color { default: Rgba },
    /// On or off.
    Toggle { default: bool },
    /// One of a few options: (value, label).
    Choice {
        default: &'static str,
        options: &'static [(&'static str, &'static str)],
    },
}

impl Param {
    /// A number in `range`, in steps of a hundredth of it.
    #[must_use]
    pub fn number(
        id: impl Into<Cow<'static, str>>,
        label: impl Into<Cow<'static, str>>,
        default: f32,
        range: RangeInclusive<f32>,
    ) -> Self {
        let (min, max) = range.into_inner();
        Self {
            id: id.into(),
            label: label.into(),
            kind: Kind::Number {
                default,
                min,
                max,
                step: (max - min) / 100.0,
                unit: "",
            },
        }
    }

    /// The step of a number (no effect on other kinds).
    #[must_use]
    pub fn step(mut self, value: f32) -> Self {
        if let Kind::Number { step, .. } = &mut self.kind {
            *step = value;
        }
        self
    }

    /// The unit shown after a number (no effect on other kinds).
    #[must_use]
    pub fn unit(mut self, value: &'static str) -> Self {
        if let Kind::Number { unit, .. } = &mut self.kind {
            *unit = value;
        }
        self
    }

    /// An opaque colour, `0xrrggbb`.
    #[must_use]
    pub fn color(
        id: impl Into<Cow<'static, str>>,
        label: impl Into<Cow<'static, str>>,
        default: u32,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: Kind::Color {
                default: rgb(default),
            },
        }
    }

    /// On or off.
    #[must_use]
    pub fn toggle(
        id: impl Into<Cow<'static, str>>,
        label: impl Into<Cow<'static, str>>,
        default: bool,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: Kind::Toggle { default },
        }
    }

    /// One of `options`, (value, label) pairs; `default` is a value.
    #[must_use]
    pub fn choice(
        id: impl Into<Cow<'static, str>>,
        label: impl Into<Cow<'static, str>>,
        default: &'static str,
        options: &'static [(&'static str, &'static str)],
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: Kind::Choice { default, options },
        }
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    #[must_use]
    pub fn kind(&self) -> &Kind {
        &self.kind
    }

    /// The default value.
    #[must_use]
    pub fn default_value(&self) -> Value {
        match self.kind {
            Kind::Number { default, .. } => Value::Number(default),
            Kind::Color { default } => Value::Color(default),
            Kind::Toggle { default } => Value::Toggle(default),
            Kind::Choice { default, .. } => Value::Choice(default),
        }
    }

    /// `text` as a value of this setting: a number in its range, a colour
    /// `#rrggbb`, `on`/`off` (or `true`/`false`), or one of the options.
    ///
    /// # Errors
    ///
    /// When `text` is not such a value.
    pub fn parse(&self, text: &str) -> anyhow::Result<Value> {
        let id = &self.id;
        match self.kind {
            Kind::Number { min, max, .. } => {
                let value: f32 = text
                    .parse()
                    .with_context(|| format!("{id}: not a number: {text:?}"))?;
                ensure!(
                    (min..=max).contains(&value),
                    "{id}: {value} is outside {min} to {max}"
                );
                // To the four decimals `--set` prints, so that a value and
                // its text agree whichever way it came (and -0 is 0).
                let value: f32 = format!("{:.4}", value + 0.0).parse()?;
                Ok(Value::Number(value + 0.0))
            }
            Kind::Color { .. } => {
                let hex = text
                    .strip_prefix('#')
                    .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                    .with_context(|| format!("{id}: not a colour: {text:?} (#rrggbb)"))?;
                let value = u32::from_str_radix(hex, 16)
                    .with_context(|| format!("{id}: not a colour: {text:?} (#rrggbb)"))?;
                Ok(Value::Color(rgb(value)))
            }
            Kind::Toggle { .. } => match text {
                "on" | "true" | "yes" | "1" => Ok(Value::Toggle(true)),
                "off" | "false" | "no" | "0" => Ok(Value::Toggle(false)),
                _ => bail!("{id}: not on or off: {text:?}"),
            },
            Kind::Choice { options, .. } => options
                .iter()
                .find(|(value, _)| *value == text)
                .map(|(value, _)| Value::Choice(value))
                .with_context(|| {
                    let names: Vec<_> = options.iter().map(|(v, _)| *v).collect();
                    format!("{id}: not one of {}: {text:?}", names.join(", "))
                }),
        }
    }
}

/// The settings of the holds after a scene's beats: a number of seconds
/// each, from 0 to [`Beat::MAX_HOLD`], with the id `hold-<beat id>`, the
/// beat's name as its label and its default. [`Params::beats`] reads them.
#[must_use]
pub fn holds(beats: &[Beat]) -> Vec<Param> {
    beats
        .iter()
        .map(|beat| {
            Param::number(
                beat.hold_id(),
                format!("Hold: {}", beat.name),
                beat.hold,
                0.0..=Beat::MAX_HOLD,
            )
            .step(0.05)
            .unit(" s")
        })
        .collect()
}

/// Checks what an animation declares: ids unique and usable with `--set`,
/// ranges and steps, defaults that the setting takes, options to choose
/// from.
///
/// # Errors
///
/// The first mistake found.
pub fn validate(params: &[Param]) -> anyhow::Result<()> {
    for (index, param) in params.iter().enumerate() {
        let id = &param.id;
        ensure!(
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
            "setting {id:?}: an id is letters, digits, `_` and `-`"
        );
        ensure!(
            params[..index].iter().all(|p| p.id != *id),
            "setting {id:?} is declared twice"
        );
        match param.kind {
            Kind::Number { min, max, step, .. } => {
                ensure!(
                    min < max,
                    "setting {id:?}: min {min} is not below max {max}"
                );
                ensure!(step > 0.0, "setting {id:?}: step {step} is not above 0");
            }
            Kind::Choice { options, .. } => {
                ensure!(!options.is_empty(), "setting {id:?}: no options");
            }
            Kind::Color { .. } | Kind::Toggle { .. } => {}
        }
        let default = param.default_value();
        let parsed = param
            .parse(&default.to_string())
            .with_context(|| format!("setting {id:?}: its default"))?;
        ensure!(
            parsed == default,
            "setting {id:?}: its default {default} has more than four decimals"
        );
    }
    Ok(())
}

/// The value of a setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Number(f32),
    Color(Rgba),
    Toggle(bool),
    Choice(&'static str),
}

impl fmt::Display for Value {
    /// As `--set` takes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) => {
                let s = format!("{n:.4}");
                f.write_str(s.trim_end_matches('0').trim_end_matches('.'))
            }
            Self::Color(c) => write!(f, "{}", crate::Backdrop::Color(*c)),
            Self::Toggle(on) => f.write_str(if *on { "on" } else { "off" }),
            Self::Choice(value) => f.write_str(value),
        }
    }
}

/// The values of an animation's settings, in the order it declares them.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    params: Vec<Param>,
    values: Vec<Value>,
}

impl Params {
    /// The defaults of `params`.
    #[must_use]
    pub fn new(params: Vec<Param>) -> Self {
        let values = params.iter().map(Param::default_value).collect();
        Self { params, values }
    }

    /// The defaults, then `id=value` assignments (`--set`) over them.
    ///
    /// # Errors
    ///
    /// When an assignment names no setting or has a value it does not take.
    pub fn with_assignments(
        params: Vec<Param>,
        assignments: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> anyhow::Result<Self> {
        let mut this = Self::new(params);
        for assignment in assignments {
            this.assign(assignment.as_ref())?;
        }
        Ok(this)
    }

    /// Applies one `id=value` assignment, as `--set` takes it.
    ///
    /// # Errors
    ///
    /// When it names no setting or has a value the setting does not take.
    pub fn assign(&mut self, assignment: &str) -> anyhow::Result<()> {
        let (id, text) = assignment
            .split_once('=')
            .with_context(|| format!("not id=value: {assignment:?}"))?;
        let index = self.index(id.trim())?;
        self.values[index] = self.params[index].parse(text.trim())?;
        Ok(())
    }

    fn index(&self, id: &str) -> anyhow::Result<usize> {
        self.params
            .iter()
            .position(|p| p.id == id)
            .with_context(|| {
                let ids: Vec<_> = self.params.iter().map(|p| &*p.id).collect();
                if ids.is_empty() {
                    "the animation has no settings".to_owned()
                } else {
                    format!("no setting {id:?}; the settings: {}", ids.join(", "))
                }
            })
    }

    /// The settings with their values.
    pub fn iter(&self) -> impl Iterator<Item = (&Param, Value)> {
        self.params.iter().zip(self.values.iter().copied())
    }

    /// Sets a value, as `--set` would set it: checked against the
    /// setting's kind, range and options, and as `--set` prints it (a number
    /// to four decimals, a colour to 8 bits a channel), so that the value
    /// and its assignment agree.
    ///
    /// # Errors
    ///
    /// When there is no such setting or it does not take the value.
    pub fn set(&mut self, id: &str, value: Value) -> anyhow::Result<()> {
        let index = self.index(id)?;
        self.values[index] = self.params[index].parse(&value.to_string())?;
        Ok(())
    }

    /// Every value back to its default.
    pub fn reset(&mut self) {
        for (value, param) in self.values.iter_mut().zip(&self.params) {
            *value = param.default_value();
        }
    }

    /// The `id=value` assignments that differ from the defaults: what
    /// `--set` needs to give these values.
    #[must_use]
    pub fn assignments(&self) -> Vec<String> {
        self.iter()
            .filter(|(param, value)| *value != param.default_value())
            .map(|(param, value)| format!("{}={value}", param.id))
            .collect()
    }

    fn value(&self, id: &str) -> Value {
        match self.index(id) {
            Ok(index) => self.values[index],
            Err(error) => panic!("the animation reads a setting it does not declare: {error}"),
        }
    }

    /// The timeline of `beats` with the holds' settings ([`holds`]).
    ///
    /// # Panics
    ///
    /// When the animation does not declare the holds of `beats`.
    #[must_use]
    pub fn beats(&self, beats: &[Beat]) -> Beats {
        Beats::of(beats, |beat| self.number(&beat.hold_id()))
    }

    /// The number `id`.
    ///
    /// # Panics
    ///
    /// When the animation declares no number `id`: a mistake in it.
    #[must_use]
    pub fn number(&self, id: &str) -> f32 {
        match self.value(id) {
            Value::Number(n) => n,
            other => panic!("the setting {id:?} is not a number: {other:?}"),
        }
    }

    /// The colour `id`.
    ///
    /// # Panics
    ///
    /// When the animation declares no colour `id`: a mistake in it.
    #[must_use]
    pub fn color(&self, id: &str) -> Rgba {
        match self.value(id) {
            Value::Color(c) => c,
            other => panic!("the setting {id:?} is not a colour: {other:?}"),
        }
    }

    /// Whether the toggle `id` is on.
    ///
    /// # Panics
    ///
    /// When the animation declares no toggle `id`: a mistake in it.
    #[must_use]
    pub fn toggle(&self, id: &str) -> bool {
        match self.value(id) {
            Value::Toggle(on) => on,
            other => panic!("the setting {id:?} is not a toggle: {other:?}"),
        }
    }

    /// The value of the choice `id`.
    ///
    /// # Panics
    ///
    /// When the animation declares no choice `id`: a mistake in it.
    #[must_use]
    pub fn choice(&self, id: &str) -> &'static str {
        match self.value(id) {
            Value::Choice(value) => value,
            other => panic!("the setting {id:?} is not a choice: {other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EASINGS: &[(&str, &str)] = &[("ease", "Ease"), ("linear", "Linear")];

    fn params() -> Vec<Param> {
        vec![
            Param::number("speed", "Speed", 1.0, 0.5..=2.0).unit("×"),
            Param::color("fg", "Colour", 0x0011_1111),
            Param::toggle("text", "Text", true),
            Param::choice("easing", "Easing", "ease", EASINGS),
        ]
    }

    #[test]
    fn holds_are_settings_of_the_beats() {
        let beats = [
            Beat::new("brief", "The brief", 2.0),
            Beat::new("end", "The end", 1.0).hold(0.0),
        ];
        let declared = holds(&beats);
        validate(&declared).unwrap();
        assert_eq!(declared[0].id(), "hold-brief");
        assert_eq!(declared[0].label(), "Hold: The brief");
        let mut p = Params::new(declared);
        assert!((p.beats(&beats).duration() - 4.0).abs() < 1e-6);
        p.assign("hold-end=2.5").unwrap();
        assert!((p.beats(&beats).duration() - 6.5).abs() < 1e-6);
    }

    #[test]
    fn defaults_and_assignments() {
        let set = [
            "speed=1.5".to_owned(),
            "fg=#ff0000".to_owned(),
            "text=off".to_owned(),
            "easing=linear".to_owned(),
        ];
        let p = Params::with_assignments(params(), &set).unwrap();
        assert!((p.number("speed") - 1.5).abs() < f32::EPSILON);
        assert_eq!(p.color("fg"), rgb(0x00ff_0000));
        assert!(!p.toggle("text"));
        assert_eq!(p.choice("easing"), "linear");
        // What `--set` needs to give these values again.
        assert_eq!(p.assignments(), set);
        assert_eq!(Params::new(params()).assignments(), Vec::<String>::new());
    }

    #[test]
    fn rejects_bad_assignments() {
        for bad in [
            "speed=3",
            "speed=fast",
            "fg=red",
            "text=maybe",
            "easing=bounce",
            "size=1",
            "speed",
        ] {
            assert!(
                Params::with_assignments(params(), &[bad.to_owned()]).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn set_checks_like_parse() {
        let mut p = Params::new(params());
        p.set("speed", Value::Number(2.0)).unwrap();
        assert!(p.set("speed", Value::Number(99.0)).is_err());
        assert!(p.set("speed", Value::Toggle(true)).is_err());
        assert!(p.set("easing", Value::Choice("bogus")).is_err());
        assert!(p.set("nope", Value::Toggle(true)).is_err());
        p.reset();
        assert!((p.number("speed") - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn values_round_trip_through_assignments() {
        // Every stop of a slider from 0.5 in steps of 0.05, as `set` stores
        // it, gives the same value back through its `--set` text.
        let mut p = Params::new(params());
        for k in 0..=30_u8 {
            let stop = 0.5 + f32::from(k) * 0.05;
            p.set("speed", Value::Number(stop)).unwrap();
            let again = Params::with_assignments(params(), p.assignments()).unwrap();
            assert_eq!(again, p, "{stop}");
        }
    }

    #[test]
    fn validate_finds_mistakes() {
        assert!(validate(&params()).is_ok());
        let twice = vec![
            Param::toggle("a", "A", true),
            Param::toggle("a", "B", false),
        ];
        assert!(validate(&twice).is_err());
        assert!(validate(&[Param::toggle("a=b", "A", true)]).is_err());
        assert!(validate(&[Param::toggle("a b", "A", true)]).is_err());
        assert!(validate(&[Param::number("third", "T", 1.0 / 3.0, 0.0..=1.0)]).is_err());
        // Numbers come out as `--set` prints them.
        let p = Params::with_assignments(params(), ["speed=1.00001"]).unwrap();
        assert_eq!(p.assignments(), Vec::<String>::new());
        let p = Params::with_assignments(vec![Param::number("n", "N", 0.0, -1.0..=1.0)], ["n=-0"])
            .unwrap();
        assert_eq!(p.assignments(), Vec::<String>::new());
        assert!(validate(&[Param::number("n", "N", 5.0, 0.0..=1.0)]).is_err());
        assert!(validate(&[Param::number("n", "N", 0.0, 1.0..=0.0)]).is_err());
        assert!(validate(&[Param::choice("c", "C", "x", &[])]).is_err());
        assert!(validate(&[Param::choice("c", "C", "x", EASINGS)]).is_err());
        assert!(
            Params::with_assignments(params(), ["fg=#+12345"]).is_err(),
            "a sign is not a hex digit"
        );
    }
}
