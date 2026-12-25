// Adapted from Smithay smallvil v0.7.0 (MIT).
// Copyright (c) 2017 Victor Berger and Victoria Brekenfeld.
// See third-party/Smithay-MIT.txt for the license.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    sync::Arc,
    time::Instant,
};
use tarot_core::{Command, Effect, Layout, ShellModel, View, WindowId};

use smithay::{
    backend::allocator::{Format, dmabuf::Dmabuf},
    desktop::{PopupManager, Space, Window, WindowSurfaceType},
    input::{Seat, SeatState},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction, generic::Generic,
        },
        wayland_server::{
            Display, DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        dmabuf::{DmabufFeedbackBuilder, DmabufGlobal, DmabufState},
        fractional_scale::FractionalScaleManagerState,
        input_method::InputMethodManagerState,
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        session_lock::SessionLockManagerState,
        shell::{wlr_layer::WlrLayerShellState, xdg::XdgShellState},
        shm::ShmState,
        socket::ListeningSocketSource,
        text_input::TextInputManagerState,
        viewporter::ViewporterState,
        virtual_keyboard::VirtualKeyboardManagerState,
    },
};

use crate::CalloopData;

pub type DmabufImporter = Box<dyn FnMut(&Dmabuf) -> bool>;

pub struct Compositor {
    pub access: Option<tarot_access::Access>,
    pub app_menus: crate::app_menus::State,
    pub start_time: std::time::Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub xwayland: crate::xwayland::State,

    pub space: Space<Window>,
    pub families: crate::families::Families,
    pub loop_signal: LoopSignal,
    pub loop_handle: LoopHandle<'static, CalloopData>,

    // Smithay State
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub xdg_dialog_state: smithay::wayland::shell::xdg::dialog::XdgDialogState,
    pub shm_state: ShmState,
    pub viewporter_state: ViewporterState,
    pub fractional_scale_state: FractionalScaleManagerState,
    pub dmabuf_state: DmabufState,
    pub dmabuf_global: Option<DmabufGlobal>,
    pub dmabuf_importer: Option<DmabufImporter>,
    pub output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Compositor>,
    pub session_lock_state: SessionLockManagerState,
    pub protection: crate::lock::Protection,
    pub sleep: crate::sleep::State,
    pub idle: crate::idle::State,
    pub idle_notify: crate::idle_notify::State,
    pub protocols: crate::protocols::State,
    pub session_idle: crate::session_idle_host::State,
    pub session_idle_worker: Option<tarot::session_idle::Worker>,
    pub boot_settings: Option<crate::boot_settings::Server>,
    pub sleep_policy_settings: Option<crate::sleep_policy_settings::Server>,
    pub hardware: crate::hardware::State,
    pub buttons_lights: crate::buttons_lights::State,
    pub locker: Option<crate::lock::ManagedLocker>,
    pub pointer_buttons: HashSet<u32>,
    pub suppressed_pointer_buttons: HashSet<u32>,
    pub data_device_state: DataDeviceState,
    pub drag: crate::drag::State,
    pub text_input_manager_state: TextInputManagerState,
    pub input_method_manager_state: InputMethodManagerState,
    pub layer_shell_state: WlrLayerShellState,
    pub virtual_keyboard_state: VirtualKeyboardManagerState,
    pub keyboard: Option<crate::keyboard::KeyboardSurface>,
    /// An overlay requested by the Keyboard button before the keyboard
    /// process has created its surface; applied when the surface appears.
    pub keyboard_overlay_requested: bool,
    pub input_method: Option<crate::input_method_process::ManagedInputMethod>,
    pub portal: Option<crate::portal::Portal>,
    pub screenshots: crate::screenshots::State,
    pub notifications: Option<crate::notifications::Server>,
    pub preferences: Option<crate::preferences::Server>,
    pub icons: Option<crate::icons::Server>,
    pub people: Option<crate::people::Server>,
    pub system_services: Option<crate::power::Server>,
    pub network: Option<crate::network::Server>,
    pub bluetooth: Option<crate::bluetooth::Server>,
    pub authorization: Option<crate::authorization::Server>,
    pub audio: Option<crate::audio::Server>,
    pub audio_inhibit: Option<crate::audio_inhibit::Server>,
    pub feedback: Option<crate::feedback::Server>,
    pub media: Option<crate::media::Server>,
    pub popups: PopupManager,
    pub popup_grab: Option<smithay::desktop::PopupGrab<Self>>,
    pub popup_owner: Option<WindowId>,
    pub popup_input: VecDeque<crate::popups::UserInput>,

