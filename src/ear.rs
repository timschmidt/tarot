//! The phone at an ear: during a call through the earpiece, the screen is dark and
//! deaf to a cheek for as long as the proximity sensor says that something is close.
//!
//! This is not the panel's power. That goes off only behind a lock, and a caller who
//! looks at the keypad between two words must not have to unlock for it.
use crate::{CalloopData, Compositor};
use anyhow::Result;
use smithay::{
    backend::input::{ButtonState, InputBackend, InputEvent, PointerButtonEvent, TouchEvent},
    reexports::calloop::{LoopHandle, ping::make_ping},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, channel},
    },
    time::Duration,
};
use tarot_tel::{
    audio::CallAudio,
    modem::{Call, CallState, Modem, News},
};

#[derive(Default, serde::Serialize)]
pub struct State {
    /// A call whose sound may come from the earpiece.
    pub call: bool,
    /// Dark and deaf now.
    pub covered: bool,
}

/// A ringing phone is looked at, not held to an ear.
fn at_an_ear(calls: &[Call], speaker: bool) -> bool {
    !speaker
        && calls.iter().any(|call| {
            matches!(
                call.state,
                CallState::Dialing | CallState::RingingOut | CallState::Active | CallState::Held
            )
        })
}

/// Follow the calls from a thread of its own. It waits for the modem's signals, and
/// asks for the speaker's state only while there is a call.
pub fn start(handle: LoopHandle<'static, CalloopData>) -> Result<()> {
    let (ping, source) = make_ping()?;
    let call = Arc::new(AtomicBool::new(false));
    let seen = call.clone();
    handle
        .insert_source(source, move |(), _, data| {
            data.state.ear.call = seen.load(Ordering::Acquire);
            if !data.state.ear.call {
                data.state.call_covered(false);
            }
        })
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    std::thread::Builder::new()
        .name("tarot-ear".into())
        .spawn(move || {
            let tell = |now: bool| {
                if call.swap(now, Ordering::AcqRel) != now {
                    ping.ping();
                }
            };
            loop {
                if let Err(error) = follow(&tell) {
                    tracing::debug!(%error, "calls are not followed");
                }
                tell(false);
                std::thread::sleep(Duration::from_secs(30));
            }
        })?;
    Ok(())
}

/// Until the bus is gone.
fn follow(tell: &impl Fn(bool)) -> Result<()> {
    let modem = Modem::connect()?;
    let (sender, news) = channel();
    modem.listen(move |new| sender.send(new).is_ok())?;
    let mut audio = None;
    loop {
        let calls = modem.calls().unwrap_or_default();
        let live = calls.iter().any(|call| call.state.live());
        if live && audio.is_none() {
            audio = CallAudio::find();
        } else if !live {
            audio = None;
        }
        tell(at_an_ear(
            &calls,
            audio.as_ref().is_some_and(CallAudio::speaker),
        ));
        let wait = Duration::from_secs(if live { 1 } else { 120 });
        match news.recv_timeout(wait) {
            Ok(News::Changed) => while news.try_recv() == Ok(News::Changed) {},
            Err(RecvTimeoutError::Timeout) => {}
            Ok(News::Closed) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

impl Compositor {
    pub fn proximity_wanted(&self) -> bool {
        self.ear.call && !self.idle.seat_inactive && !self.sleep.gate.preparing
    }

    pub fn call_covered(&mut self, near: bool) {
        let covered = near && self.proximity_wanted();
        if covered == self.ear.covered {
            return;
        }
        self.ear.covered = covered;
        if covered {
            // The hand that lifted the phone may still be on the screen.
            self.cancel_input_sequences();
        } else if self.ear.call && self.idle.off() {
            // It went off while nobody could see it. Now somebody looks.
            self.idle_system_wake();
        }
        self.redraw = true;
    }

    /// Touches and pointers go nowhere while covered. Keys still work: volume, power.
    pub fn covered_input<I: InputBackend>(&mut self, event: &InputEvent<I>) -> bool {
        if !self.ear.covered {
            return false;
        }
        match event {
            InputEvent::TouchDown { event } => {
                self.touches.begin(i32::from(event.slot()), false);
                self.touches.cancel();
            }
            // Motion and lifting of a contact that began here stay suppressed after
            // the cover is gone, as the touch router knows.
            InputEvent::TouchUp { event } => {
                self.touches.end(i32::from(event.slot()));
            }
            InputEvent::TouchCancel { .. } => self.touches.reset(),
            InputEvent::PointerButton { event } => {
                let code = event.button_code();
                if event.state() == ButtonState::Pressed {
                    self.pointer_buttons.insert(code);
                    self.suppressed_pointer_buttons.insert(code);
                } else {
                    // One pressed before the cover was already taken from its owner.
                    self.pointer_buttons.remove(&code);
                    self.suppressed_pointer_buttons.remove(&code);
                }
            }
            InputEvent::TouchMotion { .. }
            | InputEvent::TouchFrame { .. }
            | InputEvent::PointerMotion { .. }
            | InputEvent::PointerMotionAbsolute { .. }
            | InputEvent::PointerAxis { .. } => {}
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_call_through_the_earpiece_is_held_to_an_ear() {
        let call = |state| {
            vec![Call {
                path: String::new(),
                number: String::new(),
                incoming: true,
                state,
            }]
        };
        assert!(at_an_ear(&call(CallState::Active), false));
        assert!(at_an_ear(&call(CallState::RingingOut), false));
        assert!(!at_an_ear(&call(CallState::Active), true));
        assert!(!at_an_ear(&call(CallState::RingingIn), false));
        assert!(!at_an_ear(&call(CallState::Ended), false));
        assert!(!at_an_ear(&[], false));
    }
}
