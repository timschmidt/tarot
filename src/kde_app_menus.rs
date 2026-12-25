//! KDE's appmenu protocol: a window names the D-Bus object that holds its menus. From there
//! the menus take the same way as GTK's, with the same checks (src/app_menus.rs).
use crate::{Compositor, app_menus::Claim};
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
    protocol::wl_surface::WlSurface,
};
use std::collections::HashMap;
use tarot::native_menu::transport::Export;
use wayland_protocols_plasma::appmenu::server::{
    org_kde_kwin_appmenu::{self, OrgKdeKwinAppmenu},
    org_kde_kwin_appmenu_manager::{self, OrgKdeKwinAppmenuManager},
};

/// The latest appmenu object of each window.
#[derive(Default)]
pub struct Surfaces(HashMap<WlSurface, (OrgKdeKwinAppmenu, Option<Claim>)>);
impl Surfaces {
    pub fn claim(&self, surface: &WlSurface) -> Option<&Claim> {
        self.0.get(surface)?.1.as_ref()
    }
    pub fn retain_alive(&mut self) {
        self.0.retain(|surface, _| surface.is_alive());
    }
    fn holds(&self, surface: &WlSurface, resource: &OrgKdeKwinAppmenu) -> bool {
        self.0
            .get(surface)
            .is_some_and(|(current, _)| current == resource)
    }
}

pub fn create_global(dh: &DisplayHandle) {
    dh.create_global::<Compositor, OrgKdeKwinAppmenuManager, _>(2, ());
}

impl GlobalDispatch<OrgKdeKwinAppmenuManager, ()> for Compositor {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<OrgKdeKwinAppmenuManager>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(new, ());
    }
}
impl Dispatch<OrgKdeKwinAppmenuManager, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &OrgKdeKwinAppmenuManager,
        request: org_kde_kwin_appmenu_manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let org_kde_kwin_appmenu_manager::Request::Create { id, surface } = request {
            let resource = init.init(id, surface.clone());
            state.app_menus.kde.0.insert(surface, (resource, None));
            state.sync_app_menu();
        }
    }
}
impl Dispatch<OrgKdeKwinAppmenu, WlSurface> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &OrgKdeKwinAppmenu,
        request: org_kde_kwin_appmenu::Request,
        surface: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if !state.app_menus.kde.holds(surface, resource) {
            return;
        }
        match request {
            // Only a unique bus name can be checked against the window's process. An empty or
            // wrong address takes the menus back.
            org_kde_kwin_appmenu::Request::SetAddress {
                service_name,
                object_path,
            } => {
                let claim = Export::dbusmenu(&service_name, &object_path)
                    .ok()
                    .map(|export| state.app_menus.new_claim(export));
                if let Some(entry) = state.app_menus.kde.0.get_mut(surface) {
                    entry.1 = claim;
                }
            }
            org_kde_kwin_appmenu::Request::Release => {
                state.app_menus.kde.0.remove(surface);
            }
            _ => return,
        }
        state.sync_app_menu();
    }
    fn destroyed(state: &mut Self, _: ClientId, resource: &OrgKdeKwinAppmenu, surface: &WlSurface) {
        if state.app_menus.kde.holds(surface, resource) {
            state.app_menus.kde.0.remove(surface);
            state.sync_app_menu();
        }
    }
}
