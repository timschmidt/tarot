//! The file chooser that Tarot shows for apps which may not look around themselves.
//! The question comes as JSON on standard input, the answer goes to standard output.
mod folder;
mod kinds;

use crate::kit::{self, Command, Glyph, Header, Identity, Pictures, Row, Store, Tasks, Tone};
use anyhow::Context as _;
use eframe::egui::{self, Context, TextureId, Ui, ViewportCommand};
use folder::{Entry, Place};
use kinds::Kinds;
use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString},
    io::Read,
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tarot_core::portal::{FileAnswer, FileRequest, Purpose};
use tarot_ui::access;

const IDENTITY: Identity = Identity {
    id: tarot_core::portal::DIALOG,
    name: "Choose a file",
    icon: r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 28 28" width="28" height="28"><path d="M3 7.500A1.500 1.500 0 0 1 4.500 6H11l2.500 3h10A1.500 1.500 0 0 1 25 10.500V21a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" fill="#6f8f7a"/><path d="M3 12h22v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" fill="#9dbb9c"/></svg>"##,
};
/// Remembers the folder of the last choice.
const LAST: &str = "folder";
const ROW: f32 = 56.0;

type Answer = Arc<Mutex<Option<FileAnswer>>>;

pub fn run() -> anyhow::Result<()> {
    let mut question = Vec::new();
    std::io::stdin()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut question)?;
    let request: FileRequest =
        serde_json::from_slice(&question).context("The question cannot be read")?;
    let answer = Answer::default();
    let given = answer.clone();
    kit::run(&IDENTITY, move |ctx| {
        Box::new(Chooser::new(ctx, request, given))
    })?;
    println!("{}", serde_json::to_string(&*answer.lock().unwrap())?);
    Ok(())
}

enum Page {
    Places,
    Folder,
    Kinds,
    /// The options of one of the app's further questions.
    Extra(usize),
}

enum Asking {
    Folder(String),
    Replace(PathBuf),
}

struct Chooser {
    request: FileRequest,
    answer: Answer,
    page: Page,
    places: Vec<Place>,
    path: PathBuf,
    entries: Option<Result<Vec<Entry>, String>>,
    shown: Vec<Entry>,
    reading: Tasks<(PathBuf, Result<Vec<Entry>, String>)>,
    kinds: Kinds,
    filter: usize,
    newest: bool,
    chosen: BTreeSet<PathBuf>,
    name: String,
    asking: Option<Asking>,
    pictures: Pictures,
    store: Store,
    now: jiff::Zoned,
}

#[cfg(test)]
pub fn sample(ctx: &Context, purpose: Purpose) -> Box<dyn kit::App> {
    let home = std::env::var_os("HOME").unwrap();
    let request = FileRequest {
        purpose,
        app: "Notes".into(),
        folder: Some(home.as_bytes().to_vec()),
        name: "Letter.txt".into(),
        multiple: true,
        ..Default::default()
    };
    Box::new(Chooser::new(ctx, request, Answer::default()))
}

