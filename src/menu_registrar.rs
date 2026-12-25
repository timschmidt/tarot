//! com.canonical.AppMenu.Registrar. Qt and KDE applications hand their menu bar over, and take
//! it out of their window, only while this name is on the session bus. On Wayland the window
//! itself says where its menus are (src/kde_app_menus.rs), so what is registered here is
//! accepted and not kept.
use zbus::{fdo, zvariant::ObjectPath};

const NAME: &str = "com.canonical.AppMenu.Registrar";
const PATH: &str = "/com/canonical/AppMenu/Registrar";

struct Registrar;
#[zbus::interface(name = "com.canonical.AppMenu.Registrar")]
impl Registrar {
    fn register_window(&self, _window: u32, _menu: ObjectPath<'_>) {}
    fn unregister_window(&self, _window: u32) {}
    /// Window numbers are X11's. There are none here.
    fn get_menu_for_window(
        &self,
        _window: u32,
    ) -> fdo::Result<(String, zbus::zvariant::OwnedObjectPath)> {
        Err(fdo::Error::Failed("no menu for this window".into()))
    }
}

/// The name is held for as long as the returned connection.
pub fn start() -> zbus::Result<zbus::blocking::Connection> {
    zbus::blocking::connection::Builder::session()?
        .method_timeout(std::time::Duration::from_secs(3))
        .serve_at(PATH, Registrar)?
        .name(NAME)?
        .build()
}
