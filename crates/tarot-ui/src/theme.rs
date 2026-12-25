//! Runtime use of the owner's original Nocturne packet; source art stays intact.
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, TextureHandle, Vec2};
use std::{collections::BTreeMap, io::Cursor};

#[cfg(test)]
mod contrast_tests;
pub mod follow;
mod roles;
use std::cell::Cell;
use tarot_core::appearance::{Settings, Theme};

pub use roles::{Roles, Shade};

thread_local! {
    /// Each program draws on one thread; a test that sets a theme disturbs no other.
    static CURRENT: Cell<Settings> = const {
        Cell::new(Settings {
            theme: Theme::Nocturne,
            text: tarot_core::appearance::TextSize::Normal,
        })
    };
}

/// Use this theme and text size from the next frame on.
pub fn set(settings: Settings) {
    CURRENT.set(settings);
}

pub fn current() -> Settings {
    CURRENT.get()
}

/// A height or width that holds text, at the chosen text size.
pub fn grow(length: f32) -> f32 {
    length * current().text.factor()
}

/// The colours to draw with. Look them up each time: the theme can change.
pub fn roles() -> &'static Roles {
    of(current().theme)
}

pub fn of(theme: Theme) -> &'static Roles {
    match theme {
        Theme::Nocturne => &roles::NOCTURNE,
        Theme::Gold => &roles::GOLD,
        Theme::Heritage => &roles::HERITAGE,
        Theme::Vellum => &roles::VELLUM,
    }
}

/// A role's colour as a translucent layer.
pub fn alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn bold(ctx: &egui::Context, size: f32) -> FontId {
    named(ctx, "tarot-bold", size)
}

/// For Tarot's own name.
pub fn brand(ctx: &egui::Context, size: f32) -> FontId {
    named(ctx, "tarot-brand", size)
}

fn named(ctx: &egui::Context, name: &str, size: f32) -> FontId {
    let family = FontFamily::Name(name.into());
    // set_fonts is consumed at the next frame boundary. Direct users of the
    // shared view can still draw their first frame before that boundary.
    if ctx.fonts(|f| f.families().contains(&family)) {
        FontId::new(size, family)
    } else {
        FontId::proportional(size)
    }
}

/// One line of text. What does not fit in `width` ends in "…".
pub fn line(
    painter: &egui::Painter,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    painter.layout_job(job)
}

/// The font for a short label, a little smaller where the label would not fit.
pub fn fitting(painter: &egui::Painter, label: &str, mut font: FontId, width: f32) -> FontId {
    let color = Color32::WHITE;
    let own = painter.layout_no_wrap(label.to_owned(), font.clone(), color);
    // Under three quarters it would no longer look like the labels beside it.
    font.size *= ((width - 0.5) / own.size().x.max(1.0)).clamp(0.75, 1.0);
    font
}

/// Text in the middle of `size`. egui's own `add_sized` spreads the words of a label
/// over its whole width.
pub fn centered(
    ui: &mut egui::Ui,
    size: Vec2,
    text: egui::RichText,
    rows: usize,
) -> egui::Response {
    let text = egui::WidgetText::from(text);
    let mut job = std::sync::Arc::unwrap_or_clone(text.into_layout_job(
        ui.style(),
        egui::TextStyle::Body.into(),
        egui::Align::Center,
    ));
    job.halign = egui::Align::Center;
    job.wrap.max_width = size.x;
    job.wrap.max_rows = rows;
    job.wrap.overflow_character = Some('…');
    let words = job.text.clone();
    let galley = ui.painter().layout_job(job);
    let size = size.max(egui::vec2(0.0, galley.size().y));
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), &words)
    });
    let at = egui::pos2(rect.center().x, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, ui.visuals().text_color());
    response
}

/// Darken the wallpaper behind text, in the themes whose wallpaper needs it.
pub fn shade(painter: &egui::Painter, rect: egui::Rect, corner: f32) {
    painter.rect_filled(rect, corner, roles().launcher_scrim.gamma_multiply(0.5));
}

