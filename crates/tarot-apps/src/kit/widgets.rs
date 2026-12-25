//! The packet's app pages: a chrome header, light rows, and a dark pill of commands.
use super::Glyph;
use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, FontId, Galley, Id, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, TextureId, Ui, Vec2,
    accesskit::{Action, ActionData, Live, Role, Toggled},
    pos2, vec2,
};
use std::{sync::Arc, time::Duration};
use tarot_ui::{
    access,
    theme::{self, roles},
};

const HEADER: f32 = 48.0;
const FOOTER: f32 = 56.0;
/// The least height of anything to touch.
pub const TOUCH: f32 = 44.0;

pub(super) fn light_surface(style: &mut egui::Style) {
    style.visuals.override_text_color = Some(roles().page_text);
    style.visuals.panel_fill = roles().page;
    style.visuals.window_fill = roles().page;
    style.visuals.extreme_bg_color = roles().field_well;
    style.visuals.text_cursor.stroke = Stroke::new(2.0_f32, roles().link);
    style.visuals.weak_text_color = Some(roles().page_muted);
    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    style.interaction.selectable_labels = false;
}

/// A box shaded from top to bottom, with round corners.
fn shade(painter: &egui::Painter, rect: Rect, radius: u8, colors: [Color32; 2], edge: Color32) {
    if radius == 0 {
        let mut mesh = egui::Mesh::default();
        for (corner, color) in [
            (rect.left_top(), colors[0]),
            (rect.right_top(), colors[0]),
            (rect.right_bottom(), colors[1]),
            (rect.left_bottom(), colors[1]),
        ] {
            mesh.colored_vertex(corner, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(mesh);
        return;
    }
    // A round shape is one colour; a few clipped bands of it make the shading.
    const BANDS: usize = 20;
    for band in 0..BANDS {
        let part = |index: usize| rect.top() + rect.height() * index as f32 / BANDS as f32;
        let clip = Rect::from_x_y_ranges(rect.x_range(), part(band)..=part(band + 1));
        let color = mix(colors[0], colors[1], band as f32 / (BANDS - 1) as f32);
        painter
            .with_clip_rect(clip.intersect(painter.clip_rect()))
            .rect_filled(rect, radius, color);
    }
    painter.rect_stroke(rect, radius, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
}

fn mix(from: Color32, to: Color32, at: f32) -> Color32 {
    from.lerp_to_gamma(to, at)
}

/// One line of text that ends in "…" where the space does.
pub fn line(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

#[derive(Default)]
pub struct Header<'a> {
    pub title: &'a str,
    pub back: bool,
    pub action: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HeaderTouch {
    pub back: bool,
    pub action: bool,
}

pub fn header(ctx: &Context, icon: TextureId, header: &Header) -> HeaderTouch {
    let mut touch = HeaderTouch::default();
    egui::TopBottomPanel::top("kit-header")
        .exact_height(theme::grow(HEADER))
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            shade(ui.painter(), rect, 0, roles().header, Color32::TRANSPARENT);
            let edge = Stroke::new(1.0_f32, roles().header_edge);
            ui.painter()
                .hline(rect.x_range(), rect.bottom() - 0.5, edge);
            let mut left = rect.left() + 8.0;
            if header.back {
                let area = Rect::from_min_size(rect.min, vec2(HEADER, rect.height()));
                let response = ui.interact(area, ui.id().with("back"), Sense::click());
                named(&response, "Back");
                let color = if response.is_pointer_button_down_on() {
                    roles().link
                } else {
                    roles().page_text
                };
                Glyph::Back.paint(ui.painter(), area.center(), 26.0, color);
                touch.back = response.clicked();
                left = area.right() - 2.0;
            } else {
                let area =
                    Rect::from_center_size(pos2(left + 16.0, rect.center().y), Vec2::splat(34.0));
                let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                ui.painter().image(icon, area, whole, Color32::WHITE);
                left = area.right() + 8.0;
            }
            let mut right = rect.right() - 12.0;
            if let Some(action) = header.action {
                let text = line(
                    ui,
                    action,
                    theme::bold(ctx, 15.0),
                    roles().link,
                    rect.width() * 0.4,
                );
                let area = Rect::from_min_max(
                    pos2(right - text.size().x - 12.0, rect.top()),
                    rect.right_bottom(),
                );
                let response = ui.interact(area, ui.id().with("action"), Sense::click());
                named(&response, action);
                if response.is_pointer_button_down_on() {
                    ui.painter()
                        .rect_filled(area.shrink2(vec2(2.0, 6.0)), 8.0, roles().section);
                }
                let at = pos2(right - text.size().x, rect.center().y - text.size().y / 2.0);
                ui.painter().galley(at, text, roles().link);
                touch.action = response.clicked();
                right = area.left();
            }
            let title = line(
                ui,
                header.title,
                FontId::proportional(22.0),
                roles().page_text,
                right - left,
            );
            let at = pos2(left, rect.center().y - title.size().y / 2.0);
            let area = Rect::from_min_size(at, title.size());
            ui.painter().galley(at, title, roles().page_text);
            access::text(ui, "title", area, header.title);
        });
    touch
}

/// The name a control has for accessibility and tests.
pub fn named(response: &Response, name: &str) {
    super::report::control(response, name);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), name)
    });
}

