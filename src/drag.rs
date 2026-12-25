//! A client's drag and drop: the item under the finger or pointer, carried between cards.
//!
//! Smithay's grab talks to the clients. This decides where the item is, when a release
//! counts as a drop, and what a finger resting outside an app does (`tarot_core::drag`).
use crate::{Compositor, focus::SurfaceFocus};
use smithay::{
    backend::{
        input::{
            AbsolutePositionEvent, ButtonState, Event, InputBackend, InputEvent, KeyState,
            KeyboardKeyEvent, PointerButtonEvent, TouchEvent, TouchSlot,
        },
        renderer::{
            element::{
                Kind,
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
                utils::RescaleRenderElement,
            },
            glow::GlowRenderer,
        },
    },
    input::{Seat, pointer, touch},
    output::Output,
    reexports::wayland_server::{
        Resource,
        protocol::{wl_data_source::WlDataSource, wl_surface::WlSurface},
    },
    utils::{IsAlive, Logical, Physical, Point, SERIAL_COUNTER},
    wayland::{
        compositor::{SurfaceAttributes, with_states},
        selection::data_device::ClientDndGrabHandler,
    },
};
use std::time::{Duration, Instant};

const ESCAPE: u32 = 1 + 8;

#[derive(Default)]
pub struct State {
    active: Option<Drag>,
    /// Set only while the holder lifts over an app. Every other end is a cancellation.
    dropping: bool,
    /// The card view opens, moves or closes under the held item, which survives it.
    carrying: bool,
}

struct Drag {
    /// The finger, or none for the pointer.
    slot: Option<TouchSlot>,
    position: Point<f64, Logical>,
    time: u32,
    /// `None` for a drag within one client, which then lives as long as its window.
    source: Option<WlDataSource>,
    origin: WlSurface,
    icon: Option<WlSurface>,
    /// The icon's place beside the finger, as its client chose.
    offset: Point<i32, Logical>,
    /// The scale at which the window the item came from was shown.
    scale: f64,
    /// What was last reported to the client, in its own coordinates.
    reported: Option<(WlSurface, Point<i32, Logical>)>,
    rest: tarot_core::drag::Rest,
    due: Option<Duration>,
}

impl State {
    pub fn active(&self) -> bool {
        self.active.is_some()
    }
    pub fn carrying(&self) -> bool {
        self.carrying
    }
    pub fn status(&self) -> serde_json::Value {
        serde_json::json!(self.active.as_ref().map(|drag| serde_json::json!({
            "x": drag.position.x, "y": drag.position.y, "touch": drag.slot.is_some(),
            "icon": drag.icon.is_some(), "over_app": drag.reported.is_some(),
            "resting": drag.rest.place(),
        })))
    }
}

impl ClientDndGrabHandler for Compositor {
    fn started(&mut self, source: Option<WlDataSource>, icon: Option<WlSurface>, seat: Seat<Self>) {
        let touch = seat.get_touch().and_then(|touch| touch.grab_start_data());
        let held = touch.and_then(|start| {
            let (position, time) = *self.native_contacts.get(&start.slot)?;
            Some((Some(start.slot), position, time, start.focus?.0.surface))
        });
        let held = held.or_else(|| {
            let pointer = seat.get_pointer()?;
            let origin = pointer.grab_start_data()?.focus?.0.surface;
            let time = self.start_time.elapsed().as_millis() as u32;
            Some((None, pointer.current_location(), time, origin))
        });
        let Some((slot, position, time, origin)) = held else {
            return;
        };
        let scale = self
            .presented_surfaces
            .get(&origin)
            .filter(|placement| !placement.direct)
            .and_then(|placement| self.presented_windows.get(&placement.window))
            .map_or(1.0, |geometry| geometry.factor());
        if let Some(icon) = &icon
            && let Some(output) = self.space.outputs().next()
        {
            output.enter(icon);
        }
        self.drag.dropping = false;
        self.drag.active = Some(Drag {
            slot,
            position,
            time,
            source,
            origin,
            offset: icon.as_ref().map(taken_offset).unwrap_or_default(),
            icon,
            scale,
            reported: None,
            rest: Default::default(),
            due: None,
        });
        self.redraw = true;
    }

