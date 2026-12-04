//! Scenes made of beats: each beat has its own motion, then a hold, its
//! end pose for as long as the hold's setting says. A hold makes a part
//! of a video longer without slowing its motion.
//!
//! [`Beats`] maps the scene's time to the beat and the time in its motion
//! or its hold ([`Moment`]). During a hold the scene draws the beat's end
//! pose and small idle motions (blinks, a puffing chimney) that look
//! right for any length: [`Hold::cycle`] counts them.

/// A beat of a scene: its id (the hold's setting is `hold-<id>`), its name
/// (the setting's label), the length of its motion and the hold's default,
/// in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    pub id: &'static str,
    pub name: &'static str,
    pub motion: f32,
    pub hold: f32,
}

impl Beat {
    /// The longest hold a setting offers, in seconds.
    pub const MAX_HOLD: f32 = 10.0;

    /// A beat with a motion of `motion` seconds and a hold of 1 s.
    #[must_use]
    pub const fn new(id: &'static str, name: &'static str, motion: f32) -> Self {
        Self {
            id,
            name,
            motion,
            hold: 1.0,
        }
    }

    /// The hold's default, in seconds.
    #[must_use]
    pub const fn hold(mut self, seconds: f32) -> Self {
        self.hold = seconds;
        self
    }

    /// The id of the hold's setting: `hold-<id>`.
    #[must_use]
    pub fn hold_id(&self) -> String {
        format!("hold-{}", self.id)
    }
}

/// The beats of a scene with the lengths of their holds: the scene's
/// timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Beats {
    /// Each beat's motion and hold, in seconds.
    spans: Vec<(f32, f32)>,
}

/// Where a scene is at a time: the beat, the time in its motion (its end
/// during the hold) and, during the hold, the hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    /// The beat's index.
    pub beat: usize,
    /// Seconds into the beat's motion: its length during the hold.
    pub local: f32,
    /// The hold, while the beat holds.
    pub hold: Option<Hold>,
}

/// A hold that is on: how long ago it started and how long it is, in
/// seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    pub since: f32,
    pub length: f32,
}

impl Hold {
    /// Seconds into a small motion that repeats every `period` seconds
    /// from the hold's start and lasts `length` (a blink, a puff); `None`
    /// in a round the hold has no room for, so that the scene leaves the
    /// hold at rest, in the end pose the next beat starts from.
    #[must_use]
    pub fn cycle(&self, period: f32, length: f32) -> Option<f32> {
        if period <= 0.0 {
            return None;
        }
        let round = (self.since / period).floor() * period;
        (round + length <= self.length).then_some(self.since - round)
    }
}

impl Beats {
    /// The timeline of beats with these `(motion, hold)` lengths in
    /// seconds.
    ///
    /// # Panics
    ///
    /// When there are no beats, or a length is negative or not finite.
    #[must_use]
    pub fn new(spans: impl IntoIterator<Item = (f32, f32)>) -> Self {
        let spans: Vec<_> = spans.into_iter().collect();
        assert!(!spans.is_empty(), "a scene needs at least one beat");
        assert!(
            spans
                .iter()
                .all(|&(m, h)| m.is_finite() && h.is_finite() && m >= 0.0 && h >= 0.0),
            "a beat's motion and hold are lengths: finite, not negative"
        );
        Self { spans }
    }

    /// The timeline of `beats`, the hold of each from `hold` (its setting,
    /// or [`Beat::hold`] for the defaults).
    #[must_use]
    pub fn of(beats: &[Beat], hold: impl Fn(&Beat) -> f32) -> Self {
        Self::new(beats.iter().map(|b| (b.motion, hold(b))))
    }

    /// The length of the scene: every motion and hold.
    #[must_use]
    pub fn duration(&self) -> f32 {
        self.spans.iter().map(|(m, h)| m + h).sum()
    }

    /// Where the scene is at `t` seconds, clamped to the scene. A beat's
    /// motion runs from its start up to (not including) its end, then its
    /// hold up to the next beat's start; a beat without a hold goes
    /// straight on to the next. At the end the last beat is at the end of
    /// its hold (or of its motion, without one).
    #[must_use]
    pub fn at(&self, t: f32) -> Moment {
        let mut start = 0.0;
        let last = self.spans.len() - 1;
        for (beat, &(motion, hold)) in self.spans.iter().enumerate() {
            let local = t - start;
            if local < motion {
                return Moment {
                    beat,
                    local: local.max(0.0),
                    hold: None,
                };
            }
            if local < motion + hold || (beat == last && hold > 0.0) {
                return Moment {
                    beat,
                    local: motion,
                    hold: Some(Hold {
                        since: (local - motion).min(hold),
                        length: hold,
                    }),
                };
            }
            start += motion + hold;
        }
        Moment {
            beat: last,
            local: self.spans[last].0,
            hold: None,
        }
    }

    /// The time of the motion at `t`: the seconds of motion played, without
    /// the holds (it stands still during a hold). For scenes whose beats
    /// are parts of one continuous story.
    #[must_use]
    pub fn motion_time(&self, t: f32) -> f32 {
        let moment = self.at(t);
        let before: f32 = self.spans[..moment.beat].iter().map(|(m, _)| m).sum();
        before + moment.local
    }

    /// When beat `beat` starts in the scene: every motion and hold before
    /// it. Past the last beat, the scene's end.
    #[must_use]
    pub fn start(&self, beat: usize) -> f32 {
        self.spans.iter().take(beat).map(|(m, h)| m + h).sum()
    }