/// Text that shows a state. The tests know it by `name`, a person by what it says. `aloud` is
/// for what they wait for, or have just changed.
pub fn readout(shown: &Response, name: &str, aloud: bool) {
    super::report::control(shown, name);
    if aloud {
        access::describe(shown, |node| node.set_live(Live::Polite));
    }
}

/// One command in the footer's pill: its glyph, its name and whether it is on.
pub struct Command<'a> {
    pub glyph: Glyph,
    pub name: &'a str,
    pub enabled: bool,
    pub lit: bool,
}

impl<'a> Command<'a> {
    pub fn new(glyph: Glyph, name: &'a str) -> Self {
        Self {
            glyph,
            name,
            enabled: true,
            lit: false,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }
}

/// With the keyboard open there is only room for the page itself.
pub fn cramped(ctx: &Context) -> bool {
    ctx.content_rect().height() < 330.0
}

/// The page's commands. Returns the one that was touched.
pub fn footer(ctx: &Context, commands: &[Command]) -> Option<usize> {
    if cramped(ctx) {
        return None;
    }
    let mut touched = None;
    egui::TopBottomPanel::bottom("kit-footer")
        .exact_height(FOOTER)
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            shade(ui.painter(), rect, 0, roles().header, Color32::TRANSPARENT);
            let edge = Stroke::new(1.0_f32, roles().header_edge);
            ui.painter().hline(rect.x_range(), rect.top() + 0.5, edge);
            touched = pill(ui, rect.center(), rect.width() - 16.0, commands);
        });
    touched
}

fn pill(ui: &mut Ui, center: Pos2, room: f32, commands: &[Command]) -> Option<usize> {
    let count = commands.len() as f32;
    let width = (room / count).min(64.0);
    let rect = Rect::from_center_size(center, vec2(width * count, 40.0));
    let edge = roles().pill_edge;
    shade(ui.painter(), rect, 18, roles().pill, edge);
    let mut touched = None;
    for (index, command) in commands.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(rect.left() + width * index as f32, rect.top()),
            vec2(width, rect.height()),
        );
        let sense = if command.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        // The finger may miss the pill; the bar around it belongs to it too.
        let area = cell.expand2(vec2(0.0, (FOOTER - 40.0) / 2.0));
        let response = ui.interact(area, ui.id().with(("command", index)), sense);
        named(&response, command.name);
        if command.lit {
            access::describe(&response, |node| node.set_toggled(Toggled::True));
        }
        if response.is_pointer_button_down_on() {
            ui.painter()
                .rect_filled(cell.shrink(2.0), 16.0, roles().pill_pressed);
        }
        let color = match (command.enabled, command.lit) {
            (false, _) => roles().pill_disabled,
            (_, true) => roles().pill_lit,
            _ => roles().pill_text,
        };
        command
            .glyph
            .paint(ui.painter(), cell.center(), 24.0, color);
        if index > 0 {
            let line = Stroke::new(1.0_f32, roles().pill_line);
            ui.painter()
                .vline(cell.left(), cell.y_range().shrink(6.0), line);
        }
        if response.clicked() {
            touched = Some(index);
        }
    }
    touched
}

