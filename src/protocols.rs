//! Small Wayland protocols that only pass things on: activation, windows shared between
//! apps, title bars and the primary selection.
//! `docs/APPLICATION_COMPATIBILITY.md` says why each is offered and which are not.
use crate::Compositor;
use smithay::{
    delegate_primary_selection, delegate_xdg_activation, delegate_xdg_decoration,
    delegate_xdg_foreign,
    reexports::{
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode,
        wayland_server::{DisplayHandle, protocol::wl_surface::WlSurface},
    },
    wayland::{
        selection::primary_selection::{PrimarySelectionHandler, PrimarySelectionState},
        shell::xdg::{
            ToplevelSurface,
            decoration::{XdgDecorationHandler, XdgDecorationState},
        },
        xdg_activation::{
            XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
        },
        xdg_foreign::{XdgForeignHandler, XdgForeignState},
    },
};
use std::time::Duration;
use tarot_core::{Command, View};

pub struct State {
    activation: XdgActivationState,
    foreign: XdgForeignState,
    primary: PrimarySelectionState,
}

impl State {
    pub fn new(display: &DisplayHandle) -> Self {
        XdgDecorationState::new::<Compositor>(display);
        Self {
            activation: XdgActivationState::new::<Compositor>(display),
            foreign: XdgForeignState::new::<Compositor>(display),
            primary: PrimarySelectionState::new::<Compositor>(display),
        }
    }
}

//
// Activation: an app may bring a window forward only on behalf of the user.
//

/// An app that starts may need this long before it can ask.
const TOKEN_LIFE: Duration = Duration::from_secs(20);

/// What the user was looking at when the token was given.
struct Granted {
    view: View,
    /// Given by Tarot, for something the user opened in the shell.
    by_shell: bool,
}

impl Compositor {
    /// A token for an app that the user starts, or whose notification they touched.
    pub fn grant_activation(&mut self) -> Option<String> {
        if self.protected() {
            return None;
        }
        self.expire_activations();
        let data = XdgActivationTokenData::default();
        data.user_data.insert_if_missing_threadsafe(|| Granted {
            view: self.shell.view,
            by_shell: true,
        });
        let (token, _) = self.protocols.activation.create_external_token(data);
        Some(token.to_string())
    }

    fn expire_activations(&mut self) {
        self.protocols
            .activation
            .retain_tokens(|_, data| data.timestamp.elapsed() < TOKEN_LIFE);
    }
}

impl XdgActivationHandler for Compositor {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.protocols.activation
    }

    /// Valid only for an app that was just touched or typed into, and is still in front.
    fn token_created(&mut self, _: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        self.expire_activations();
        let granted = !self.protected()
            && data
                .serial
                .as_ref()
                .zip(data.client_id.as_ref())
                .is_some_and(|((serial, _), client)| self.used_just_now(*serial, client));
        if granted {
            data.user_data.insert_if_missing_threadsafe(|| Granted {
                view: self.shell.view,
                by_shell: false,
            });
        } else {
            tracing::debug!(app_id = ?data.app_id, "activation token without recent input");
        }
        granted
    }

    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        // Once, whatever comes of it.
        self.protocols.activation.remove_token(&token);
        let Some(granted) = data.user_data.get::<Granted>() else {
            return;
        };
        // Someone who has gone elsewhere in the meantime is not called back.
        let still_there = self.shell.view == granted.view
            || granted.by_shell && !matches!(self.shell.view, View::App(_));
        if self.protected()
            || self.shell.system_menu_open
            || !still_there
            || data.timestamp.elapsed() >= TOKEN_LIFE
        {
            return;
        }
        // A window that is not on screen yet comes forward by itself when it is.
        if let Some(id) = self.native_id(&surface)
            && let Some(owner) = self.families.owner(id)
        {
            self.families.prefer(id);
            self.apply_command(Command::Activate(owner));
            if granted.by_shell {
                // "Opening..." waits for a new window, and there will be none.
                self.shell.launch_feedback = None;
                self.ui_dirty = true;
            }
        }
    }
}
delegate_xdg_activation!(Compositor);

//
// Foreign windows: a portal's file chooser belongs to the app that asked for it.
//

impl XdgForeignHandler for Compositor {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.protocols.foreign
    }
}
delegate_xdg_foreign!(Compositor);

//
// Title bars. The status bar shows a card's title and a card is closed with a flick, so a
// title bar of the app's own only takes space. A dialog keeps the one with its close button.
//

impl Compositor {
    fn decorate(&mut self, toplevel: &ToplevelSurface, wanted: Mode) {
        let dialog = self
            .native_id(toplevel.wl_surface())
            .is_some_and(|id| self.families.parent(id).is_some());
        let mode = if self.is_x11(toplevel.wl_surface()) {
            // The satellite would draw a title bar of its own around X11 windows.
            Mode::ServerSide
        } else if dialog {
            Mode::ClientSide
        } else {
            wanted
        };
        toplevel.with_pending_state(|state| state.decoration_mode = Some(mode));
        if toplevel.is_initial_configure_sent() {
            toplevel.send_configure();
        }
    }
}

impl XdgDecorationHandler for Compositor {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        self.decorate(&toplevel, Mode::ServerSide);
    }
    /// An app with controls in its title bar asks to keep it, and does.
    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: Mode) {
        self.decorate(&toplevel, mode);
    }
    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        self.decorate(&toplevel, Mode::ServerSide);
    }
}
delegate_xdg_decoration!(Compositor);

//
// Primary selection: what is selected in one app is pasted in another with a middle click.
// It follows the keyboard focus and the lock as the clipboard does.
//

impl PrimarySelectionHandler for Compositor {
    fn primary_selection_state(&self) -> &PrimarySelectionState {
        &self.protocols.primary
    }
}
delegate_primary_selection!(Compositor);