    fn allow_drop(&mut self) -> bool {
        self.drag.dropping && !self.protected()
    }

    fn position_in_surface(
        &self,
        surface: &WlSurface,
        position: Point<f64, Logical>,
    ) -> Point<f64, Logical> {
        SurfaceFocus::from(surface.clone())
            .position(self, position)
            .unwrap_or(position)
    }

    /// Runs inside the seat's lock: it may not touch the pointer or the touchscreen.
    fn dropped(&mut self, _target: Option<WlSurface>, _validated: bool, _seat: Seat<Self>) {
        self.drag.active = None;
        self.drag.dropping = false;
        self.redraw = true;
    }
}

/// Clients move their icon by the offset of its commits.
fn taken_offset(icon: &WlSurface) -> Point<i32, Logical> {
    with_states(icon, |states| {
        states
            .cached_state
            .get::<SurfaceAttributes>()
            .current()
            .buffer_delta
            .take()
            .unwrap_or_default()
    })
}

impl Compositor {
    pub fn commit_drag_icon(&mut self, surface: &WlSurface) {
        if let Some(drag) = &mut self.drag.active
            && drag.icon.as_ref() == Some(surface)
        {
            drag.offset += taken_offset(surface);
        }
    }

    /// Handles what happens during a drag. True if nobody else should see the event.
    pub fn drag_input<I: InputBackend>(&mut self, event: &InputEvent<I>) -> bool {
        let Some(slot) = self.drag.active.as_ref().map(|drag| drag.slot) else {
            return false;
        };
        match event {
            InputEvent::TouchDown { event } => {
                let position = self.oriented_position(event.position_transformed((1, 1).into()));
                // Other fingers do nothing, but one on the strip wants the shell.
                self.touches.begin(i32::from(event.slot()), true);
                if self
                    .layout
                    .gesture()
                    .contains(position.x as f32, position.y as f32)
                {
                    self.cancel_drag();
                    self.touches.cancel();
                }
                true
            }
            InputEvent::TouchMotion { event } if slot == Some(event.slot()) => {
                let position = self.oriented_position(event.position_transformed((1, 1).into()));
                self.native_contacts
                    .insert(event.slot(), (position, event.time_msec()));
                self.move_drag(position, event.time_msec());
                true
            }
            InputEvent::TouchUp { event } if slot == Some(event.slot()) => {
                self.lift_drag();
                false
            }
            InputEvent::PointerMotionAbsolute { event } if slot.is_none() => {
                let position = self.oriented_position(event.position_transformed((1, 1).into()));
                self.move_drag(position, event.time_msec());
                true
            }
            InputEvent::PointerButton { event }
                if slot.is_none() && event.state() == ButtonState::Released =>
            {
                self.lift_drag();
                false
            }
            InputEvent::Keyboard { event }
                if event.state() == KeyState::Pressed && event.key_code().raw() == ESCAPE =>
            {
                self.intercepted_keys.insert(ESCAPE);
                self.cancel_drag();
                true
            }
            _ => false,
        }
    }

    fn move_drag(&mut self, position: Point<f64, Logical>, time: u32) {
        if let Some(drag) = &mut self.drag.active {
            drag.position = position;
            drag.time = time;
        }
        self.redraw = true;
        self.drag_tick();
    }

    /// The holder lets go. Over the card view, the strip or the keyboard there is nobody to
    /// take the item.
    fn lift_drag(&mut self) {
        self.report_drag();
        self.drag.dropping = self
            .drag
            .active
            .as_ref()
            .is_some_and(|drag| drag.reported.is_some());
    }

    /// End the drag without a drop. The finger or button that held it stays without effect
    /// until it is lifted.
    pub fn cancel_drag(&mut self) {
        let Some(drag) = self.drag.active.take() else {
            return;
        };
        self.drag.dropping = false;
        if drag.slot.is_some() {
            if let Some(touch) = self.seat.get_touch() {
                touch.unset_grab(self);
            }
            self.cancel_native_touch_sequence();
        } else if let Some(pointer) = self.seat.get_pointer() {
            let serial = SERIAL_COUNTER.next_serial();
            pointer.unset_grab(self, serial, drag.time);
            self.suppressed_pointer_buttons
                .extend(self.pointer_buttons.iter().copied());
            pointer.motion(
                self,
                None,
                &pointer::MotionEvent {
                    location: drag.position,
                    serial,
                    time: drag.time,
                },
            );
            for button in self.pointer_buttons.clone() {
                pointer.button(
                    self,
                    &pointer::ButtonEvent {
                        button,
                        state: ButtonState::Released,
                        serial,
                        time: drag.time,
                    },
                );
            }
            pointer.frame(self);
            self.pointer_shell_owned = None;
        }
        self.redraw = true;
    }