/// The pages of an app, as named parts of a bar below the header.
pub fn tabs<T: Copy + PartialEq>(ctx: &Context, choices: &[(T, &str)], chosen: &mut T) {
    egui::TopBottomPanel::top("kit-tabs")
        .exact_height(TOUCH)
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .show(ctx, |ui| tabs_inline(ui, choices, chosen));
}

/// The same choice, inside a page.
pub fn tabs_inline<T: Copy + PartialEq>(ui: &mut Ui, choices: &[(T, &str)], chosen: &mut T) {
    let ctx = ui.ctx().clone();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOUCH), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, roles().section);
    let width = rect.width() / choices.len() as f32;
    for (index, (value, label)) in choices.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(rect.left() + width * index as f32, rect.top()),
            vec2(width, rect.height()),
        );
        let response = ui.interact(cell, ui.id().with(("tab", index)), Sense::click());
        named(&response, label);
        let selected = *chosen == *value;
        access::describe(&response, |node| {
            node.set_role(Role::Tab);
            node.set_selected(selected);
        });
        if selected {
            ui.painter().rect_filled(cell, 0.0, roles().page);
        } else if response.is_pointer_button_down_on() {
            ui.painter().rect_filled(cell, 0.0, roles().row_pressed);
        }
        let font = if selected {
            theme::bold(&ctx, 14.0)
        } else {
            FontId::proportional(14.0)
        };
        let color = if selected {
            roles().page_text
        } else {
            roles().page_muted
        };
        ui.painter()
            .text(cell.center(), Align2::CENTER_CENTER, label, font, color);
        if response.clicked() {
            *chosen = *value;
        }
    }
}

/// The part of the window between the header and the footer.
pub fn page<R>(ctx: &Context, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(roles().page))
        .show(ctx, add)
        .inner
}

/// A page that scrolls, with rows from edge to edge.
pub fn scroll<R>(ctx: &Context, id: impl std::hash::Hash, add: impl FnOnce(&mut Ui) -> R) -> R {
    page(ctx, |ui| {
        egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                add(ui)
            })
            .inner
    })
}

/// Space at the sides, for anything that is not a row.
pub fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            add(ui)
        })
        .inner
}

pub fn section(ui: &mut Ui, title: &str) {
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), theme::grow(24.0)),
        Sense::hover(),
    );
    ui.painter().rect_filled(rect, 0.0, roles().section);
    access::text(ui, title, rect, title);
    let font = theme::bold(ui.ctx(), 12.0);
    let text = line(
        ui,
        &title.to_uppercase(),
        font,
        roles().page_muted,
        rect.width() - 24.0,
    );
    let at = pos2(rect.left() + 12.0, rect.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, roles().page_muted);
}

pub enum Leading<'a> {
    Glyph(Glyph),
    Picture(Option<&'a egui::TextureHandle>, Glyph),
}

#[derive(Default)]
pub struct Row<'a> {
    title: &'a str,
    subtitle: Option<&'a str>,
    detail: Option<&'a str>,
    leading: Option<Leading<'a>>,
    strong: bool,
    marked: bool,
    warning: bool,
    command: Option<(Glyph, &'a str)>,
}

/// What was touched on a row.
pub struct RowTouch {
    pub response: Response,
    pub opened: bool,
    /// The small command at the right end.
    pub command: bool,
    pub held: bool,
}

