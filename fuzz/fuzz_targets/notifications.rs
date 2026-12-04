//! Any session application can call the notification service in any order.
#![no_main]
use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use std::time::Duration;
use tarot_core::notifications::{Action, Incoming, MAX_ENTRIES, Signal, Store, UiAction};

#[derive(Arbitrary, Debug)]
enum Step {
    Notify {
        owner: u8,
        replaces: u8,
        text: String,
        actions: Vec<(String, String)>,
        urgency: u8,
        expire_ms: i32,
        resident: bool,
        transient: bool,
    },
    Close { owner: u8, id: u8 },
    OwnerGone(u8),
    Disconnected,
    Dismiss(u8),
    Invoke(u8),
    HideBanner(u8),
    Settings(bool, bool),
    Clear,
    Wait(u32),
    Signals,
}

fn owner(number: u8) -> String {
    format!(":1.{}", number % 4)
}

fuzz_target!(|steps: Vec<Step>| {
    let mut store = Store::default();
    let mut now = Duration::ZERO;
    let mut signals = Vec::new();
    for step in steps {
        let items = store.snapshot().items;
        let pick = |index: u8| items.get(usize::from(index) % items.len().max(1)).cloned();
        match step {
            Step::Notify { owner: from, replaces, text, actions, urgency, expire_ms, resident, transient } => {
                let actions = actions.into_iter().map(|(key, label)| Action { key, label }).collect();
                let incoming = Incoming {
                    app_name: text.chars().take(80).collect(), summary: text.chars().take(120).collect(),
                    body: text, actions, urgency, expire_ms, resident, transient,
                };
                if let Ok(id) = store.notify(&owner(from), u32::from(replaces), incoming, now) {
                    assert_ne!(id, 0, "zero means no notification");
                }
            }
            Step::Close { owner: from, id } => {
                let _ = store.close(&owner(from), u32::from(id));
            }
            Step::OwnerGone(from) => {
                store.owner_gone(&owner(from));
            }
            Step::Disconnected => store.disconnected(),
            Step::Dismiss(index) => if let Some(item) = pick(index) {
                store.ui(UiAction::Dismiss { id: item.id, revision: item.revision });
            },
            Step::Invoke(index) => if let Some(item) = pick(index) {
                let key = item.actions.first().map_or_else(|| "default".into(), |action| action.key.clone());
                store.ui(UiAction::Invoke { id: item.id, revision: item.revision, key });
            },
            Step::HideBanner(index) => if let Some(item) = pick(index) {
                store.ui(UiAction::HideBanner { id: item.id, revision: item.revision });
            },
            Step::Settings(dnd, hide_previews) => store.ui(UiAction::Settings { dnd, hide_previews }),
            Step::Clear => store.ui(UiAction::Clear),
            Step::Wait(milliseconds) => {
                now += Duration::from_millis(milliseconds.into());
                store.tick(now);
                assert!(store.deadline().is_none_or(|deadline| deadline > now), "an overdue deadline would spin");
            }
            Step::Signals => signals.extend(store.signals()),
        }
        let snapshot = store.snapshot();
        assert!(snapshot.items.len() <= MAX_ENTRIES);
        let mut ids: Vec<u32> = snapshot.items.iter().map(|item| item.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), snapshot.items.len());
        if let Some((id, _)) = snapshot.banner {
            assert!(snapshot.items.iter().any(|item| item.id == id));
        }
        assert!(snapshot.items.iter().all(|item| item.live || item.actions.is_empty()));
    }
    signals.extend(store.signals());
    for signal in signals {
        let (Signal::Closed { owner, .. } | Signal::Invoked { owner, .. }) = signal;
        assert!(owner.starts_with(":1."));
    }
});