impl Chooser {
    fn new(ctx: &Context, mut request: FileRequest, answer: Answer) -> Self {
        let home = std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from);
        let store = Store::data("dialog");
        let places = folder::places(&home);
        for extra in &mut request.extras {
            if extra.options.is_empty() {
                extra.chosen = (extra.chosen == "true").to_string();
            } else if !extra.options.iter().any(|(id, _)| *id == extra.chosen) {
                extra.chosen = extra.options[0].0.clone();
            }
        }
        let asked = request.folder.as_deref().map(OsStr::from_bytes);
        let last = || {
            let last = std::fs::read(store.path(LAST)).ok()?;
            Some(PathBuf::from(OsStr::from_bytes(&last)))
        };
        // Something new needs a folder at once; for the rest the places are a start too.
        let usual = || {
            let named = |name| places.iter().find(|place| place.name == name);
            let place = named("Documents").or(named("Downloads"));
            let place = place.filter(|_| request.purpose != Purpose::Open);
            place.map(|place| place.path.clone())
        };
        let start = asked
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .or_else(|| last().filter(|path| path.is_dir()))
            .or_else(usual);
        let mut chooser = Self {
            answer,
            page: Page::Places,
            path: PathBuf::new(),
            entries: None,
            shown: Vec::new(),
            reading: Tasks::new(ctx),
            kinds: Kinds::read(Path::new("/usr/share/mime")),
            filter: request.filter.min(request.filters.len().saturating_sub(1)),
            newest: false,
            chosen: BTreeSet::new(),
            name: request.name.clone(),
            asking: None,
            pictures: Pictures::new(ctx, 96),
            store,
            now: jiff::Zoned::now(),
            places,
            request,
        };
        if chooser.request.accept.is_empty() {
            chooser.request.accept = match chooser.request.purpose {
                Purpose::Open => "Open",
                Purpose::Save | Purpose::SaveInto => "Save",
                Purpose::Folder => "Choose",
            }
            .into();
        }
        if let Some(start) = start {
            chooser.go(start);
        }
        chooser
    }

    fn go(&mut self, path: PathBuf) {
        self.page = Page::Folder;
        self.path = path.clone();
        self.entries = None;
        self.shown.clear();
        self.reading.spawn(move || {
            let entries = folder::read(&path).map_err(|error| match error.kind() {
                std::io::ErrorKind::PermissionDenied => "You may not look into it.".into(),
                std::io::ErrorKind::NotFound => "It is no longer there.".into(),
                _ => error.to_string(),
            });
            (path, entries)
        });
    }

    /// Up one folder, or to the places from where one began.
    fn up(&mut self) {
        let place = self.places.iter().any(|place| place.path == self.path);
        match self.path.parent().map(Path::to_owned) {
            Some(parent) if !place => self.go(parent),
            _ => self.page = Page::Places,
        }
    }

    fn arrange(&mut self) {
        if let Some(Ok(entries)) = &self.entries {
            let files = matches!(self.request.purpose, Purpose::Open | Purpose::Save);
            let filter = self.request.filters.get(self.filter);
            self.shown = folder::arrange(entries, &self.kinds, filter, files, self.newest);
        }
    }

    /// One tap is enough where nothing else can be said.
    fn direct(&self) -> bool {
        self.request.purpose == Purpose::Open
            && !self.request.multiple
            && self.request.extras.is_empty()
    }

    fn finish(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        if self.path.is_absolute() {
            // Without it, the next choice starts at the places again.
            let last = self.store.folder().map(|folder| folder.join(LAST));
            let _ = last.and_then(|last| kit::write_whole(&last, self.path.as_os_str().as_bytes()));
        }
        let bytes = |path: PathBuf| path.into_os_string().as_bytes().to_vec();
        let extras = self.request.extras.iter();
        *self.answer.lock().unwrap() = Some(FileAnswer {
            paths: paths.into_iter().map(bytes).collect(),
            filter: self.filter,
            extras: extras
                .map(|extra| (extra.id.clone(), extra.chosen.clone()))
                .collect(),
        });
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn accept(&mut self, ctx: &Context) {
        match self.request.purpose {
            Purpose::Open => {
                let chosen = std::mem::take(&mut self.chosen);
                self.finish(ctx, chosen.into_iter().collect());
            }
            Purpose::Folder => self.finish(ctx, vec![self.path.clone()]),
            Purpose::SaveInto => {
                if self.writable(ctx) {
                    self.finish(ctx, vec![self.path.clone()]);
                }
            }
            Purpose::Save => {
                let name = self.name.trim().to_owned();
                if let Some(reason) = folder::refuse(&name) {
                    return kit::notice(ctx, reason);
                }
                let path = self.path.join(name);
                if path.is_dir() {
                    kit::notice(ctx, "A folder has that name.");
                } else if path.symlink_metadata().is_ok() {
                    self.asking = Some(Asking::Replace(path));
                } else if self.writable(ctx) {
                    self.finish(ctx, vec![path]);
                }
            }
        }
    }

    fn writable(&self, ctx: &Context) -> bool {
        let access = rustix::fs::access(&self.path, rustix::fs::Access::WRITE_OK);
        if access.is_err() {
            kit::notice(ctx, "Nothing can be saved in this folder.");
        }
        access.is_ok()
    }

    /// The word at the top right, once there is something to accept.
    fn action(&self) -> Option<String> {
        let accept = &self.request.accept;
        match (&self.page, self.request.purpose) {
            (Page::Folder, Purpose::Open) if self.chosen.len() > 1 => {
                Some(format!("{accept} ({})", self.chosen.len()))
            }
            (Page::Folder, Purpose::Open) => (!self.chosen.is_empty()).then(|| accept.clone()),
            (Page::Folder, _) if matches!(self.entries, Some(Ok(_))) => Some(accept.clone()),
            _ => None,
        }
    }

    fn title(&self) -> String {
        let kind = |index: usize| self.request.extras[index].label.clone();
        match self.page {
            Page::Places => "Places".into(),
            Page::Kinds => "Show".into(),
            Page::Extra(index) => kind(index),
            Page::Folder => {
                let place = self.places.iter().find(|place| place.path == self.path);
                let name = || self.path.file_name().unwrap_or(OsStr::new("/"));
                place.map_or_else(
                    || name().to_string_lossy().into_owned(),
                    |place| place.name.clone(),
                )
            }
        }
    }

    /// Who asks, and what for.
    fn purpose(&self) -> String {
        let title = match (&*self.request.title, self.request.purpose) {
            ("", Purpose::Open) if self.request.multiple => "Choose files",
            ("", Purpose::Open) => "Choose a file",
            ("", Purpose::Folder) => "Choose a folder",
            ("", _) => "Save",
            (title, _) => title,
        };
        if self.request.app.is_empty() {
            title.to_owned()
        } else {
            format!("{} · {title}", self.request.app)
        }
    }

    fn places_page(&mut self, ctx: &Context, purpose: &str) {
        let mut open = None;
        kit::scroll(ctx, "places", |ui| {
            kit::section(ui, purpose);
            for place in &self.places {
                let glyph = match place.name.as_str() {
                    "Home" => Glyph::Home,
                    "Downloads" => Glyph::Download,
                    "Pictures" => Glyph::Picture,
                    "Music" => Glyph::Note,
                    "Videos" => Glyph::Video,
                    _ => Glyph::Folder,
                };
                let row = Row::new(&place.name).glyph(glyph);
                if row.show(ui, &place.path).opened {
                    open = Some(place.path.clone());
                }
            }
        });
        if let Some(path) = open {
            self.go(path);
        }
    }

    /// The kind of files, and whatever else the app asks.
    fn questions(&mut self, ui: &mut Ui) {
        if self.request.filters.len() > 1 {
            let name = &self.request.filters[self.filter].name;
            let row = Row::new("Show")
                .detail(name)
                .command(Glyph::Forward, "Kinds");
            let touch = row.show(ui, "kinds");
            if touch.opened || touch.command {
                self.page = Page::Kinds;
            }
        }
        for (index, extra) in self.request.extras.iter_mut().enumerate() {
            let id = ("extra", index);
            if extra.options.is_empty() {
                let on = extra.chosen == "true";
                let row = Row::new(&extra.label).detail(if on { "Yes" } else { "No" });
                if row.show(ui, id).opened {
                    extra.chosen = (!on).to_string();
                }
            } else {
                let chosen = extra.options.iter().find(|(id, _)| *id == extra.chosen);
                let row = Row::new(&extra.label)
                    .detail(chosen.map_or("", |(_, label)| label))
                    .command(Glyph::Forward, "Options");
                let touch = row.show(ui, id);
                if touch.opened || touch.command {
                    self.page = Page::Extra(index);
                }
            }
        }
    }

    fn folder_page(&mut self, ctx: &Context, purpose: &str) {
        let mut touched = None;
        kit::page(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Little room is left beside the keyboard: the name matters most.
            if !kit::cramped(ctx) {
                kit::section(ui, purpose);
            }
            if self.request.purpose == Purpose::Save {
                kit::inset(ui, |ui| {
                    kit::field(ui, &mut self.name, "Name", Some(Glyph::Pencil));
                });
            }
            if !kit::cramped(ctx) {
                self.questions(ui);
            }
            match &self.entries {
                None => {}
                Some(Err(error)) => {
                    kit::empty(ui, Glyph::Warning, "This folder cannot be opened", error)
                }
                Some(Ok(_)) if self.shown.is_empty() => {
                    let filter = self.request.filters.get(self.filter);
                    let text = match (self.request.purpose, filter) {
                        (Purpose::Open, Some(filter)) => {
                            format!("Only “{}” is shown.", filter.name)
                        }
                        (Purpose::Folder | Purpose::SaveInto, _) => {
                            "There is no other folder in this one.".into()
                        }
                        _ => String::new(),
                    };
                    kit::empty(ui, Glyph::Folder, "Nothing here", &text);
                }
                Some(Ok(_)) => touched = self.list(ui),
            }
        });
        let Some(index) = touched else { return };
        let entry = &self.shown[index];
        let path = self.path.join(&entry.name);
        if entry.folder {
            self.go(path);
        } else if self.request.purpose == Purpose::Save {
            self.name = entry.name.to_string_lossy().into_owned();
        } else if self.direct() {
            self.finish(ctx, vec![path]);
        } else if !self.chosen.remove(&path) {
            if !self.request.multiple {
                self.chosen.clear();
            }
            self.chosen.insert(path);
        }
    }

    fn list(&mut self, ui: &mut Ui) -> Option<usize> {
        let mut touched = None;
        let count = self.shown.len();
        let area = egui::ScrollArea::vertical()
            .id_salt(&self.path)
            .auto_shrink(false);
        let height = tarot_ui::theme::grow(ROW);
        // An assistive program must know of the files further down as well.
        let described = access::on(ui.ctx());
        let mut contents = |ui: &mut Ui, rows: std::ops::Range<usize>| {
            for index in rows {
                let seen_now = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(1.0, height));
                let in_sight = ui.is_rect_visible(seen_now);
                let entry = &self.shown[index];
                let path = self.path.join(&entry.name);
                let name = entry.name.to_string_lossy();
                let changed = entry.changed.map(|at| kit::when(at, &self.now));
                let changed = changed.unwrap_or_default();
                let about = if entry.folder {
                    changed
                } else {
                    format!("{} · {changed}", folder::size(entry.size))
                };
                let row = Row::new(&name).subtitle(&about);
                let row = if entry.folder {
                    row.glyph(Glyph::Folder)
                } else if self.chosen.contains(&path) {
                    row.picture(None, Glyph::Check).strong(true)
                } else if let Some(glyph) = seen(&entry.name).filter(|_| in_sight) {
                    let key = path.to_string_lossy();
                    let file = path.clone();
                    let picture = self.pictures.get(ui.ctx(), &key, move || contents(&file));
                    row.picture(picture, glyph)
                } else {
                    row.glyph(Glyph::Document)
                };
                let touch = row.show(ui, &entry.name);
                if !entry.folder && !self.direct() {
                    let chosen = self.chosen.contains(&path);
                    access::describe(&touch.response, |node| node.set_selected(chosen));
                }
                if touch.opened {
                    touched = Some(index);
                }
            }
        };
        if described {
            area.show(ui, |ui| contents(ui, 0..count));
        } else {
            area.show_rows(ui, height, count, contents);
        }
        touched
    }

    fn list_page(&mut self, ctx: &Context, names: Vec<String>, at: usize) -> Option<usize> {
        let mut chosen = None;
        kit::scroll(ctx, "options", |ui| {
            for (index, name) in names.iter().enumerate() {
                let row = Row::new(name).strong(index == at);
                let row = if index == at { row.detail("✓") } else { row };
                let touch = row.show(ui, index);
                access::describe(&touch.response, |node| node.set_selected(index == at));
                if touch.opened {
                    chosen = Some(index);
                }
            }
        });
        chosen
    }

    fn footer(&mut self, ctx: &Context) {
        let new = self.request.purpose != Purpose::Open;
        let folder = matches!(self.page, Page::Folder);
        let commands = [
            Command::new(Glyph::Close, "Cancel"),
            Command::new(Glyph::Home, "Places").enabled(folder),
            Command::new(Glyph::Clock, "Newest first")
                .enabled(folder)
                .lit(self.newest),
            Command::new(Glyph::Plus, "New folder").enabled(folder),
        ];
        match kit::footer(ctx, &commands[..3 + usize::from(new)]) {
            Some(0) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Some(1) => self.page = Page::Places,
            Some(2) => {
                self.newest = !self.newest;
                self.arrange();
            }
            Some(3) => self.asking = Some(Asking::Folder(String::new())),
            _ => {}
        }
    }

    fn ask(&mut self, ctx: &Context) {
        match self.asking.take() {
            Some(Asking::Replace(path)) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let question = format!("Replace “{name}”?");
                let text = "The file that is there now will be lost.";
                match kit::confirm(ctx, &question, text, "Replace") {
                    Some(true) => self.finish(ctx, vec![path]),
                    Some(false) => {}
                    None => self.asking = Some(Asking::Replace(path)),
                }
            }
            Some(Asking::Folder(mut name)) => {
                let width = 250.0_f32.min(ctx.content_rect().width() - 64.0);
                let modal = egui::Modal::new("new-folder".into())
                    .frame(
                        egui::Frame::NONE
                            .fill(kit::roles().page)
                            .corner_radius(12)
                            .inner_margin(16),
                    )
                    .show(ctx, |ui| {
                        ui.set_width(width);
                        ui.label(egui::RichText::new("New folder").size(19.0));
                        kit::field(ui, &mut name, "Folder name", None).request_focus();
                        let make = kit::button(ui, "Make it", Tone::Go).clicked()
                            || ui.input(|input| input.key_pressed(egui::Key::Enter));
                        let stop = kit::button(ui, "Cancel ", Tone::Plain).clicked();
                        make.then_some(true).or(stop.then_some(false))
                    });
                let done = modal.should_close().then_some(false);
                match modal.inner.or(done) {
                    Some(true) => self.make(ctx, name),
                    Some(false) => {}
                    None => self.asking = Some(Asking::Folder(name)),
                }
            }
            None => {}
        }
    }

    fn make(&mut self, ctx: &Context, name: String) {
        let path = self.path.join(name.trim());
        let refused = folder::refuse(name.trim()).map(str::to_owned);
        let made = refused.map_or_else(
            || std::fs::create_dir(&path).map_err(|error| made_not(&error)),
            Err,
        );
        match made {
            Ok(()) => self.go(path),
            Err(reason) => {
                kit::notice(ctx, reason);
                self.asking = Some(Asking::Folder(name));
            }
        }
    }
}