impl<'a> Row<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            ..Self::default()
        }
    }
    pub fn subtitle(mut self, text: &'a str) -> Self {
        self.subtitle = (!text.is_empty()).then_some(text);
        self
    }
    pub fn detail(mut self, text: &'a str) -> Self {
        self.detail = (!text.is_empty()).then_some(text);
        self
    }
    pub fn glyph(mut self, glyph: Glyph) -> Self {
        self.leading = Some(Leading::Glyph(glyph));
        self
    }
    /// A picture, or a glyph in its place.
    pub fn picture(mut self, picture: Option<&'a egui::TextureHandle>, glyph: Glyph) -> Self {
        self.leading = Some(Leading::Picture(picture, glyph));
        self
    }
    /// Something new: a blue dot and a bold title.
    pub fn marked(mut self, marked: bool) -> Self {
        self.marked = marked;
        self.strong |= marked;
        self
    }
    pub fn strong(mut self, strong: bool) -> Self {
        self.strong |= strong;
        self
    }
    pub fn warning(mut self, warning: bool) -> Self {
        self.warning = warning;
        self
    }
    /// A second thing to touch, at the right end.
    pub fn command(mut self, glyph: Glyph, name: &'a str) -> Self {
        self.command = Some((glyph, name));
        self
    }

    pub fn show(self, ui: &mut Ui, id: impl std::hash::Hash) -> RowTouch {
        let height = theme::grow(if self.subtitle.is_some() { 56.0 } else { 46.0 });
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let id = ui.id().with(id);
        let mut body = rect;
        if self.command.is_some() {
            body.max.x -= 52.0;
        }
        let response = ui.interact(body, id, Sense::click());
        named(&response, self.title);
        if access::on(ui.ctx()) {
            let new = self.marked.then_some("New");
            let more: Vec<&str> = [new, self.subtitle, self.detail]
                .into_iter()
                .flatten()
                .collect();
            access::detail(&response, &more.join(", "));
        }
        let mut touch = RowTouch {
            opened: response.clicked(),
            held: response.long_touched() || response.secondary_clicked(),
            command: false,
            response,
        };
        // An assistive program must know of the commands further down as well.
        if !ui.is_rect_visible(rect) && !access::on(ui.ctx()) {
            return touch;
        }
        let ctx = ui.ctx().clone();
        shade(ui.painter(), rect, 0, roles().row, Color32::TRANSPARENT);
        if touch.response.is_pointer_button_down_on() {
            ui.painter().rect_filled(body, 0.0, roles().row_pressed);
        }
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0_f32, roles().divider),
        );
        let mut left = rect.left() + 12.0;
        if self.marked {
            ui.painter()
                .circle_filled(pos2(left - 4.0, rect.center().y), 3.0, roles().link);
            left += 4.0;
        }
        match self.leading {
            Some(Leading::Glyph(glyph)) => {
                let color = if self.warning {
                    roles().destructive
                } else {
                    roles().page_muted
                };
                glyph.paint(
                    ui.painter(),
                    pos2(left + 12.0, rect.center().y),
                    24.0,
                    color,
                );
                left += 34.0;
            }
            Some(Leading::Picture(picture, glyph)) => {
                let side = height.min(56.0) - 12.0;
                let area = Rect::from_center_size(
                    pos2(left + side / 2.0, rect.center().y),
                    Vec2::splat(side),
                );
                picture_or_glyph(ui.painter(), area, 6, picture, glyph);
                left = area.right() + 10.0;
            }
            None => {}
        }
        let mut right = body.right() - if self.command.is_some() { 0.0 } else { 12.0 };
        if let Some(detail) = self.detail {
            let text = line(
                ui,
                detail,
                FontId::proportional(13.0),
                roles().page_muted,
                body.width() * 0.45,
            );
            right -= text.size().x;
            let y = if self.subtitle.is_some() {
                rect.top() + theme::grow(11.0)
            } else {
                rect.center().y - text.size().y / 2.0
            };
            ui.painter()
                .galley(pos2(right, y), text, roles().page_muted);
            right -= 8.0;
        }
        let font = if self.strong {
            theme::bold(&ctx, 17.0)
        } else {
            FontId::proportional(17.0)
        };
        let color = if self.warning {
            roles().destructive
        } else {
            roles().page_text
        };
        let title = line(ui, self.title, font, color, right - left);
        if let Some(subtitle) = self.subtitle {
            ui.painter()
                .galley(pos2(left, rect.top() + theme::grow(7.0)), title, color);
            let end = body.right() - if self.command.is_some() { 4.0 } else { 12.0 };
            let text = line(
                ui,
                subtitle,
                FontId::proportional(13.5),
                roles().page_muted,
                end - left,
            );
            ui.painter().galley(
                pos2(left, rect.top() + theme::grow(31.0)),
                text,
                roles().page_muted,
            );
        } else {
            let at = pos2(left, rect.center().y - title.size().y / 2.0);
            ui.painter().galley(at, title, color);
        }
        if let Some((glyph, name)) = self.command {
            let area = Rect::from_min_max(pos2(body.right(), rect.top()), rect.max);
            let response = ui.interact(area, id.with("command"), Sense::click());
            named(&response, name);
            access::name(&response, &format!("{name}: {}", self.title));
            let down = response.is_pointer_button_down_on();
            let color = if down {
                roles().link
            } else {
                roles().page_muted
            };
            glyph.paint(ui.painter(), area.center(), 24.0, color);
            touch.command = response.clicked();
        }
        touch
    }
}

