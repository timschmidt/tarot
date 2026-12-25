//! Prints one JSON line for each `ext-idle-notify-v1` event, for tests/idle_notify_replay.py.
//! `idle-notify-probe TIMEOUT_MS`
use std::io::Write;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat},
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};

struct Probe;

fn say(kind: &str, event: &str) {
    println!("{}", serde_json::json!({ "kind": kind, "event": event }));
    let _ = std::io::stdout().flush();
}

impl Dispatch<ExtIdleNotificationV1, &'static str> for Probe {
    fn event(
        _: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        kind: &&'static str,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_idle_notification_v1::Event::Idled => say(kind, "idled"),
            ext_idle_notification_v1::Event::Resumed => say(kind, "resumed"),
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Probe {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Probe: ignore wl_seat::WlSeat);
delegate_noop!(Probe: ExtIdleNotifierV1);

fn main() -> anyhow::Result<()> {
    let timeout = std::env::args().nth(1).unwrap_or_default().parse()?;
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Probe>(&connection)?;
    let handle = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=5, ())?;
    let notifier: ExtIdleNotifierV1 = globals.bind(&handle, 2..=2, ())?;
    notifier.get_idle_notification(timeout, &seat, &handle, "idle");
    notifier.get_input_idle_notification(timeout, &seat, &handle, "input");
    queue.roundtrip(&mut Probe)?;
    say("probe", "ready");
    loop {
        queue.blocking_dispatch(&mut Probe)?;
    }
}
