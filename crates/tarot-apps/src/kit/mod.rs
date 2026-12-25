//! What every app shares: its window, the packet's look, background work and files.
pub mod glyph;
pub mod pictures;
pub mod report;
pub mod store;
pub mod widgets;
pub mod work;

pub use glyph::Glyph;
pub use pictures::Pictures;
pub use store::{Store, user_folder, write_whole};
pub use tarot_ui::theme::roles;
pub use widgets::*;
pub use work::Tasks;

use eframe::egui;

pub struct Identity {
    /// Also the desktop entry's name, which links windows to their app.
    pub id: &'static str,
    pub name: &'static str,
    /// The launcher icon, as SVG.
    pub icon: &'static str,
}

pub trait App {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId);
    /// A window the user closed. Return false to keep running without one.
    fn closing(&mut self) {}
}

struct Host {
    app: Box<dyn App>,
    icon: egui::TextureHandle,
}

impl eframe::App for Host {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.app.update(ctx, self.icon.id());
        widgets::show_notice(ctx);
        report::write(ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.app.closing();
    }
}

/// Run one app in one window until it is closed.
pub fn run(
    identity: &'static Identity,
    create: impl FnOnce(&egui::Context) -> Box<dyn App> + 'static,
) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(identity.id)
            .with_title(identity.name)
            .with_decorations(false)
            .with_inner_size([320.0, 508.0]),
        ..Default::default()
    };
    eframe::run_native(
        identity.id,
        options,
        Box::new(move |creation| {
            let ctx = &creation.egui_ctx;
            prepare(ctx);
            tarot_access::install(ctx, identity.name);
            let icon = glyph::rasterize(identity.icon, 96);
            let icon = ctx.load_texture(identity.id, icon, egui::TextureOptions::LINEAR);
            Ok(Box::new(Host {
                app: create(ctx),
                icon,
            }))
        }),
    )
    .map_err(|error| anyhow::anyhow!("{error}"))
}

/// The look and the input behaviour, for a window or a test.
pub fn prepare(ctx: &egui::Context) {
    tarot_ui::theme::install(ctx);
    tarot_ui::native_text::install(ctx);
    ctx.style_mut(widgets::light_surface);
}