/// A picture that fills its box, or a glyph on a dark one.
pub fn picture_or_glyph(
    painter: &egui::Painter,
    area: Rect,
    radius: u8,
    picture: Option<&egui::TextureHandle>,
    glyph: Glyph,
) {
    if let Some(picture) = picture {
        let size = picture.size_vec2();
        let part = vec2((size.y / size.x).min(1.0), (size.x / size.y).min(1.0));
        let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
        let shape =
            egui::epaint::RectShape::filled(area, CornerRadius::same(radius), Color32::WHITE);
        painter.add(shape.with_texture(picture.id(), uv));
    } else {
        painter.rect_filled(area, radius, roles().picture);
        glyph.paint(
            painter,
            area.center(),
            area.width() * 0.55,
            roles().picture_glyph,
        );
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Tone {
    Plain,
    Dark,
    Go,
    Stop,
}

impl Tone {
    fn look(self) -> ([Color32; 2], Color32, Color32) {
        match self {
            Self::Plain => (roles().plain, roles().plain_text, roles().plain_edge),
            Self::Dark => (roles().dark, roles().dark_text, roles().dark_edge),
            Self::Go => (roles().go, roles().action_text, roles().go_edge),
            Self::Stop => (roles().stop, roles().action_text, roles().stop_edge),
        }
    }
}

/// A button as wide as the space, or as `size` says.
pub fn button(ui: &mut Ui, label: &str, tone: Tone) -> Response {
    let size = vec2(ui.available_width(), TOUCH);
    button_sized(ui, size, None, label, tone)
}

pub fn button_sized(
    ui: &mut Ui,
    size: Vec2,
    glyph: Option<Glyph>,
    label: &str,
    tone: Tone,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    named(&response, label);
    let mut painter = ui.painter().clone();
    let (mut fill, mut text, edge) = tone.look();
    if !ui.is_enabled() {
        // Without the colour that says what it does, and with a label that egui's
        // fading would make unreadable.
        let tone = if matches!(tone, Tone::Dark) {
            Tone::Dark
        } else {
            Tone::Plain
        };
        fill = tone.look().0;
        text = theme::faded(tone.look().1, fill);
        painter.set_opacity(1.0);
    } else if response.is_pointer_button_down_on() {
        fill = [fill[1], fill[1]];
    }
    shade(&painter, rect, 9, fill, edge);
    let font = FontId::proportional(if glyph.is_some() { 13.0 } else { 17.0 });
    match glyph {
        Some(glyph) if label.is_empty() || rect.height() < 60.0 => {
            glyph.paint(&painter, rect.center(), rect.height() * 0.55, text);
        }
        Some(glyph) => {
            glyph.paint(&painter, rect.center() - vec2(0.0, 10.0), 28.0, text);
            let label = line(ui, label, font, text, rect.width() - 8.0);
            let at = pos2(rect.center().x - label.size().x / 2.0, rect.bottom() - 25.0);
            painter.galley(at, label, text);
        }
        None => {
            let room = rect.width() - 12.0;
            let font = theme::fitting(&painter, label, font, room);
            let label = line(ui, label, font, text, room);
            painter.galley(rect.center() - label.size() / 2.0, label, text);
        }
    }
    response
}

/// One line of text to fill in, in the packet's rounded field.
pub fn field(ui: &mut Ui, text: &mut String, hint: &str, glyph: Option<Glyph>) -> Response {
    text_field(ui, text, hint, glyph, false)
}

/// A field whose text is shown as dots, for passwords.
pub fn secret_field(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    text_field(ui, text, hint, None, true)
}

fn text_field(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    glyph: Option<Glyph>,
    secret: bool,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let fill = roles().field;
    ui.painter().rect(
        rect,
        18,
        fill,
        Stroke::new(1.0_f32, roles().section),
        StrokeKind::Inside,
    );
    let mut inner = rect.shrink2(vec2(14.0, 4.0));
    if let Some(glyph) = glyph {
        glyph.paint(
            ui.painter(),
            pos2(inner.left() + 8.0, rect.center().y),
            20.0,
            roles().page_muted,
        );
        inner.min.x += 26.0;
    }
    if !text.is_empty() {
        let area = Rect::from_min_max(pos2(rect.right() - 40.0, rect.top()), rect.max);
        let clear = ui.interact(area, ui.id().with((hint, "clear")), Sense::click());
        named(&clear, "Clear");
        access::name(&clear, &format!("Clear {hint}"));
        Glyph::Close.paint(ui.painter(), area.center(), 16.0, roles().page_muted);
        inner.max.x = area.left();
        if clear.clicked() {
            text.clear();
        }
    }
    let edit = egui::TextEdit::singleline(text)
        .id_salt(hint)
        .hint_text(egui::RichText::new(hint).color(roles().page_muted))
        .font(FontId::proportional(17.0))
        .frame(false)
        .vertical_align(egui::Align::Center)
        .margin(egui::Margin::ZERO)
        .password(secret);
    let response = ui.put(inner, edit);
    super::report::control(&response, hint);
    access::name(&response, hint);
    // Tells the keyboard not to learn from it, and Tarot not to take pictures of it.
    if secret && (response.gained_focus() || response.lost_focus()) {
        let purpose = if response.gained_focus() {
            egui::viewport::IMEPurpose::Password
        } else {
            egui::viewport::IMEPurpose::Normal
        };
        let command = egui::ViewportCommand::IMEPurpose(purpose);
        ui.ctx().send_viewport_cmd(command);
    }
    response
}

/// What a page without content says, and why.
pub fn empty(ui: &mut Ui, glyph: Glyph, title: &str, text: &str) {
    super::report::said(ui.ctx(), title);
    super::report::said(ui.ctx(), text);
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.22).min(120.0));
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
        glyph.paint(ui.painter(), rect.center(), 64.0, roles().empty_glyph);
        ui.add_space(8.0);
        ui.label(egui::RichText::new(title).size(20.0));
        ui.add_space(4.0);
        ui.set_max_width(270.0);
        ui.label(
            egui::RichText::new(text)
                .size(14.5)
                .color(roles().page_muted),
        );
    });
}

