//! Rings alarms and moves the pomodoro timer on, from login to logout, whether or not
//! the Alarms app is open. The next time due is published for the sleep hook, which
//! sets the clock to wake the phone for it.
use super::desk::Desk;
use crate::alarms::model::{self, Alarm, Pomodoro};
use jiff::{Timestamp, ToSpan, Zoned};
use std::{
    path::PathBuf,
    sync::mpsc::RecvTimeoutError,
    time::{Duration, Instant},
};
use zbus::{blocking::Connection, zvariant::OwnedFd};

/// An alarm rings this long, unless stopped or snoozed.
const RING: Duration = Duration::from_secs(10 * 60);
const SNOOZE: i64 = 10;
/// Alarms missed by more than this, while the phone was off, stay quiet.
const STALE: i64 = 30 * 60;

/// Where the next due time is published: `$XDG_RUNTIME_DIR/tarot-alarms/next`.
fn published() -> Option<PathBuf> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    runtime
        .is_absolute()
        .then(|| runtime.join("tarot-alarms/next"))
}

fn publish(next: Option<Timestamp>) {
    let Some(path) = published() else { return };
    let Some(next) = next else {
        let _ = std::fs::remove_file(&path);
        return;
    };
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = crate::kit::write_whole(&path, format!("{}\n", next.as_second()).as_bytes());
}

/// Keeps the phone from sleeping while held: an alarm is due or ringing.
fn hold_awake() -> Option<OwnedFd> {
    let bus = Connection::system().ok()?;
    let manager = zbus::blocking::Proxy::new(
        &bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .ok()?;
    manager
        .call(
            "Inhibit",
            &(
                "sleep",
                "Tarot alarms",
                "An alarm is about to ring",
                "block",
            ),
        )
        .ok()
}

/// Seconds since the phone started, its sleep included, whatever the clock is set to.
fn running() -> i64 {
    rustix::time::clock_gettime(rustix::time::ClockId::Boottime).tv_sec
}

/// How far the clock was set forward between two looks, if that is more than being
/// late can explain. Some phones start in 2010 until the network tells the time; the
/// years between are no missed alarms.
fn set_forward(wall: i64, running: i64) -> Option<i64> {
    let jump = wall - running;
    (jump > STALE).then_some(jump)
}

struct Ringing {
    alarm: u64,
    notice: Option<u32>,
    ring: Option<u32>,
    since: Instant,
}

fn stop(desk: &Desk, ringing: Ringing) {
    if let Some(ring) = ringing.ring {
        desk.stop_ringing(ring);
    }
    if let Some(notice) = ringing.notice {
        desk.withdraw(notice);
    }
}

pub fn start(bus: &Connection) {
    let bus = bus.clone();
    std::thread::spawn(move || {
        let desk = Desk::new(&bus);
        let (touched, actions) = std::sync::mpsc::channel();
        let told = desk.actions(move |id, key| touched.send((id, key)).is_ok());
        if told.is_err() {
            return;
        }
        let store = model::store();
        let mut last = Zoned::now().with_time_zone(model::here());
        let mut last_running = running();
        let mut ringing: Vec<Ringing> = Vec::new();
        let mut awake: Option<OwnedFd> = None;
        let mut shown_next = None;
        loop {
            let now = Zoned::now().with_time_zone(model::here());
            let now_running = running();
            let passed = now.timestamp().as_second() - last.timestamp().as_second();
            let jump = set_forward(passed, now_running - last_running);
            last_running = now_running;
            if jump.is_some() {
                last = now.clone();
            }
            let mut alarms: Vec<Alarm> = store.load(model::ALARMS);
            let mut changed = false;
            for alarm in alarms.iter_mut() {
                let Some(due) = alarm.next(&last) else {
                    continue;
                };
                if due > now.timestamp() {
                    continue;
                }
                if !alarm.repeats() && alarm.snoozed.is_none() {
                    alarm.enabled = false;
                }
                alarm.snoozed = None;
                changed = true;
                if now.timestamp().as_second() - due.as_second() > STALE {
                    continue;
                }
                let title = format!("{}:{:02}", alarm.hour, alarm.minute);
                let body = if alarm.label.is_empty() {
                    "Alarm".to_owned()
                } else {
                    alarm.label.clone()
                };
                let (notice, ring) = desk.alarm(&title, &body);
                ringing.push(Ringing {
                    alarm: alarm.id,
                    notice,
                    ring,
                    since: Instant::now(),
                });
            }
            if changed {
                let _ = store.save(model::ALARMS, &alarms);
            }
            let mut timer: Pomodoro = store.load(model::POMODORO);
            if let (Some(jump), Some(ends)) = (jump, timer.ends) {
                // A timer counts time that passes, not what the clock says.
                timer.ends = ends.checked_add(jump.seconds()).ok();
                let _ = store.save(model::POMODORO, &timer);
            }
            if timer.ends.is_some_and(|ends| ends <= now.timestamp()) {
                let finished = timer.phase;
                timer.advance(now.timestamp());
                let body = format!(
                    "{}: {} minutes",
                    timer.phase.said(),
                    timer.length(timer.phase) / 60
                );
                desk.timer_done(&format!("{} is over", finished.said()), &body);
                let _ = store.save(model::POMODORO, &timer);
            }
            // Ringing stops by itself after a while.
            let (done, still): (Vec<_>, Vec<_>) = ringing
                .drain(..)
                .partition(|ring| ring.since.elapsed() > RING);
            ringing = still;
            for ring in done {
                stop(&desk, ring);
            }
            let next = alarms
                .iter()
                .filter_map(|alarm| alarm.next(&now))
                .chain(timer.ends)
                .min();
            if next != shown_next {
                publish(next);
                shown_next = next;
            }
            let soon = next.is_some_and(|next| next.as_second() - now.timestamp().as_second() < 90);
            if (soon || !ringing.is_empty()) != awake.is_some() {
                awake = if soon || !ringing.is_empty() {
                    hold_awake()
                } else {
                    None
                };
            }
            last = now;
            // Close to a due time, look every second; otherwise every five.
            let wait = Duration::from_secs(if soon { 1 } else { 5 });
            match actions.recv_timeout(wait) {
                Ok((id, action)) => {
                    let Some(at) = ringing.iter().position(|ring| ring.notice == Some(id)) else {
                        continue;
                    };
                    let ring = ringing.remove(at);
                    if action == "snooze" {
                        let mut alarms: Vec<Alarm> = store.load(model::ALARMS);
                        if let Some(alarm) = alarms.iter_mut().find(|alarm| alarm.id == ring.alarm)
                        {
                            alarm.enabled = true;
                            alarm.snoozed = Timestamp::now().checked_add(SNOOZE.minutes()).ok();
                            let _ = store.save(model::ALARMS, &alarms);
                        }
                    }
                    stop(&desk, ring);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_the_clock_is_told_from_time_passing() {
        assert_eq!(set_forward(5, 5), None);
        // A night's sleep: both clocks went on.
        assert_eq!(set_forward(30_000, 30_000), None);
        // A small correction may still ring an alarm late.
        assert_eq!(set_forward(605, 5), None);
        assert_eq!(set_forward(530_000_005, 5), Some(530_000_000));
        assert_eq!(set_forward(-600, 5), None);
        assert!(running() > 0);
    }
}