/// Fonts and egui's own colours, for the theme and text size now chosen. Cheap when
/// nothing changed; true when it did.
pub fn install(ctx: &egui::Context) -> bool {
    let id = egui::Id::new("tarot_appearance");
    let now = current();
    if ctx.data_mut(|d| d.get_temp::<Settings>(id)) == Some(now) {
        return false;
    }
    let mut fonts = FontDefinitions::default();
    for (name, data) in [
        (
            "tarot-lato",
            include_bytes!("../assets/fonts/Lato-Regular.ttf").as_slice(),
        ),
        (
            "tarot-bold",
            include_bytes!("../assets/fonts/Lato-Bold.ttf").as_slice(),
        ),
        (
            "tarot-italic",
            include_bytes!("../assets/fonts/Lato-Italic.ttf").as_slice(),
        ),
        (
            "tarot-brand",
            include_bytes!("../assets/fonts/InstrumentSerif-Regular.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(data).into());
        if name != "tarot-lato" {
            let mut family = vec![name.to_owned()];
            family.extend(fonts.families[&FontFamily::Proportional].clone());
            fonts.families.insert(FontFamily::Name(name.into()), family);
        }
    }
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "tarot-lato".into());
    for data in fonts.font_data.values_mut() {
        std::sync::Arc::make_mut(data).tweak.scale *= now.text.factor();
    }
    ctx.set_fonts(fonts);
    let roles = roles();
    ctx.style_mut(|s| {
        s.text_styles
            .insert(egui::TextStyle::Heading, FontId::proportional(24.0));
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(19.0));
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(17.0));
        s.text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(13.0));
        s.visuals.selection.bg_fill = roles.focus.gamma_multiply(0.3);
        s.visuals.selection.stroke.color = roles.focus;
        // egui buttons paint `weak_bg_fill`; set both fills so every
        // button, including service pages and the dashboard, gets the
        // packet's dark control material and pressed teal.
        let widgets = &mut s.visuals.widgets;
        for (state, fill) in [
            (&mut widgets.inactive, roles.control),
            (&mut widgets.hovered, roles.control_hover),
            (&mut widgets.active, roles.control_pressed),
            (&mut widgets.open, roles.control_hover),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.corner_radius = egui::CornerRadius::same(10);
            state.bg_stroke = egui::Stroke::new(1.0_f32, roles.control_edge);
            state.fg_stroke.color = roles.text;
        }
        // Pressed and keyboard-focused controls share egui's active state;
        // a light edge keeps keyboard focus visible on the dark material.
        widgets.active.bg_stroke = egui::Stroke::new(1.5_f32, roles.text);
        widgets.noninteractive.bg_stroke.color = roles.control_edge;
        // egui's own half would leave labels under 3:1.
        s.visuals.disabled_alpha = 0.65;
        s.visuals.error_fg_color = roles.error;
        s.visuals.weak_text_color = Some(roles.secondary);
        s.visuals.window_fill = roles.popup;
        s.visuals.panel_fill = roles.popup;
        s.visuals.extreme_bg_color = roles.popup_well;
        s.visuals.window_stroke.color = roles.popup_edge;
    });
    // egui's own 6 units are less than a fingertip rolls on a dense panel.
    ctx.options_mut(|o| o.input_options.max_click_dist = tarot_core::design::TAP_SLOP);
    ctx.data_mut(|d| d.insert_temp(id, now));
    true
}

#[derive(Clone)]
struct Art {
    icons: BTreeMap<&'static str, TextureHandle>,
}

/// What the theme brings of its own.
#[derive(Clone)]
struct Scene {
    theme: Theme,
    wallpaper: TextureHandle,
    tray: TextureHandle,
}