/// A thick track to drag along. Returns where it was released, from 0 to 1.
pub fn track(ui: &mut Ui, id: impl std::hash::Hash, at: f32, dark: bool) -> (f32, Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let response = ui.interact(rect, ui.id().with(id), Sense::click_and_drag());
    let bar = Rect::from_center_size(rect.center(), vec2(rect.width() - 20.0, 6.0));
    let touched = response
        .interact_pointer_pos()
        .map(|pos| ((pos.x - bar.left()) / bar.width()).clamp(0.0, 1.0));
    let asked = asked_position(&response, at);
    let shown = touched.or(asked).unwrap_or(at.clamp(0.0, 1.0));
    access::describe(&response, |node| {
        node.set_role(Role::Slider);
        node.set_label("Position");
        node.set_numeric_value(f64::from((shown * 100.0).round()));
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
        node.set_numeric_value_step(5.0);
        node.remove_action(Action::Click);
        node.add_action(Action::SetValue);
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
    });
    let knob = pos2(bar.left() + bar.width() * shown, bar.center().y);
    let rest = if dark {
        roles().dark_track
    } else {
        roles().section
    };
    ui.painter().rect_filled(bar, 3.0, rest);
    ui.painter().rect_filled(
        Rect::from_min_max(bar.min, pos2(knob.x, bar.max.y)),
        3.0,
        roles().link,
    );
    ui.painter().circle(
        knob,
        9.0,
        Color32::WHITE,
        Stroke::new(1.0_f32, roles().page_muted),
    );
    let released = response.clicked() || response.drag_stopped();
    (shown, touched.filter(|_| released).or(asked))
}