    /// The first time at which the motion time is `motion`: the inverse of
    /// [`Beats::motion_time`], at the start of a hold where it stands still.
    #[must_use]
    pub fn scene_time(&self, motion: f32) -> f32 {
        let mut scene = 0.0;
        let mut left = motion.max(0.0);
        for &(m, h) in &self.spans {
            if left <= m {
                return scene + left;
            }
            left -= m;
            scene += m + h;
        }
        self.duration()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    /// Three beats: 2 s with a 1 s hold, 3 s without one, 1 s with a
    /// 0.5 s hold.
    fn scene() -> Beats {
        Beats::new([(2.0, 1.0), (3.0, 0.0), (1.0, 0.5)])
    }

    #[test]
    fn a_beat_starts_after_every_motion_and_hold_before_it() {
        let beats = scene();
        assert!(close(beats.start(0), 0.0));
        assert!(close(beats.start(1), 3.0));
        assert!(close(beats.start(2), 6.0));
        assert!(close(beats.start(3), beats.duration()));
        // The scene is in the beat from its start.
        for beat in 0..3 {
            assert_eq!(beats.at(beats.start(beat)).beat, beat);
        }
    }

    fn moment(beat: usize, local: f32, hold: Option<(f32, f32)>) -> Moment {
        Moment {
            beat,
            local,
            hold: hold.map(|(since, length)| Hold { since, length }),
        }
    }

    #[test]
    fn the_duration_is_every_motion_and_hold() {
        assert!(close(scene().duration(), 7.5));
    }

    #[test]
    fn the_start_is_the_first_beats_motion() {
        assert_eq!(scene().at(0.0), moment(0, 0.0, None));
        assert_eq!(scene().at(-1.0), moment(0, 0.0, None));
        assert_eq!(scene().at(1.5), moment(0, 1.5, None));
    }

    #[test]
    fn the_end_of_a_motion_starts_its_hold() {
        assert_eq!(scene().at(2.0), moment(0, 2.0, Some((0.0, 1.0))));
        assert_eq!(scene().at(2.5), moment(0, 2.0, Some((0.5, 1.0))));
        // The end of the hold is the next beat's start.
        assert_eq!(scene().at(3.0), moment(1, 0.0, None));
    }

    #[test]
    fn a_beat_without_a_hold_goes_straight_on() {
        assert_eq!(scene().at(5.5), moment(1, 2.5, None));
        assert_eq!(scene().at(6.0), moment(2, 0.0, None));
    }

    #[test]
    fn the_last_frame_is_the_end_of_the_last_hold() {
        assert_eq!(scene().at(7.0), moment(2, 1.0, Some((0.0, 0.5))));
        assert_eq!(scene().at(7.5), moment(2, 1.0, Some((0.5, 0.5))));
        assert_eq!(scene().at(9.0), moment(2, 1.0, Some((0.5, 0.5))));
        // Without a hold: the end of the last motion.
        let no_hold = Beats::new([(2.0, 1.0), (1.0, 0.0)]);
        assert_eq!(no_hold.at(4.0), moment(1, 1.0, None));
        assert_eq!(no_hold.at(5.0), moment(1, 1.0, None));
    }

    #[test]
    fn zero_holds_are_the_motions_back_to_back() {
        let beats = Beats::new([(2.0, 0.0), (3.0, 0.0)]);
        assert!(close(beats.duration(), 5.0));
        assert_eq!(beats.at(2.0), moment(1, 0.0, None));
        for k in 0_u8..=50 {
            let t = f32::from(k) / 10.0;
            assert!(close(beats.motion_time(t), t));
            assert!(close(beats.scene_time(t), t));
        }
    }

    #[test]
    fn the_motion_stands_still_in_a_hold() {
        let beats = scene();
        assert!(close(beats.motion_time(1.0), 1.0));
        assert!(close(beats.motion_time(2.0), 2.0));
        assert!(close(beats.motion_time(2.9), 2.0));
        assert!(close(beats.motion_time(3.0), 2.0));
        assert!(close(beats.motion_time(4.0), 3.0));
        assert!(close(beats.motion_time(7.5), 6.0));
        // Back: the start of the hold where it stands still.
        assert!(close(beats.scene_time(2.0), 2.0));
        assert!(close(beats.scene_time(2.5), 3.5));
        assert!(close(beats.scene_time(6.0), 7.0));
        assert!(close(beats.scene_time(99.0), 7.5));
    }

    #[test]
    fn a_hold_counts_only_rounds_that_fit() {
        let hold = |since| Hold { since, length: 2.5 };
        assert_eq!(hold(0.0).cycle(1.0, 1.0), Some(0.0));
        assert!(close(hold(1.25).cycle(1.0, 1.0).unwrap_or(-1.0), 0.25));
        // The third round's motion would end after the hold, a shorter
        // one not.
        assert_eq!(hold(2.25).cycle(1.0, 1.0), None);
        assert!(close(hold(2.25).cycle(1.0, 0.5).unwrap_or(-1.0), 0.25));
        assert_eq!(hold(0.5).cycle(3.0, 3.0), None);
        assert_eq!(hold(0.5).cycle(0.0, 0.0), None);
    }

    #[test]
    fn holds_come_from_the_beats() {
        let beats = [Beat::new("a", "A", 2.0), Beat::new("b", "B", 1.0).hold(0.0)];
        assert_eq!(beats[0].hold_id(), "hold-a");
        assert!(close(Beats::of(&beats, |b| b.hold).duration(), 4.0));
        assert!(close(Beats::of(&beats, |_| 3.0).duration(), 9.0));
    }
}
