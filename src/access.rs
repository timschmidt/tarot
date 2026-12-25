//! The shell for screen readers and other assistive programs. See docs/ACCESSIBILITY.md.
//!
//! What such a program asks for reaches the shell's own controls, as input to egui, so it goes
//! through the same commands and the same guards as a touch. While the session is locked or
//! being locked, the shell shows only that, and the recovery screen when there is one.
use crate::{CalloopData, Compositor};
use anyhow::Result;
use smithay::reexports::calloop::{LoopHandle, ping::make_ping};
use tarot_access::{Access, Side};

pub fn start(state: &mut Compositor, handle: &LoopHandle<'static, CalloopData>) -> Result<()> {
    let (ping, source) = make_ping()?;
    handle
        .insert_source(source, |(), _, data| data.state.access_woken())
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    let access = Access::start("Tarot", Side::Shell, move |_| ping.ping());
    access.lock(state.protected());
    state.access = Some(access);
    Ok(())
}

impl Compositor {
    /// An assistive program came, went or asked for something.
    fn access_woken(&mut self) {
        let Some(access) = &self.access else {
            return;
        };
        self.ui_dirty = true;
        self.redraw = true;
        if !access.asked() {
            return;
        }
        // As with a finger: a dark display only wakes, and one at an ear is deaf. The next
        // frame of the shell, or of its recovery screen, takes the rest.
        if self.idle.dark() || self.ear.covered || (self.protected() && !self.recovery_ready()) {
            access.forget();
        }
        self.idle_activity();
        if !self.protected() {
            self.dismiss_popup_grab();
        }
    }

    /// Follow the lock. Called before anything of the new state is shown.
    pub(crate) fn access_protection(&self) {
        if let Some(access) = &self.access {
            access.lock(self.protected());
        }
    }

    /// The shell has the keys, not an app or its popup.
    pub(crate) fn shell_focused(&self) -> bool {
        self.seat
            .get_keyboard()
            .is_none_or(|keyboard| keyboard.current_focus().is_none())
    }
}