    pub seat: Seat<Self>,
    pub shell: ShellModel,
    pub animation: tarot_core::motion::Animator,
    pub presentation: tarot_core::motion::Presentation,
    pub presented_windows: HashMap<WindowId, crate::focus::RenderGeometry>,
    pub presented_surfaces: HashMap<WlSurface, crate::focus::SurfacePlacement>,
    pub metrics: crate::metrics::RenderMetrics,
    pub app_events: Option<smithay::reexports::calloop::channel::Sender<crate::apps::AppEvent>>,
    pub ui_events: Vec<egui::Event>,
    pub ui_dirty: bool,
    pub redraw: bool,
    pub repaint_at: Option<Instant>,
    /// Something of the shell's is on its way and looks different in the next frame.
    pub moving: bool,
    pub frame_clock: tarot_core::frame::FrameClock,
    pub frame_callback_at: Option<Instant>,
    pub frame_callback_timer_pending: bool,
    pub hidden_frame_clock: tarot_core::frame::FrameClock,
    pub hidden_frame_callback_at: Option<Instant>,
    pub hidden_frame_callback_timer_pending: bool,
    pub layout: Layout,
    pub notification_motion: tarot_core::notifications::WellMotion,
    pub output_geometry: tarot_core::orientation::OutputGeometry,
    pub sensors: Option<crate::sensors::Server>,
    pub ear: crate::ear::State,
    pub airplane: Option<crate::airplane::Server>,
    pub scale: tarot_core::scale::Scale,
    pub next_window_id: u64,
    pub pointer_shell_owned: Option<bool>,
    pub shell_pointer_position: egui::Pos2,
    pub shell_pointer_present: bool,
    pub gestures: tarot_core::gesture::GestureRecognizer,
    pub gesture_started: Option<Instant>,
    pub touches: tarot_core::touch::TouchRouter,
    pub native_contacts: HashMap<smithay::backend::input::TouchSlot, (Point<f64, Logical>, u32)>,
    pub intercepted_keys: HashSet<u32>,
    pub(crate) shell_keys: crate::input::ShellKeys,
    pub snapshot: Option<std::path::PathBuf>,
    pub snapshot_after: std::time::Duration,
    pub snapshot_error: Option<String>,
    pub fatal_error: Option<String>,
}

impl Compositor {
    pub fn native_export_peer(
        &self,
        surface: &WlSurface,
    ) -> Option<(
        Arc<tarot::process_identity::Process>,
        tarot::native_menu::transport::Lease,
    )> {
        use smithay::reexports::wayland_server::Resource;
        let client = self.display_handle.get_client(surface.id()).ok()?;
        let data = client.get_data::<ClientState>()?;
        if data.trusted_input_method || data.locker.is_some() {
            return None;
        }
        let lease = data.export_authority.as_ref()?.lease();
        if !lease.is_active() {
            return None;
        }
        let process = data.peer_process.as_ref()?;
        process.is_live().ok()?.then(|| (process.clone(), lease))
    }