/// Where an assistive program moved the track to. It counts in hundredths.
fn asked_position(track: &Response, at: f32) -> Option<f32> {
    let asked = |action| {
        let requests = |input: &egui::InputState| {
            let mut requests = input.accesskit_action_requests(track.id, action);
            requests.next().map(|request| request.data.clone())
        };
        track.ctx.input(requests)
    };
    let to = match asked(Action::SetValue) {
        Some(Some(ActionData::NumericValue(value))) => value as f32 / 100.0,
        _ if asked(Action::Increment).is_some() => at + 0.05,
        _ if asked(Action::Decrement).is_some() => at - 0.05,
        _ => return None,
    };
    to.is_finite().then(|| to.clamp(0.0, 1.0))
}

/// Ask before something that cannot be undone. `Some(true)` is yes.
pub fn confirm(ctx: &Context, question: &str, text: &str, yes: &str) -> Option<bool> {
    let modal = egui::Modal::new(Id::new("kit-confirm"))
        .frame(
            egui::Frame::NONE
                .fill(roles().page)
                .corner_radius(12)
                .inner_margin(16),
        )
        .show(ctx, |ui| {
            ui.set_width(250.0_f32.min(ctx.content_rect().width() - 64.0));
            ui.label(egui::RichText::new(question).size(19.0));
            if !text.is_empty() {
                ui.label(
                    egui::RichText::new(text)
                        .size(14.5)
                        .color(roles().page_muted),
                );
            }
            ui.add_space(8.0);
            let yes = button(ui, yes, Tone::Stop).clicked();
            let no = button(ui, "Cancel", Tone::Plain).clicked();
            yes.then_some(true).or(no.then_some(false))
        });
    modal.inner.or(modal.should_close().then_some(false))
}

/// Say something for a moment, such as why a command did not work.
pub fn notice(ctx: &Context, text: impl Into<String>) {
    let until = ctx.input(|input| input.time) + 4.0;
    ctx.data_mut(|data| data.insert_temp(Id::new("kit-notice"), (text.into(), until)));
    ctx.request_repaint();
}

pub(crate) fn show_notice(ctx: &Context) {
    let id = Id::new("kit-notice");
    let Some((text, until)) = ctx.data(|data| data.get_temp::<(String, f64)>(id)) else {
        return;
    };
    let left = until - ctx.input(|input| input.time);
    if left <= 0.0 {
        ctx.data_mut(|data| data.remove::<(String, f64)>(id));
        return;
    }
    ctx.request_repaint_after(Duration::from_secs_f64(left));
    super::report::said(ctx, &text);
    egui::Area::new(id)
        .order(egui::Order::Tooltip)
        .interactable(false)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -FOOTER - 10.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(roles().pill[1])
                .corner_radius(12)
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_max_width(ctx.content_rect().width() - 60.0);
                    let said = ui.label(egui::RichText::new(text).size(14.5).color(roles().text));
                    access::describe(&said, |node| node.set_live(Live::Polite));
                });
        });
}