    /// Tell the client under the item where it is, if that changed. Its window may have moved
    /// under a finger that did not.
    fn report_drag(&mut self) {
        let Some(drag) = &self.drag.active else {
            return;
        };
        let (position, time, slot) = (drag.position, drag.time, drag.slot);
        let target = self.surface_under(position);
        let now = target.as_ref().and_then(|(focus, _)| {
            let local = focus.position(self, position)?;
            Some((focus.surface.clone(), local.to_i32_round()))
        });
        let target = target.filter(|_| now.is_some());
        if self.drag.active.as_ref().is_some_and(|d| d.reported == now) {
            return;
        }
        if let Some(slot) = slot {
            if let Some(touch) = self.seat.get_touch() {
                let location = position;
                let event = touch::MotionEvent {
                    slot,
                    location,
                    time,
                };
                touch.motion(self, target, &event);
                touch.frame(self);
            }
        } else if let Some(pointer) = self.seat.get_pointer() {
            let event = pointer::MotionEvent {
                location: position,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            };
            pointer.motion(self, target, &event);
            pointer.frame(self);
        }
        if let Some(drag) = &mut self.drag.active {
            drag.reported = now;
        }
    }

    /// After every round of events: the source may be gone, the cards may have moved, and the
    /// finger may have rested long enough. Costs nothing without a drag.
    pub fn drag_tick(&mut self) {
        let Some(drag) = &self.drag.active else {
            return;
        };
        let alive = drag.origin.is_alive() && drag.source.as_ref().is_none_or(IsAlive::alive);
        if !alive || self.protected() {
            self.cancel_drag();
            return;
        }
        let now = self.start_time.elapsed();
        let at = (drag.position.x as f32, drag.position.y as f32);
        let mut rest = drag.rest;
        let command = rest.follow(at, now, self.layout, &self.shell, &self.presentation);
        if let Some(drag) = &mut self.drag.active {
            drag.rest = rest;
        }
        if let Some(command) = command {
            self.drag.carrying = true;
            self.apply_command(command);
            self.drag.carrying = false;
        }
        self.report_drag();
        // One wake-up when the rest is over, asked for once.
        if let Some(drag) = &mut self.drag.active {
            let due = drag.rest.due();
            if drag.due != due {
                drag.due = due;
                if let Some(due) = due {
                    let at = Instant::now() + due.saturating_sub(now);
                    self.repaint_at = Some(self.repaint_at.map_or(at, |old| old.min(at)));
                }
            }
        }
    }

    pub fn drag_icon_elements(
        &self,
        renderer: &mut GlowRenderer,
    ) -> Vec<RescaleRenderElement<WaylandSurfaceRenderElement<GlowRenderer>>> {
        let Some((drag, icon)) = self
            .drag
            .active
            .as_ref()
            .and_then(|drag| Some((drag, drag.icon.as_ref().filter(|icon| icon.is_alive())?)))
        else {
            return Vec::new();
        };
        let scale = self.scale.factor();
        let at: Point<i32, Physical> = (drag.position + drag.offset.to_f64().upscale(drag.scale))
            .to_physical_precise_round(scale);
        render_elements_from_surface_tree(renderer, icon, at, scale, 1.0, Kind::Unspecified)
            .into_iter()
            .map(|element| RescaleRenderElement::from_element(element, at, drag.scale))
            .collect()
    }

    pub fn send_drag_icon_frame(&self, output: &Output) {
        if let Some(icon) = self.drag.active.as_ref().and_then(|d| d.icon.as_ref()) {
            smithay::desktop::utils::send_frames_surface_tree(
                icon,
                output,
                self.start_time.elapsed(),
                Some(Duration::ZERO),
                |_, _| Some(output.clone()),
            );
        }
    }
}