    pub fn new(event_loop: &mut EventLoop<'static, CalloopData>, display: Display<Self>) -> Self {
        let start_time = std::time::Instant::now();

        let dh = display.handle();

        let compositor_state = CompositorState::new::<Self>(&dh);
        // Capabilities are assigned per window after effective parent hints.
        let xdg_shell_state = XdgShellState::new_with_capabilities::<Self>(&dh, Vec::new());
        let xdg_dialog_state =
            smithay::wayland::shell::xdg::dialog::XdgDialogState::new::<Self>(&dh);
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let viewporter_state = ViewporterState::new::<Self>(&dh);
        let fractional_scale_state = FractionalScaleManagerState::new::<Self>(&dh);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let mut seat_state = SeatState::new();
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let text_input_manager_state = TextInputManagerState::new::<Self>(&dh);
        let input_method_manager_state = InputMethodManagerState::new::<Self, _>(&dh, |client| {
            client
                .get_data::<ClientState>()
                .is_some_and(|data| data.trusted_input_method)
        });
        let layer_shell_state = WlrLayerShellState::new_with_filter::<Self, _>(&dh, |client| {
            client
                .get_data::<ClientState>()
                .is_some_and(|data| data.trusted_input_method)
        });
        let virtual_keyboard_state = VirtualKeyboardManagerState::new::<Self, _>(&dh, |client| {
            client
                .get_data::<ClientState>()
                .is_some_and(|data| data.trusted_input_method)
        });
        let session_lock_state = SessionLockManagerState::new::<Self, _>(&dh, |client| {
            client
                .get_data::<ClientState>()
                .and_then(|d| d.locker.as_ref())
                .is_some_and(|p| {
                    p.allowed.load(std::sync::atomic::Ordering::Acquire)
                        && p.connected.load(std::sync::atomic::Ordering::Acquire)
                })
        });
        let popups = PopupManager::default();
        smithay::wayland::idle_inhibit::IdleInhibitManagerState::new::<Self>(&dh);

        // A seat is a group of keyboards, pointer and touch devices.
        // A seat typically has a pointer and maintains a keyboard focus and a pointer focus.
        let mut seat: Seat<Self> = seat_state.new_wl_seat(&dh, "winit");

        // Notify clients that we have a keyboard, for the sake of the example we assume that keyboard is always present.
        // You may want to track keyboard hot-plug in real compositor.
        seat.add_keyboard(Default::default(), 200, 25).unwrap();

        // Notify clients that we have a pointer (mouse)
        // Here we assume that there is always pointer plugged in
        seat.add_pointer();
        seat.add_touch();

        // A space represents a two-dimensional plane. Windows and Outputs can be mapped onto it.
        //
        // Windows get a position and stacking order through mapping.
        // Outputs become views of a part of the Space and can be rendered via Space::render_output.
        let space = Space::default();

        let socket_name = Self::init_wayland_listener(display, event_loop);

        // Get the loop signal, used to stop the event loop
        let loop_signal = event_loop.get_signal();

        let mut shell = ShellModel::default();
        shell.advance_menus(std::time::Duration::ZERO);
        let app_menus = crate::app_menus::State::new(&dh, event_loop.handle());
        let idle_notify = crate::idle_notify::State::new(&dh);
        let protocols = crate::protocols::State::new(&dh);
        Self {
            access: None,
            app_menus,
            start_time,
            display_handle: dh,
            xwayland: Default::default(),

            space,
            families: Default::default(),
            loop_signal,
            loop_handle: event_loop.handle(),
            socket_name,

            compositor_state,
            xdg_shell_state,
            xdg_dialog_state,
            shm_state,
            viewporter_state,
            fractional_scale_state,
            dmabuf_state: DmabufState::new(),
            dmabuf_global: None,
            dmabuf_importer: None,
            output_manager_state,
            seat_state,
            data_device_state,
            drag: Default::default(),
            session_lock_state,
            protection: Default::default(),
            sleep: Default::default(),
            idle: Default::default(),
            idle_notify,
            protocols,
            session_idle: Default::default(),
            session_idle_worker: None,
            boot_settings: None,
            sleep_policy_settings: None,
            hardware: Default::default(),
            buttons_lights: Default::default(),
            locker: None,
            pointer_buttons: Default::default(),
            suppressed_pointer_buttons: Default::default(),
            text_input_manager_state,
            input_method_manager_state,
            layer_shell_state,
            virtual_keyboard_state,
            keyboard: None,
            keyboard_overlay_requested: false,
            input_method: None,
            portal: None,
            screenshots: Default::default(),
            notifications: None,
            preferences: None,
            icons: None,
            people: None,
            system_services: None,
            network: None,
            bluetooth: None,
            authorization: None,
            audio: None,
            audio_inhibit: None,
            feedback: None,
            media: None,
            popups,
            popup_grab: None,
            popup_owner: None,
            popup_input: VecDeque::new(),
            seat,
            shell,
            animation: Default::default(),
            presentation: Default::default(),
            presented_windows: Default::default(),
            presented_surfaces: Default::default(),
            ui_events: Vec::new(),
            ui_dirty: true,
            redraw: true,
            repaint_at: None,
            moving: false,
            frame_clock: Default::default(),
            frame_callback_at: None,
            frame_callback_timer_pending: false,
            hidden_frame_clock: tarot_core::frame::FrameClock::from_refresh_millihz(4_000),
            hidden_frame_callback_at: None,
            hidden_frame_callback_timer_pending: false,
            layout: Layout {
                width: 360.0,
                height: 720.0,
                notification_height: 0.0,
                keyboard_height: 0.0,
            },
            scale: Default::default(),
            notification_motion: Default::default(),
            output_geometry: Default::default(),
            sensors: None,
            ear: Default::default(),
            airplane: None,
            next_window_id: 0,
            metrics: Default::default(),
            app_events: None,
            pointer_shell_owned: None,
            shell_pointer_position: egui::Pos2::ZERO,
            shell_pointer_present: false,
            gestures: Default::default(),
            gesture_started: None,
            touches: Default::default(),
            native_contacts: Default::default(),
            intercepted_keys: HashSet::new(),
            shell_keys: crate::input::ShellKeys::default(),
            snapshot: None,
            snapshot_after: std::time::Duration::ZERO,
            snapshot_error: None,
            fatal_error: None,
        }
    }