fn made_not(error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::AlreadyExists => "That name is taken.".into(),
        std::io::ErrorKind::PermissionDenied => "No folder can be made here.".into(),
        _ => error.to_string(),
    }
}

/// A small picture instead of a glyph, for files that are pictures.
fn seen(name: &OsString) -> Option<Glyph> {
    let ending = Path::new(name).extension()?.to_str()?.to_lowercase();
    matches!(&*ending, "jpg" | "jpeg" | "png" | "webp").then_some(Glyph::Picture)
}

fn contents(path: &Path) -> Option<Vec<u8>> {
    // Never wait for a pipe that took the place of a file.
    let flags = rustix::fs::OFlags::NONBLOCK.bits() as i32;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)
        .ok()?;
    let about = file.metadata().ok()?;
    let fits = about.is_file() && about.len() <= 40 << 20;
    let mut data = Vec::new();
    fits.then(|| file.take(40 << 20).read_to_end(&mut data).ok())??;
    Some(data)
}

impl kit::App for Chooser {
    fn update(&mut self, ctx: &Context, icon: TextureId) {
        while let Some((path, entries)) = self.reading.poll() {
            // A slow folder that was left again says nothing.
            if path == self.path {
                self.entries = Some(entries);
                self.arrange();
            }
        }
        self.pictures.poll(ctx);
        let (title, action) = (self.title(), self.action());
        let touch = kit::header(
            ctx,
            icon,
            &Header {
                title: &title,
                back: !matches!(self.page, Page::Places),
                action: action.as_deref(),
            },
        );
        self.footer(ctx);
        let purpose = self.purpose();
        match self.page {
            Page::Places => self.places_page(ctx, &purpose),
            Page::Folder => self.folder_page(ctx, &purpose),
            Page::Kinds => {
                let filters = self.request.filters.iter();
                let names = filters.map(|filter| filter.name.clone()).collect();
                if let Some(index) = self.list_page(ctx, names, self.filter) {
                    self.filter = index;
                    self.arrange();
                    self.page = Page::Folder;
                }
            }
            Page::Extra(which) => {
                let extra = &self.request.extras[which];
                let at = extra.options.iter().position(|(id, _)| *id == extra.chosen);
                let names = extra.options.iter().map(|(_, label)| label.clone());
                if let Some(index) = self.list_page(ctx, names.collect(), at.unwrap_or(0)) {
                    let extra = &mut self.request.extras[which];
                    extra.chosen = extra.options[index].0.clone();
                    self.page = Page::Folder;
                }
            }
        }
        if touch.back {
            match self.page {
                Page::Folder => self.up(),
                _ => self.page = Page::Folder,
            }
        }
        if touch.action {
            self.accept(ctx);
        }
        self.ask(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::{Action, ActionRequest, Node, NodeId};

    /// However long the folder, an assistive program can choose the last file and hears that
    /// it is chosen.
    #[test]
    fn a_file_out_of_sight_can_be_chosen_without_a_finger() {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let request = FileRequest {
            purpose: Purpose::Open,
            app: String::new(),
            title: String::new(),
            accept: String::new(),
            multiple: true,
            filters: vec![],
            filter: 0,
            extras: vec![],
            folder: Some(b"/".to_vec()),
            name: String::new(),
        };
        let mut chooser = Chooser::new(&ctx, request, Answer::default());
        chooser.shown = (0..200)
            .map(|index| Entry {
                name: format!("{index}.txt").into(),
                folder: false,
                size: 1,
                changed: None,
            })
            .collect();
        let mut frame = |asked: Option<NodeId>| -> Vec<(NodeId, Node)> {
            let press = |target| {
                egui::Event::AccessKitActionRequest(ActionRequest {
                    action: Action::Click,
                    target,
                    data: None,
                })
            };
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320.0, 569.0),
                )),
                events: asked.map(press).into_iter().collect(),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                kit::page(ctx, |ui| {
                    if let Some(index) = chooser.list(ui) {
                        chooser
                            .chosen
                            .insert(chooser.path.join(format!("{index}.txt")));
                    }
                });
            });
            output.platform_output.accesskit_update.unwrap().nodes
        };
        let last = |nodes: Vec<(NodeId, Node)>| {
            let mut nodes = nodes.into_iter();
            let found = nodes.find(|(_, node)| node.label() == Some("199.txt"));
            found.expect("the last file is described")
        };
        let (id, node) = last(frame(None));
        assert_eq!(node.is_selected(), Some(false));
        frame(Some(id));
        assert_eq!(last(frame(None)).1.is_selected(), Some(true));
    }
}