fn decode(bytes: &[u8]) -> egui::ColorImage {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().expect("valid bundled design PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("bounded design PNG")];
    let info = reader
        .next_frame(&mut pixels)
        .expect("complete bundled design PNG");
    assert!(info.width <= 4096 && info.height <= 4096);
    let size = [info.width as usize, info.height as usize];
    match info.color_type {
        png::ColorType::Rgba => {
            egui::ColorImage::from_rgba_unmultiplied(size, &pixels[..info.buffer_size()])
        }
        png::ColorType::Rgb => egui::ColorImage::from_rgb(size, &pixels[..info.buffer_size()]),
        _ => panic!("bundled artwork must be RGB or RGBA"),
    }
}

pub fn prepare_art(ctx: &egui::Context) {
    // The compositor draws the wallpaper after it took this frame's textures.
    scene(ctx);
    let key = egui::Id::new("tarot_original_nocturne_art");
    if ctx.data_mut(|d| d.get_temp::<Art>(key)).is_some() {
        return;
    }
    let mut icons = BTreeMap::new();
    macro_rules! icon {
        ($name:literal) => {
            icon!($name, $name)
        };
        ($name:literal, $asset:literal) => {
            icons.insert(
                $name,
                ctx.load_texture(
                    concat!("Tarot ", $name),
                    decode(include_bytes!(concat!("../assets/icons/", $asset, ".png"))),
                    egui::TextureOptions::LINEAR,
                ),
            );
        };
    }
    icon!("phone");
    icon!("contacts");
    icon!("mail");
    icon!("calendar", "calendar-base");
    icon!("launcher");
    icon!("web");
    icon!("store");
    icon!("messages");
    icon!("camera");
    icon!("photos");
    icon!("music");
    icon!("clock");
    icon!("notes");
    icon!("settings");
    icon!("files");
    icon!("terminal");
    ctx.data_mut(|d| d.insert_temp(key, Art { icons }));
}

/// The theme's pictures. Those of a theme that was left are dropped.
fn scene(ctx: &egui::Context) -> Scene {
    let key = egui::Id::new("tarot_scene");
    let theme = current().theme;
    if let Some(scene) = ctx.data_mut(|d| d.get_temp::<Scene>(key))
        && scene.theme == theme
    {
        return scene;
    }
    let wallpaper = match theme {
        Theme::Nocturne => include_bytes!("../assets/nocturne.png").as_slice(),
        Theme::Gold => include_bytes!("../assets/gold.png"),
        Theme::Heritage => include_bytes!("../assets/heritage.png"),
        Theme::Vellum => include_bytes!("../assets/vellum.png"),
    };
    let tray = match theme {
        Theme::Gold => include_bytes!("../assets/tray-gold.png").as_slice(),
        _ => include_bytes!("../assets/tray.png"),
    };
    let load = |name, bytes| ctx.load_texture(name, decode(bytes), egui::TextureOptions::LINEAR);
    let scene = Scene {
        theme,
        wallpaper: load("wallpaper", wallpaper),
        tray: load("Quick Launch tray", tray),
    };
    ctx.data_mut(|d| d.insert_temp(key, scene.clone()));
    scene
}

pub fn wallpaper(ctx: &egui::Context, layout: tarot_core::Layout) -> egui::Shape {
    backdrop(ctx, Vec2::new(layout.width, layout.height))
}

/// The wallpaper alone, for screens that need none of the other artwork.
pub fn backdrop(ctx: &egui::Context, size: Vec2) -> egui::Shape {
    let picture = scene(ctx).wallpaper;
    let id = picture.id();
    let mut mesh = egui::Mesh::with_texture(id);
    // Cover without distorting the original portrait artwork in landscape.
    let aspect = size.x / size.y.max(1.0);
    let own = picture.aspect_ratio();
    let uv = if aspect > own {
        let height = own / aspect;
        egui::Rect::from_min_max(
            egui::pos2(0.0, (1.0 - height) / 2.0),
            egui::pos2(1.0, (1.0 + height) / 2.0),
        )
    } else {
        let width = aspect / own;
        egui::Rect::from_min_max(
            egui::pos2((1.0 - width) / 2.0, 0.0),
            egui::pos2((1.0 + width) / 2.0, 1.0),
        )
    };
    mesh.add_rect_with_uv(
        egui::Rect::from_min_size(egui::Pos2::ZERO, size),
        uv,
        Color32::WHITE,
    );
    egui::Shape::mesh(mesh)
}

fn icon(ctx: &egui::Context, id: &str, launcher: bool) -> Option<egui::TextureId> {
    let id = id.to_ascii_lowercase();
    let name = if launcher {
        "launcher"
    } else if id.contains("calls") || id.contains("dialer") {
        "phone"
    } else if id.contains("contacts") || id.contains("phonebook") {
        "contacts"
    } else if id.contains("geary") || id.contains("mail") {
        "mail"
    } else if id.contains("calendar") || id.contains("kalendar") {
        "calendar"
    } else if id.contains("epiphany") || id.contains("firefox") || id.contains("browser") {
        "web"
    } else if id.contains("chatty") || id.contains("message") {
        "messages"
    } else if id.contains("camera") || id.contains("snapshot") {
        "camera"
    } else if id.contains("photo") || id.contains("loupe") {
        "photos"
    } else if id.contains("music") || id.contains("lollypop") {
        "music"
    } else if id.contains("clock") {
        "clock"
    } else if id.contains("notes") || id.contains("memo") {
        "notes"
    } else if id.contains("settings") || id.contains("control-center") {
        "settings"
    } else if id.contains("nautilus") || id.contains("files") {
        "files"
    } else if id.contains("terminal") || id == "foot.desktop" || id.contains("console") {
        "terminal"
    } else if id.contains("software") || id.contains("store") {
        "store"
    } else {
        return None;
    };
    ctx.data_mut(|d| d.get_temp::<Art>(egui::Id::new("tarot_original_nocturne_art")))?
        .icons
        .get(name)
        .map(|t| t.id())
}

/// Original translucent material; the wave deforms its mesh with the targets.
pub fn tray(ctx: &egui::Context) -> egui::TextureId {
    scene(ctx).tray.id()
}

/// Draw original role artwork, with a live Calendar day in the packet's pose.
pub fn paint_icon(
    ctx: &egui::Context,
    painter: &egui::Painter,
    id: &str,
    launcher: bool,
    rect: egui::Rect,
    tint: Color32,
    day: Option<u8>,
) -> bool {
    let Some(texture) = icon(ctx, id, launcher) else {
        return false;
    };
    painter.image(
        texture,
        rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        tint,
    );
    let calendar = !launcher && {
        let id = id.to_ascii_lowercase();
        id.contains("calendar") || id.contains("kalendar")
    };
    if calendar && let Some(day) = day.filter(|d| (1..=31).contains(d)) {
        let scale = rect.width() / 64.0;
        let color = Color32::from_rgb(32, 40, 43).gamma_multiply(f32::from(tint.r()) / 255.0);
        let text = painter.layout_no_wrap(
            day.to_string(),
            bold(ctx, 30.0 * scale / current().text.factor()),
            color,
        );
        let center = rect.center() + egui::vec2(0.0, 7.0 * scale);
        painter.add(
            egui::epaint::TextShape::new(center - text.size() * 0.5, text, color)
                .with_angle_and_anchor(3.0_f32.to_radians(), egui::Align2::CENTER_CENTER),
        );
    }
    true
}

/// A label's colour on a command that does not work now. It steps back towards the
/// command's own colour, but only as far as it can still be read.
pub fn faded(text: Color32, fill: Shade) -> Color32 {
    let behind = |at| fill[0].lerp_to_gamma(fill[1], at);
    let (upper, lower) = (behind(0.25), behind(0.75));
    (0..=12)
        .rev()
        .map(|step| text.lerp_to_gamma(behind(0.5), step as f32 / 20.0))
        .find(|color| contrast(*color, upper).min(contrast(*color, lower)) >= 4.6)
        .unwrap_or(text)
}

/// WCAG's contrast ratio of two opaque colours, from 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let light = |color: Color32| {
        let [red, green, blue] = [color.r(), color.g(), color.b()].map(|channel| {
            let value = f32::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