    fn init_wayland_listener(
        display: Display<Compositor>,
        event_loop: &mut EventLoop<CalloopData>,
    ) -> OsString {
        // Creates a new listening socket, automatically choosing the next available `wayland` socket name.
        let listening_socket = ListeningSocketSource::new_auto().unwrap();

        // Get the name of the listening socket.
        // Clients will connect to this socket.
        let socket_name = listening_socket.socket_name().to_os_string();

        let loop_handle = event_loop.handle();

        loop_handle
            .insert_source(listening_socket, move |client_stream, _, state| {
                // A retained process descriptor belongs to this actual accepted
                // peer. Unsupported kernels keep ordinary Wayland/card support;
                // they cannot authorize exported application commands.
                let peer_process = match tarot::process_identity::Process::from_peer(&client_stream)
                {
                    Ok(process) => Some(Arc::new(process)),
                    Err(error) => {
                        tracing::debug!(%error, "native export process ownership unavailable");
                        None
                    }
                };
                let x11 = state.state.xwayland.is_satellite(&client_stream);
                if let Err(error) = state.display_handle.insert_client(
                    client_stream,
                    Arc::new(ClientState {
                        peer_process,
                        export_authority: Some(Default::default()),
                        x11,
                        ..Default::default()
                    }),
                ) {
                    tracing::warn!(%error, "accepting Wayland client");
                }
            })
            .expect("Failed to init the wayland event source.");

        // You also need to add the display itself to the event loop, so that client events will be processed by wayland-server.
        loop_handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, state| {
                    let lock_surface_was_alive = state
                        .state
                        .protection
                        .surface
                        .as_ref()
                        .map(|(_, s)| s.alive());
                    // Safety: we don't drop the display
                    unsafe {
                        if let Err(error) = display.get_mut().dispatch_clients(&mut state.state) {
                            tracing::warn!(%error, "dispatching Wayland clients");
                        }
                    }
                    if state.state.protected() {
                        state.state.check_locker();
                        state.state.refresh_lock_focus();
                        if lock_surface_was_alive
                            != state
                                .state
                                .protection
                                .surface
                                .as_ref()
                                .map(|(_, s)| s.alive())
                        {
                            state.state.clear_protected_focus();
                            state.state.redraw = true;
                        }
                    }
                    Ok(PostAction::Continue)
                },
            )
            .unwrap();

