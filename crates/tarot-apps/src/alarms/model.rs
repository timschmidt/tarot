//! Alarms and the pomodoro timer as they are kept: the Alarms app changes them, and
//! the phone service rings them, with or without the app open.
use crate::kit::Store;
use jiff::{Timestamp, ToSpan, Zoned, civil::Weekday, tz::TimeZone};
use serde::{Deserialize, Serialize};

pub const ALARMS: &str = "alarms.json";
pub const POMODORO: &str = "pomodoro.json";

pub fn store() -> Store {
    Store::data("alarms")
}

/// Monday first, as the days are shown.
pub const DAYS: [(Weekday, &str); 7] = [
    (Weekday::Monday, "Mon"),
    (Weekday::Tuesday, "Tue"),
    (Weekday::Wednesday, "Wed"),
    (Weekday::Thursday, "Thu"),
    (Weekday::Friday, "Fri"),
    (Weekday::Saturday, "Sat"),
    (Weekday::Sunday, "Sun"),
];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Alarm {
    pub id: u64,
    pub hour: i8,
    pub minute: i8,
    /// Bit 0 is Monday. None set: once, at the next such time.
    pub days: u8,
    pub label: String,
    pub enabled: bool,
    /// Snoozed until then, ringing again.
    #[serde(default)]
    pub snoozed: Option<Timestamp>,
}

