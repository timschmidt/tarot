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
use tarot_core::appearance::Settings;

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
    look: Look,
    icon: egui::TextureHandle,
}

impl eframe::App for Host {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.look.follow(ctx);
        self.app.update(ctx, self.icon.id());
        widgets::show_notice(ctx);
        report::write(ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.app.closing();
    }
}

/// The theme and text size, as the shell's settings say now.
#[derive(Default)]
struct Look(std::sync::Arc<std::sync::Mutex<Option<Settings>>>);

impl Look {
    fn start(ctx: &egui::Context) -> Self {
        let look = Self::default();
        if let Some(watch) = tarot_ui::theme::follow::start() {
            let (new, ctx) = (look.0.clone(), ctx.clone());
            let watcher = std::thread::Builder::new().name("tarot-look".into());
            // Ends with the program; it only ever waits for the kernel.
            let _ = watcher.spawn(move || {
                while let Some(settings) = watch.wait() {
                    *new.lock().unwrap() = Some(settings);
                    ctx.request_repaint();
                }
            });
        }
        look
    }

    fn follow(&self, ctx: &egui::Context) {
        if let Some(settings) = self.0.lock().unwrap().take() {
            tarot_ui::theme::set(settings);
            prepare(ctx);
        }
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
            let look = Look::start(ctx);
            prepare(ctx);
            tarot_access::install(ctx, identity.name);
            let icon = glyph::rasterize(identity.icon, 96);
            let icon = ctx.load_texture(identity.id, icon, egui::TextureOptions::LINEAR);
            Ok(Box::new(Host {
                app: create(ctx),
                look,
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