        socket_name
    }

    pub fn enable_dmabuf(
        &mut self,
        formats: Vec<Format>,
        device: Option<u64>,
        importer: DmabufImporter,
    ) -> anyhow::Result<()> {
        if formats.is_empty() {
            return Ok(());
        }
        let count = formats.len();
        let global = if let Some(device) = device {
            let feedback = DmabufFeedbackBuilder::new(device, formats).build()?;
            self.dmabuf_state
                .create_global_with_default_feedback::<Self>(&self.display_handle, &feedback)
        } else {
            self.dmabuf_state
                .create_global::<Self>(&self.display_handle, formats)
        };
        self.dmabuf_importer = Some(importer);
        self.dmabuf_global = Some(global);
        tracing::info!(
            format_count = count,
            ?device,
            "DMA-BUF client import enabled"
        );
        Ok(())
    }

    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(crate::focus::SurfaceFocus, Point<f64, Logical>)> {
        if self.protected() {
            return self.lock_surface_under();
        }
        if tarot_core::notifications::overlay_contains(
            &self.shell,
            self.layout,
            pos.x as f32,
            pos.y as f32,
        ) {
            return None;
        }
        if let Some(focus) = self.keyboard_surface_under(pos) {
            // The keyboard takes no dragged items, and hides the app there.
            return (!self.drag.active()).then_some(focus);
        }
        if !matches!(self.shell.view, View::App(_))
            || !self
                .active_input_area()
                .contains(pos.x as f32, pos.y as f32)
        {
            return None;
        }
        let View::App(active) = self.shell.view else {
            return None;
        };
        if !self
            .presentation
            .window(active)?
            .contains(pos.x as f32, pos.y as f32)
        {
            return None;
        }
        self.families
            .members(active)
            .into_iter()
            .rev()
            .find_map(|id| {
                if !self.families.accepts(id) {
                    return None;
                }
                let window = self.native_window(id)?;
                let local = self.presented_windows.get(&id)?.to_window(pos);
                window
                    .surface_under(local, WindowSurfaceType::ALL)
                    .map(|(surface, _)| (surface.into(), (0.0, 0.0).into()))
            })
    }

    pub fn apply_command(&mut self, command: Command) {
        if self.protected() {
            return;
        }
        self.advance_menu_clock();
        if matches!(
            command,
            Command::Home
                | Command::Overview
                | Command::Launcher
                | Command::Activate(_)
                | Command::Launch(_)
                | Command::QuickLaunch(_)
                | Command::EditFavorites(_)
        ) {
            let effects = self.shell.cancel_platform_input();
            self.apply_effects(effects);
        }
        if command == Command::CancelGesture {
            self.cancel_input_sequences();
            return;
        }
        let previous = self.shell.view;
        let selected = self.shell.selected;
        let menu = self.shell.card_menu_open;
        let dashboard = self.shell.notifications_open;
        let system_menu = self.shell.system_menu_open;
        let system_page = self.shell.system_page;
        let top_menu_revision = self.shell.menus.revision;
        let favorites = self.shell.favorites.clone();
        let editing_favorites = self.shell.editing_favorites;
        let launcher = (
            self.shell.launcher.settings.clone(),
            self.shell.launcher.menu_open,
            self.shell
                .launcher
                .rename
                .as_ref()
                .map(|r| (r.page, self.shell.launcher.name_epoch)),
            self.shell.launcher.search_open,
        );
        let deck: Vec<_> = self
            .shell
            .cards
            .iter()
            .map(|card| (card.id, card.stack))
            .collect();
        let effects = self.shell.apply(command);
        if previous != self.shell.view
            || favorites != self.shell.favorites
            || editing_favorites != self.shell.editing_favorites
            || launcher
                != (
                    self.shell.launcher.settings.clone(),
                    self.shell.launcher.menu_open,
                    self.shell
                        .launcher
                        .rename
                        .as_ref()
                        .map(|r| (r.page, self.shell.launcher.name_epoch)),
                    self.shell.launcher.search_open,
                )
            || selected != self.shell.selected
            || menu != self.shell.card_menu_open
            || dashboard != self.shell.notifications_open
            || system_menu != self.shell.system_menu_open
            || system_page != self.shell.system_page
            || top_menu_revision != self.shell.menus.revision
            || deck
                != self
                    .shell
                    .cards
                    .iter()
                    .map(|card| (card.id, card.stack))
                    .collect::<Vec<_>>()
        {
            self.cancel_input_sequences();
        }
        if (system_menu != self.shell.system_menu_open || system_page != self.shell.system_page)
            && let Some(server) = &self.system_services
        {
            server.watch(
                self.shell.system_menu_open
                    && self.shell.system_page != tarot_core::SystemPage::Activity,
            );
        }
        self.apply_effects(effects);
        if (system_menu != self.shell.system_menu_open || system_page != self.shell.system_page)
            && let Some(network) = &self.network
        {
            network.watch(
                self.shell.system_menu_open
                    && self.shell.system_page == tarot_core::SystemPage::Wifi,
            );
        }
        self.ui_dirty = true;
        self.redraw = true;
        self.refresh_keyboard();
    }

    pub fn advance_presentation(&mut self) {
        self.advance_presentation_at(self.start_time.elapsed());
    }

    pub(crate) fn advance_presentation_at(&mut self, now: std::time::Duration) {
        self.advance_menu_clock();
        if let Some(started) = self.gesture_started {
            self.gestures.tick_elapsed(started.elapsed());
        }
        if let Some(delay) = self.gestures.wake_after() {
            let deadline = Instant::now() + delay;
            self.repaint_at = Some(self.repaint_at.map_or(deadline, |old| old.min(deadline)));
        }
        let height = self.notification_motion.sample(now);
        if self.layout.notification_height != height {
            self.layout.notification_height = height;
            self.ui_dirty = true;
            self.redraw = true;
        }
        let configured_layout = self.configured_layout();
        let duration = self
            .notification_motion
            .moving(now)
            .then_some(tarot_core::notifications::WellMotion::DURATION);
        let (mut frame, moving) = self.animation.advance_with_duration(
            &self.shell,
            configured_layout,
            self.gestures.preview(),
            now,
            duration,
        );
        self.expand_fullscreen_frame(&mut frame);
        if frame != self.presentation {
            self.presentation = frame;
            self.ui_dirty = true;
        }
        self.moving = moving || self.shell.menu_visual().moving;
        if self.moving {
            let deadline = Instant::now() + std::time::Duration::from_millis(16);
            self.repaint_at = Some(self.repaint_at.map_or(deadline, |old| old.min(deadline)));
        }
    }

    fn advance_menu_clock(&mut self) {
        if self.protected() {
            return;
        }
        let visual = self.shell.menu_visual();
        self.shell.advance_menus(self.start_time.elapsed());
        if visual != self.shell.menu_visual() {
            self.ui_dirty = true;
            self.redraw = true;
        }
    }

    pub(crate) fn menu_retirement_token(&self) -> Option<u64> {
        if self.protected() {
            None
        } else {
            self.shell.menu_retirement_token()
        }
    }

    pub(crate) fn menu_frame_presented(&mut self, revision: u64) {
        if self.protected() {
            return;
        }
        let was_open = self.shell.system_menu_open;
        let effects = self.shell.present_menus(revision);
        if was_open && !self.shell.system_menu_open {
            self.cancel_input_sequences();
            self.apply_effects(effects);
            if let Some(server) = &self.system_services {
                server.watch(false);
            }
            if let Some(network) = &self.network {
                network.watch(false);
            }
            self.refresh_keyboard();
            self.ui_dirty = true;
            self.redraw = true;
        }
    }

    pub(crate) fn reconfigure_menu_motion(&mut self) {
        let was_open = self.shell.system_menu_open;
        let effects = self.shell.reconfigure_menus(self.start_time.elapsed());
        self.apply_effects(effects);
        if was_open && !self.shell.system_menu_open {
            if let Some(server) = &self.system_services {
                server.watch(false);
            }
            if let Some(network) = &self.network {
                network.watch(false);
            }
            self.refresh_keyboard();
        }
        self.ui_dirty = true;
        self.redraw = true;
    }

    /// Send a control the media snapshot already accepted as pending.
    pub fn media_control(&mut self, control: tarot_core::media::Control) {
        if !self
            .media
            .as_ref()
            .is_some_and(|server| server.control(control))
        {
            self.shell.media.pending = None;
            self.shell.media.error = Some("Media controls are busy".into());
        }
    }
    pub fn apply_effects(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            if self.protected()
                && !matches!(
                    effect,
                    Effect::Network(tarot_core::network::UiAction::CancelSecrets { .. })
                        | Effect::Feedback(tarot_core::feedback::UiAction::StopTest)
                        | Effect::Authorization(tarot_core::authorization::UiAction::Cancel { .. })
                        | Effect::Bluetooth(tarot_core::bluetooth::UiAction::Reply {
                            answer: tarot_core::bluetooth::Answer::Reject,
                            ..
                        })
                        | Effect::Bluetooth(tarot_core::bluetooth::UiAction::CancelPairing)
                        | Effect::PortalAnswer { .. }
                        // The flashlight works locked: the programmable key and
                        // the Jelly Star's double chop switch it from the lock.
                        | Effect::Flashlight(_)
                )
            {
                continue;
            }
            match effect {
                Effect::NativeMenu { owner, stamp, id } => {
                    self.dispatch_app_menu(owner, stamp, id);
                }
                Effect::OpenUri { generation, uri } => {
                    if let Some(sender) = &self.app_events {
                        let _ = sender.send(crate::apps::AppEvent::OpenUri {
                            generation,
                            search_revision: self.shell.search.revision,
                            uri,
                        });
                    }
                }
                Effect::LoadIcon { id, icon } => {
                    if !self
                        .icons
                        .as_ref()
                        .is_some_and(|server| server.request(id.clone(), icon))
                    {
                        self.shell.icons.complete(id, None);
                    }
                }
                Effect::IdleTimeouts(settings) => {
                    if self.shell.display.idle_configurable && settings.valid() {
                        if let Some(policy) = &mut self.idle.policy {
                            policy.set_timeouts(settings, self.shell.display.panel_power_available);
                        }
                        self.shell.display.idle = settings;
                        self.persist_display_preferences();
                    }
                }
                Effect::SleepSettings(settings) => {
                    if self.shell.display.idle_configurable && settings.valid() {
                        self.shell.display.sleep = settings;
                        self.persist_display_preferences();
                    }
                }
                Effect::BootDestination(choice) => {
                    if !self
                        .boot_settings
                        .as_ref()
                        .is_some_and(|server| server.request(choice))
                    {
                        let boot = &mut self.shell.display.boot;
                        boot.pending = None;
                        boot.error = Some("Startup setting is busy; try again".into());
                    }
                }
                Effect::RefreshSystemSettings => {
                    if let Some(server) = &self.boot_settings {
                        server.refresh();
                    }
                    if let Some(server) = &self.sleep_policy_settings {
                        server.refresh();
                    }
                }
                Effect::SleepPolicy(enabled) => {
                    if !self
                        .sleep_policy_settings
                        .as_ref()
                        .is_some_and(|server| server.request(enabled))
                    {
                        let policy = &mut self.shell.display.sleep_policy;
                        policy.pending = None;
                        policy.error = Some("Sleep policy is busy; try again".into());
                    }
                }
                Effect::Airplane(on) => {
                    if !self
                        .airplane
                        .as_ref()
                        .is_some_and(|server| server.request(on))
                    {
                        self.shell.airplane.pending = None;
                    }
                }
                Effect::RotationLock(locked) => {
                    if locked {
                        self.output_geometry.requested = None;
                    }
                    self.persist_display_preferences();
                }
                Effect::ButtonsLightsSettings(settings) => {
                    if let Some(server) = &self.preferences {
                        server.handle.buttons_lights(settings);
                    }
                }
                Effect::Flashlight(on) => self.switch_flashlight(on),
                Effect::Appearance(settings) => self.set_appearance(settings),
                Effect::AndroidSettings(settings) => {
                    if let Some(server) = &self.preferences {
                        server.handle.android(settings);
                        self.refresh_preferences_status();
                    }
                }
                Effect::AndroidSession(session) => {
                    if let Some(sender) = &self.app_events {
                        let _ = sender.send(crate::apps::AppEvent::AndroidSession(session));
                    }
                }
                Effect::RemoveAndroidApp(package) => {
                    if let Some(sender) = &self.app_events {
                        let _ = sender.send(crate::apps::AppEvent::RemoveAndroidApp(package));
                    }
                }
                Effect::Lock => {
                    if let Err(error) = self.request_lock() {
                        tracing::warn!(%error,"lock request rejected");
                    }
                }
                Effect::PortalAnswer { id, answer } => self.portal_answer(id, answer),
                Effect::Authorization(action) => {
                    if let Some(server) = &self.authorization
                        && server.action(action).is_err()
                    {
                        // A raced question or unavailable bounded queue must not
                        // leave optimistic Checking state with private entry.
                        if let Some(cancel) = self.shell.authorization.cancel() {
                            let _ = server.action(cancel);
                        }
                        self.shell.authorization.snapshot.error =
                            Some("Authentication question ended".into());
                        self.apply_command(Command::SystemMenuOpen(false));
                    }
                }
                Effect::Bluetooth(action) => {
                    if let Some(server) = &self.bluetooth
                        && let Err(error) = server.action(action)
                    {
                        self.shell.bluetooth.action_error = Some(error.to_string());
                    }
                }
                Effect::Network(action) => {
                    let reply = matches!(
                        action,
                        tarot_core::network::UiAction::Secrets { .. }
                            | tarot_core::network::UiAction::CancelSecrets { .. }
                    );
                    if let Some(server) = &self.network {
                        match server.action(action) {
                            Ok(()) => {
                                if !reply {
                                    self.shell.network.busy = true;
                                }
                            }
                            Err(error) => self.shell.network.action_error = Some(error.to_string()),
                        }
                    }
                }
                Effect::Audio(action) => {
                    if let Some(server) = &self.audio {
                        match server.action(action.clone()) {
                            Ok(()) => self.shell.audio.pending = Some(action),
                            Err(error) => self.shell.audio.action_error = Some(error.to_string()),
                        }
                    }
                }
                Effect::Media(control) => self.media_control(control),
                Effect::Feedback(action) => {
                    if let Some(server) = &self.feedback {
                        match server.action(action) {
                            Ok(()) => match action {
                                tarot_core::feedback::UiAction::Profile { profile, .. } => {
                                    self.shell.feedback.pending = Some(profile)
                                }
                                tarot_core::feedback::UiAction::Test { .. } => {
                                    self.shell.feedback.test_active = true;
                                    self.shell.feedback.test_result = None;
                                }
                                _ => {}
                            },
                            Err(error) => {
                                self.shell.feedback.action_error = Some(error.to_string())
                            }
                        }
                    }
                }
                Effect::Power(action) => {
                    if let Some(server) = &self.system_services {
                        match server.action(action.clone()) {
                            Ok(()) => {
                                let tarot_core::power::UiAction::Brightness { percent } = action;
                                self.shell.power.brightness.pending_percent = Some(percent);
                            }
                            Err(error) => {
                                self.shell.power.brightness.action_error = Some(error.to_string())
                            }
                        }
                    }
                }
                Effect::Notification(action) => {
                    let invoked =
                        matches!(action, tarot_core::notifications::UiAction::Invoke { .. });
                    let activation = invoked.then(|| self.grant_activation()).flatten();
                    if let Some(server) = &self.notifications
                        && let Err(error) = server.action(action, activation)
                    {
                        self.shell.notifications.error = Some(error.to_string());
                    }
                }
                Effect::AppBack(id) => self.send_app_back(id),
                Effect::ToggleKeyboard => crate::input_method_process::toggle(self),
                Effect::ShellKey(action) => {
                    match action {
                        tarot_core::KeyboardAction::Text(text) => {
                            self.ui_events.push(egui::Event::Text(text))
                        }
                        tarot_core::KeyboardAction::Backspace
                        | tarot_core::KeyboardAction::Enter => {
                            let key = if action == tarot_core::KeyboardAction::Backspace {
                                egui::Key::Backspace
                            } else {
                                egui::Key::Enter
                            };
                            for pressed in [true, false] {
                                self.ui_events.push(egui::Event::Key {
                                    key,
                                    physical_key: None,
                                    pressed,
                                    repeat: false,
                                    modifiers: egui::Modifiers::NONE,
                                });
                            }
                        }
                        tarot_core::KeyboardAction::Hide => {}
                    }
                    self.ui_dirty = true;
                    self.redraw = true;
                }
                Effect::Focus(id) => {
                    let id = if self.shell.system_menu_open {
                        None
                    } else {
                        id
                    };
                    let windows: Vec<_> = self.space.elements().cloned().collect();
                    let focused = id.and_then(|id| self.focused_window(id));
                    for window in &windows {
                        window.set_activated(focused.as_ref() == Some(window));
                        if let Some(toplevel) = window.toplevel()
                            && toplevel.is_initial_configure_sent()
                        {
                            toplevel.send_pending_configure();
                        }
                    }
                    let surface = focused.and_then(|window| {
                        window
                            .toplevel()
                            .map(|toplevel| toplevel.wl_surface().clone())
                    });
                    if let Some(keyboard) = self.seat.get_keyboard() {
                        if surface.is_some() {
                            keyboard.set_focus(
                                self,
                                surface,
                                smithay::utils::SERIAL_COUNTER.next_serial(),
                            );
                        } else {
                            self.retire_keyboard_input(&keyboard);
                        }
                    }
                }
                Effect::RequestClose(id) => {
                    if let Some(window) = self
                        .space
                        .elements()
                        .find(|window| window.user_data().get::<WindowId>() == Some(&id))
                        && let Some(toplevel) = window.toplevel()
                    {
                        toplevel.send_close();
                    }
                }
                Effect::Launch(id) => self.launch(id, Vec::new()),
                Effect::LaunchWith { id, arguments } => self.launch(id, arguments),
                Effect::Favorites(favorites) => {
                    if let Some(server) = &self.preferences {
                        server.handle.favorites(favorites);
                        self.refresh_preferences_status();
                    }
                }
                Effect::Launcher(settings) => {
                    if let Some(server) = &self.preferences {
                        server.handle.launcher(settings);
                        self.refresh_preferences_status();
                    }
                }
            }
        }
        self.refresh_keyboard();
    }

    fn launch(&self, id: String, arguments: Vec<String>) {
        if let Some(sender) = &self.app_events
            && let Some(feedback) = &self.shell.launch_feedback
        {
            let _ = sender.send(crate::apps::AppEvent::Launch {
                id,
                arguments,
                generation: feedback.generation,
            });
        }
    }

    /// Back for an app with a documented integration: Waydroid's and Lepton's
    /// composer forwards Linux key codes to Android, whose generic layout maps
    /// KEY_BACK (158) to Back. Sent only while that app's window has keyboard focus.
    fn send_app_back(&mut self, id: tarot_core::WindowId) {
        use smithay::input::keyboard::{FilterResult, Keycode};
        const KEY_BACK: u32 = 158;
        let Some(window) = self.focused_window(id) else {
            return;
        };
        let Some(surface) = window.toplevel().map(|t| t.wl_surface().clone()) else {
            return;
        };
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        if keyboard
            .current_focus()
            .is_none_or(|focus| focus != surface)
        {
            return;
        }
        let time = self.start_time.elapsed().as_millis() as u32;
        for state in [
            smithay::backend::input::KeyState::Pressed,
            smithay::backend::input::KeyState::Released,
        ] {
            keyboard.input::<(), _>(
                self,
                Keycode::new(KEY_BACK + 8),
                state,
                smithay::utils::SERIAL_COUNTER.next_serial(),
                time,
                |_, _, _| FilterResult::Forward,
            );
        }
    }

    pub fn configure_windows(&mut self) {
        self.configure_keyboard();
        let content = self.layout.content();
        let windows: Vec<_> = self.space.elements().cloned().collect();
        for window in windows {
            self.space
                .map_element(window.clone(), (content.x as i32, content.y as i32), false);
            self.configure_window_state(&window);
            if let Some(toplevel) = window.toplevel() {
                // Parent/size hints arrive between role creation and the
                // initial bufferless commit. Sending here earlier can make a
                // natural Qt dialog adopt the app's fullscreen dimensions.
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
        }
    }
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
    pub peer_process: Option<Arc<tarot::process_identity::Process>>,
    pub export_authority: Option<tarot::native_menu::transport::Authority>,
    pub trusted_input_method: bool,
    /// The satellite that shows X11 windows; its surfaces are X11 programs'.
    pub x11: bool,
    pub locker: Option<Arc<crate::lock::Permission>>,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {
        if let Some(authority) = &self.export_authority {
            authority.retire();
        }
        if let Some(permission) = &self.locker {
            permission
                .allowed
                .store(false, std::sync::atomic::Ordering::Release);
            permission
                .connected
                .store(false, std::sync::atomic::Ordering::Release);
            permission.ping.ping();
        }
    }
}

#[cfg(test)]
mod export_peer_tests {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};

    #[test]
    fn disconnect_retires_client_authority_while_its_process_survives() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("peer.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let socket = UnixStream::connect(&path).unwrap();
        let (accepted, _) = listener.accept().unwrap();
        let peer = Arc::new(tarot::process_identity::Process::from_peer(&accepted).unwrap());
        let data = Arc::new(ClientState {
            peer_process: Some(peer.clone()),
            export_authority: Some(Default::default()),
            ..Default::default()
        });
        let lease = data.export_authority.as_ref().unwrap().lease();
        let mut display = Display::<()>::new().unwrap();
        let _client = display.handle().insert_client(accepted, data).unwrap();
        assert!(lease.is_active());
        drop(socket);
        let deadline = Instant::now() + std::time::Duration::from_secs(1);
        while lease.is_active() && Instant::now() < deadline {
            display.dispatch_clients(&mut ()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(!lease.is_active());
        assert!(peer.is_live().unwrap());
    }
}
