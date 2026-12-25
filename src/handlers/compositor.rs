// Adapted from Smithay smallvil v0.7.0 (MIT).
// Copyright (c) 2017 Victor Berger and Victoria Brekenfeld.
// See third-party/Smithay-MIT.txt for the license.

use crate::{CalloopData, Compositor, grabs::resize_grab, state::ClientState};
use smithay::{
    backend::allocator::dmabuf::Dmabuf,
    backend::renderer::utils::{on_commit_buffer_handler, with_renderer_surface_state},
    delegate_compositor, delegate_dmabuf, delegate_shm,
    reexports::calloop::Interest,
    reexports::wayland_server::{
        Client, Resource,
        protocol::{wl_buffer, wl_surface::WlSurface},
    },
    wayland::{
        buffer::BufferHandler,
        compositor::{
            BufferAssignment, CompositorClientState, CompositorHandler, CompositorState,
            SurfaceAttributes, add_blocker, add_pre_commit_hook, get_parent, is_sync_subsurface,
            with_states,
        },
        dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier, get_dmabuf},
        shm::{ShmHandler, ShmState},
    },
};

use super::xdg_shell;

impl CompositorHandler for Compositor {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        add_pre_commit_hook::<Self, _>(surface, |state, _, surface| state.await_picture(surface));
    }

    fn commit(&mut self, surface: &WlSurface) {
        self.redraw = true;
        on_commit_buffer_handler::<Self>(surface);
        self.commit_keyboard(surface);
        self.commit_drag_icon(surface);
        let mut unmapped_toplevel = false;
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            let window = self
                .space
                .elements()
                .find(|w| {
                    w.toplevel()
                        .is_some_and(|toplevel| toplevel.wl_surface() == &root)
                })
                .cloned();
            if let Some(window) = window {
                window.on_commit();
                if let Some(id) = window.user_data().get::<tarot_core::WindowId>().copied() {
                    let mapped =
                        with_renderer_surface_state(&root, |state| state.buffer().is_some())
                            .unwrap_or(false);
                    if mapped != self.families.mapped(id) {
                        let previous = self.families.clone();
                        if mapped {
                            self.families.map(id);
                        } else {
                            unmapped_toplevel = true;
                            // Smithay's role hook can run before our renderer
                            // buffer handler sees this null attachment. Reset
                            // now, before family focus/configure updates.
                            if let Some(top) = window.toplevel() {
                                top.reset_initial_configure_sent();
                            }
                            self.reset_window_state(id);
                            self.families.unmap(id);
                        }
                        self.reconcile_families(previous, mapped.then_some(id));
                    }
                    self.commit_window_state(id);
                }
            }
        };

        xdg_shell::handle_commit(&mut self.popups, &self.space, surface, unmapped_toplevel);
        resize_grab::handle_commit(&mut self.space, surface);
    }
}

impl Compositor {
    /// Holds a commit back until the graphics chip has finished its picture. Drawing with an
    /// unfinished one would make the shell wait for it, and with it everything on the screen.
    fn await_picture(&mut self, surface: &WlSurface) {
        let picture = with_states(surface, |states| {
            let mut attributes = states.cached_state.get::<SurfaceAttributes>();
            match &attributes.pending().buffer {
                Some(BufferAssignment::NewBuffer(buffer)) => get_dmabuf(buffer).ok().cloned(),
                _ => None,
            }
        });
        let Some(client) = surface.client() else {
            return;
        };
        // Most often the picture is ready already, and there is nothing to wait for.
        let Some(Ok((blocker, ready))) = picture.map(|p| p.generate_blocker(Interest::READ)) else {
            return;
        };
        let waiting = self
            .loop_handle
            .insert_source(ready, move |_, _, data: &mut CalloopData| {
                let display = data.display_handle.clone();
                if let Some(owner) = client.get_data::<ClientState>() {
                    owner
                        .compositor_state
                        .blocker_cleared(&mut data.state, &display);
                }
                Ok(())
            });
        match waiting {
            Ok(_) => add_blocker(surface, blocker),
            Err(error) => tracing::warn!(%error, "could not wait for an application's picture"),
        }
    }
}

impl BufferHandler for Compositor {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl ShmHandler for Compositor {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

delegate_compositor!(Compositor);
delegate_shm!(Compositor);

impl DmabufHandler for Compositor {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }
    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        dmabuf: Dmabuf,
        notifier: ImportNotifier,
    ) {
        if self
            .dmabuf_importer
            .as_mut()
            .is_some_and(|import| import(&dmabuf))
        {
            self.metrics.dmabuf_imports = self.metrics.dmabuf_imports.saturating_add(1);
            let _ = notifier.successful::<Self>();
        } else {
            self.metrics.dmabuf_rejections = self.metrics.dmabuf_rejections.saturating_add(1);
            notifier.failed();
        }
    }
}
delegate_dmabuf!(Compositor);