/// 65 seconds as `1:05`, an hour as `1:00:00`.
pub fn clock(seconds: f64) -> String {
    let seconds = if seconds.is_finite() {
        seconds.max(0.0) as u64
    } else {
        0
    };
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The day something happened.
pub fn day(at: jiff::Timestamp, now: &jiff::Zoned) -> String {
    let date = at.to_zoned(now.time_zone().clone()).date();
    if date == now.date() {
        "Today".into()
    } else {
        when(at, now)
    }
}

/// When something happened, as briefly as a list needs it.
pub fn when(at: jiff::Timestamp, now: &jiff::Zoned) -> String {
    let at = at.to_zoned(now.time_zone().clone());
    let days = now
        .date()
        .since(at.date())
        .map_or(i32::MAX, |span| span.get_days());
    if at.date() == now.date() {
        at.strftime("%-H:%M").to_string()
    } else if days == 1 {
        "Yesterday".into()
    } else if (2..7).contains(&days) {
        at.strftime("%A").to_string()
    } else if at.year() == now.year() {
        at.strftime("%b %-d").to_string()
    } else {
        at.strftime("%b %-d, %Y").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_naturally() {
        assert_eq!(clock(65.9), "1:05");
        assert_eq!(clock(3600.0), "1:00:00");
        assert_eq!(clock(f64::NAN), "0:00");
        let now: jiff::Zoned = "2026-12-05T09:00:00+00:00[UTC]".parse().unwrap();
        let shown = |at: &str| when(at.parse().unwrap(), &now);
        assert_eq!(shown("2026-12-05T07:04:00Z"), "7:04");
        assert_eq!(shown("2026-12-04T23:00:00Z"), "Yesterday");
        assert_eq!(shown("2026-12-01T23:00:00Z"), "Tuesday");
        assert_eq!(shown("2026-11-01T23:00:00Z"), "Nov 1");
        assert_eq!(shown("2025-11-01T23:00:00Z"), "Nov 1, 2025");
    }

    /// One frame of a page, as it is described, with something asked of it.
    fn described(
        ctx: &Context,
        asked: Option<(egui::accesskit::NodeId, Action, Option<ActionData>)>,
        mut add: impl FnMut(&mut Ui),
    ) -> Vec<(egui::accesskit::NodeId, egui::accesskit::Node)> {
        ctx.enable_accesskit();
        let events = asked.map(|(target, action, data)| {
            egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
                action,
                target,
                data,
            })
        });
        let input = egui::RawInput {
            events: events.into_iter().collect(),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| page(ctx, &mut add));
        output.platform_output.accesskit_update.unwrap().nodes
    }

    #[test]
    fn a_password_is_described_as_dots() {
        let mut secret = "hunter2".to_owned();
        let nodes = described(&Context::default(), None, |ui| {
            secret_field(ui, &mut secret, "Password");
        });
        assert!(!format!("{nodes:?}").contains("hunter2"));
        let mut fields = nodes.iter().map(|(_, node)| node);
        let field = fields.find(|node| node.role() == Role::PasswordInput);
        assert_eq!(field.unwrap().label(), Some("Password"));
    }

    #[test]
    fn a_track_can_be_set_without_a_finger() {
        let ctx = Context::default();
        let mut moved = None;
        let mut frame = |asked| {
            let nodes = described(&ctx, asked, |ui| {
                moved = track(ui, "position", 0.25, true).1;
            });
            let mut nodes = nodes.into_iter();
            let slider = nodes.find(|(_, node)| node.role() == Role::Slider).unwrap();
            assert_eq!(slider.1.label(), Some("Position"));
            (slider.0, slider.1.numeric_value(), moved)
        };
        let (id, value, still) = frame(None);
        assert_eq!((value, still), (Some(25.0), None));
        let set = ActionData::NumericValue(80.0);
        assert_eq!(frame(Some((id, Action::SetValue, Some(set)))).2, Some(0.8));
        assert_eq!(frame(Some((id, Action::Increment, None))).2, Some(0.3));
    }

    #[test]
    fn a_row_says_all_that_it_shows() {
        let nodes = described(&Context::default(), None, |ui| {
            Row::new("Mara")
                .subtitle("Tea at five?")
                .detail("7:04")
                .marked(true)
                .command(Glyph::Phone, "Call")
                .show(ui, 1);
        });
        let named = |name| nodes.iter().find(|(_, node)| node.label() == Some(name));
        let row = &named("Mara").unwrap().1;
        assert_eq!(row.description(), Some("New, Tea at five?, 7:04"));
        assert!(named("Call: Mara").is_some());
    }
}