impl Alarm {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            hour: 7,
            minute: 0,
            days: 0,
            label: String::new(),
            enabled: true,
            snoozed: None,
        }
    }

    pub fn repeats(&self) -> bool {
        self.days & 0x7f != 0
    }

    /// When it rings next, after `after`; None when it is off.
    pub fn next(&self, after: &Zoned) -> Option<Timestamp> {
        if !self.enabled {
            return None;
        }
        if let Some(snoozed) = self.snoozed.filter(|at| *at > after.timestamp()) {
            return Some(snoozed);
        }
        let mut day = after.date();
        for _ in 0..8 {
            let wanted = !self.repeats()
                || DAYS
                    .iter()
                    .position(|(weekday, _)| *weekday == day.weekday())
                    .is_some_and(|at| self.days >> at & 1 == 1);
            if wanted {
                // A time skipped by a clock change rings at the next real moment.
                let at = day
                    .at(self.hour, self.minute, 0, 0)
                    .to_zoned(after.time_zone().clone())
                    .ok()?;
                if at.timestamp() > after.timestamp() {
                    return Some(at.timestamp());
                }
            }
            day = day.tomorrow().ok()?;
        }
        None
    }

    pub fn days_said(&self) -> String {
        match self.days & 0x7f {
            0 => "Once".into(),
            0x7f => "Every day".into(),
            0x1f => "Weekdays".into(),
            0x60 => "Weekends".into(),
            days => DAYS
                .iter()
                .enumerate()
                .filter(|(at, _)| days >> at & 1 == 1)
                .map(|(_, (_, name))| *name)
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub enum Phase {
    #[default]
    Work,
    ShortBreak,
    LongBreak,
}

impl Phase {
    pub fn said(self) -> &'static str {
        match self {
            Phase::Work => "Focus",
            Phase::ShortBreak => "Short break",
            Phase::LongBreak => "Long break",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Pomodoro {
    pub work_minutes: u32,
    pub short_minutes: u32,
    pub long_minutes: u32,
    /// Focus sessions before a long break.
    pub rounds: u32,
    pub phase: Phase,
    /// Focus sessions finished since the last long break.
    pub done: u32,
    /// Running until then; or paused with this much left.
    pub ends: Option<Timestamp>,
    pub left_seconds: Option<u32>,
}

impl Default for Pomodoro {
    fn default() -> Self {
        Self {
            work_minutes: 25,
            short_minutes: 5,
            long_minutes: 15,
            rounds: 4,
            phase: Phase::Work,
            done: 0,
            ends: None,
            left_seconds: None,
        }
    }
}

impl Pomodoro {
    pub fn length(&self, phase: Phase) -> u32 {
        60 * match phase {
            Phase::Work => self.work_minutes,
            Phase::ShortBreak => self.short_minutes,
            Phase::LongBreak => self.long_minutes,
        }
    }

    pub fn running(&self) -> bool {
        self.ends.is_some()
    }

    /// Seconds left in this phase.
    pub fn left(&self, now: Timestamp) -> u32 {
        match (self.ends, self.left_seconds) {
            (Some(ends), _) => (ends.as_second() - now.as_second()).max(0) as u32,
            (None, Some(left)) => left,
            (None, None) => self.length(self.phase),
        }
    }

    pub fn start(&mut self, now: Timestamp) {
        let left = self.left(now);
        self.ends = now.checked_add((left as i64).seconds()).ok();
        self.left_seconds = None;
    }

    pub fn pause(&mut self, now: Timestamp) {
        self.left_seconds = Some(self.left(now));
        self.ends = None;
    }

    pub fn reset(&mut self) {
        *self = Self {
            phase: Phase::Work,
            done: 0,
            ends: None,
            left_seconds: None,
            ..self.clone()
        };
    }

    /// On to the next phase, running if this one was: a break after focus, a long one
    /// after enough rounds, and focus after a break.
    pub fn advance(&mut self, now: Timestamp) {
        let running = self.running();
        self.phase = match self.phase {
            Phase::Work => {
                self.done += 1;
                if self.done >= self.rounds.max(1) {
                    self.done = 0;
                    Phase::LongBreak
                } else {
                    Phase::ShortBreak
                }
            }
            Phase::ShortBreak | Phase::LongBreak => Phase::Work,
        };
        self.ends = None;
        self.left_seconds = None;
        if running {
            self.start(now);
        }
    }
}

/// The local time zone, or UTC on a system without one.
pub fn here() -> TimeZone {
    TimeZone::try_system().unwrap_or(TimeZone::UTC)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Zoned {
        format!("{text}[America/New_York]").parse().unwrap()
    }

    #[test]
    fn alarms_ring_on_their_days() {
        let mut alarm = Alarm {
            hour: 7,
            minute: 30,
            ..Alarm::new(1)
        };
        // Once: today if still to come, else tomorrow.
        assert_eq!(
            alarm.next(&at("2026-12-07T06:00")),
            Some(at("2026-12-07T07:30").timestamp())
        );
        assert_eq!(
            alarm.next(&at("2026-12-07T08:00")),
            Some(at("2026-12-08T07:30").timestamp())
        );
        // Weekdays: from Friday evening to Monday.
        alarm.days = 0x1f;
        assert_eq!(alarm.days_said(), "Weekdays");
        assert_eq!(
            alarm.next(&at("2026-12-11T20:00")),
            Some(at("2026-12-14T07:30").timestamp())
        );
        alarm.days = 0b101;
        assert_eq!(alarm.days_said(), "Mon, Wed");
        alarm.enabled = false;
        assert_eq!(alarm.next(&at("2026-12-07T06:00")), None);
    }

    #[test]
    fn snoozes_and_clock_changes() {
        let now = at("2026-12-07T07:31");
        let alarm = Alarm {
            hour: 7,
            minute: 30,
            snoozed: Some(at("2026-12-07T07:40").timestamp()),
            ..Alarm::new(1)
        };
        assert_eq!(alarm.next(&now), Some(at("2026-12-07T07:40").timestamp()));
        // 2:30 does not exist on the morning clocks go forward; it rings at 3:30.
        let early = Alarm {
            hour: 2,
            minute: 30,
            ..Alarm::new(2)
        };
        let next = early.next(&at("2026-03-08T01:00")).unwrap();
        assert_eq!(next, at("2026-03-08T03:30").timestamp());
    }

    #[test]
    fn pomodoro_goes_round() {
        let now: Timestamp = "2026-12-07T09:00:00Z".parse().unwrap();
        let mut timer = Pomodoro {
            rounds: 2,
            ..Pomodoro::default()
        };
        assert_eq!(timer.left(now), 25 * 60);
        timer.start(now);
        let later = now.checked_add(10.minutes()).unwrap();
        timer.pause(later);
        assert_eq!(timer.left(later.checked_add(1.hour()).unwrap()), 15 * 60);
        timer.start(later);
        timer.advance(later);
        assert_eq!(
            (timer.phase, timer.running(), timer.left(later)),
            (Phase::ShortBreak, true, 5 * 60)
        );
        timer.advance(later);
        timer.advance(later);
        assert_eq!(timer.phase, Phase::LongBreak);
        timer.reset();
        assert_eq!(
            (timer.phase, timer.done, timer.running()),
            (Phase::Work, 0, false)
        );
    }
}
