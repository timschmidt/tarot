//! `ext-idle-notify-v1`: apps ask to be told when nobody has used the phone for a while.
//!
//! It hears of the same activity as the idle policy (`idle.rs`), with or without a policy.
//! Activity only writes down the time. One timer waits for the earliest notification that is
//! due and looks again from there, so typing costs one wake-up per timeout at most, and a
//! phone that lies still costs none once everybody has been told.
//!
//! The lock changes nothing here. A client learns that the phone is used or not, never how.
use crate::{CalloopData, Compositor};
use smithay::reexports::{
    calloop::{
        LoopHandle, RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
    wayland_protocols::ext::idle_notify::v1::server::{
        ext_idle_notification_v1::{self, ExtIdleNotificationV1},
        ext_idle_notifier_v1::{self, ExtIdleNotifierV1},
    },
    wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, backend::ClientId,
    },
};
use std::time::Duration;

struct Notification {
    resource: ExtIdleNotificationV1,
    timeout: Duration,
    /// Also counts the time in which a visible video keeps the screen on.
    ignores_inhibitors: bool,
    /// Its own beginning: a new notification has not seen earlier idleness.
    since: Duration,
    idle: bool,
}

#[derive(Default)]
pub struct State {
    notifications: Vec<Notification>,
    last_activity: Duration,
    inhibited: bool,
    /// When the last inhibitor went away.
    uninhibited: Duration,
    timer: Option<(Duration, RegistrationToken)>,
}

impl State {
    pub fn new(display: &DisplayHandle) -> Self {
        display.create_global::<Compositor, ExtIdleNotifierV1, _>(2, ());
        Self::default()
    }

    /// When a notification that is not idle becomes so, unless something happens.
    fn deadline(&self, notification: &Notification) -> Option<Duration> {
        if notification.idle || (self.inhibited && !notification.ignores_inhibitors) {
            return None;
        }
        let mut since = self.last_activity.max(notification.since);
        if !notification.ignores_inhibitors {
            since = since.max(self.uninhibited);
        }
        Some(since + notification.timeout)
    }

    fn next(&self) -> Option<Duration> {
        self.notifications
            .iter()
            .filter_map(|notification| self.deadline(notification))
            .min()
    }

    fn resume(&mut self, all: bool) {
        for notification in &mut self.notifications {
            if notification.idle && (all || !notification.ignores_inhibitors) {
                notification.idle = false;
                notification.resource.resumed();
            }
        }
    }

    pub fn activity(&mut self, now: Duration) {
        self.last_activity = now;
        self.resume(true);
    }

    fn tick(&mut self, inhibited: bool, now: Duration) {
        if self.inhibited != inhibited {
            self.inhibited = inhibited;
            if inhibited {
                self.resume(false);
            } else {
                self.uninhibited = now;
            }
        }
        for index in 0..self.notifications.len() {
            if self
                .deadline(&self.notifications[index])
                .is_some_and(|deadline| deadline <= now)
            {
                self.notifications[index].idle = true;
                self.notifications[index].resource.idled();
            }
        }
    }
}

impl Compositor {
    /// After every round of events. Costs nothing while nobody asked.
    pub fn idle_notify_tick(&mut self) {
        if self.idle_notify.notifications.is_empty() {
            return;
        }
        let inhibited = self.visible_idle_inhibitor();
        let now = self.start_time.elapsed();
        self.idle_notify.tick(inhibited, now);
    }

    /// The timer is moved only to an earlier time. Later times are found when it fires.
    pub fn schedule_idle_notify(
        &mut self,
        handle: &LoopHandle<'static, CalloopData>,
    ) -> anyhow::Result<()> {
        let next = self.idle_notify.next();
        let armed = self.idle_notify.timer.as_ref().map(|(at, _)| *at);
        if armed.is_some() && next.is_some_and(|next| armed <= Some(next)) || armed == next {
            return Ok(());
        }
        if let Some((_, token)) = self.idle_notify.timer.take() {
            handle.remove(token);
        }
        if let Some(next) = next {
            let wait = next
                .saturating_sub(self.start_time.elapsed())
                .max(Duration::from_millis(1));
            let token = handle
                .insert_source(Timer::from_duration(wait), |_, _, data| {
                    // The round that follows sends what is due.
                    data.state.idle_notify.timer = None;
                    TimeoutAction::Drop
                })
                .map_err(|error| anyhow::anyhow!(error.to_string()))?;
            self.idle_notify.timer = Some((next, token));
        }
        Ok(())
    }
}

impl GlobalDispatch<ExtIdleNotifierV1, ()> for Compositor {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ExtIdleNotifierV1>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(new, ());
    }
}

impl Dispatch<ExtIdleNotifierV1, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ExtIdleNotifierV1,
        request: ext_idle_notifier_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        // There is one seat, so the seat in the request says nothing new.
        let (id, timeout, ignores_inhibitors) = match request {
            ext_idle_notifier_v1::Request::GetIdleNotification { id, timeout, .. } => {
                (id, timeout, false)
            }
            ext_idle_notifier_v1::Request::GetInputIdleNotification { id, timeout, .. } => {
                (id, timeout, true)
            }
            _ => return,
        };
        let resource = init.init(id, ());
        state.idle_notify.notifications.push(Notification {
            resource,
            timeout: Duration::from_millis(timeout.into()),
            ignores_inhibitors,
            since: state.start_time.elapsed(),
            idle: false,
        });
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtIdleNotificationV1,
        _: ext_idle_notification_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(state: &mut Self, _: ClientId, resource: &ExtIdleNotificationV1, _: &()) {
        state
            .idle_notify
            .notifications
            .retain(|notification| notification.resource != *resource);
    }
}
