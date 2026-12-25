//! Pictures of the screen, for the person (power and volume down) and for an app that the
//! person has just allowed one. There is no other way to ask for one, and none is taken
//! while the session is locked or being locked, or while a password is asked for.
use crate::{CalloopData, Compositor, renderer::ShellRenderer};
use anyhow::{Context, Result};
use smithay::{
    reexports::{
        calloop::{
            LoopHandle, channel,
            timer::{TimeoutAction, Timer},
        },
        wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::{
            ContentHint, ContentPurpose,
        },
    },
    utils::{Physical, Size, Transform},
    wayland::text_input::TextInputSeat,
};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const LOCKED: &str = "The phone is locked";
const PRIVATE: &str = "A password is being asked for";
/// After the question closes, the app gets its keyboard focus back and draws once more.
const SETTLE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    Person,
    /// The number of the app's question.
    App(u64),
}

struct Done {
    who: For,
    result: std::result::Result<PathBuf, String>,
}

#[derive(Default)]
pub struct State {
    wanted: Option<(For, Instant)>,
    /// Pictures that are being written.
    writing: usize,
    results: Option<channel::Sender<Done>>,
    timer: bool,
}

pub fn start(handle: &LoopHandle<'static, CalloopData>, state: &mut Compositor) -> Result<()> {
    let (sender, receiver) = channel::channel::<Done>();
    handle
        .insert_source(receiver, |event, _, data| {
            if let channel::Event::Msg(done) = event {
                data.state.screenshots.writing -= 1;
                data.state.picture_done(done);
            }
        })
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    state.screenshots.results = Some(sender);
    Ok(())
}

impl Compositor {
    /// Take a picture with the next frame, or for an app once its question is off the
    /// screen.
    pub fn want_picture(&mut self, who: For) {
        if self.protected() {
            return self.picture_done(Done {
                who,
                result: Err(LOCKED.into()),
            });
        }
        // One at a time: a second press while one is due is the same wish.
        if self.screenshots.wanted.is_some() || self.screenshots.writing >= 2 {
            if let For::App(id) = who {
                self.portal_picture(id, Err("Another picture is being taken".into()));
            }
            return;
        }
        let wait = match who {
            For::Person => Duration::ZERO,
            For::App(_) => SETTLE,
        };
        self.screenshots.wanted = Some((who, Instant::now() + wait));
        self.redraw = true;
    }

    /// Nothing that was wanted before a lock is taken after it.
    pub fn forget_picture(&mut self) {
        self.screenshots.wanted = None;
    }

    /// The app is gone, but the person may have wanted one too.
    pub fn forget_app_picture(&mut self) {
        let wanted = &mut self.screenshots.wanted;
        wanted.take_if(|(who, _)| *who != For::Person);
    }

    pub fn picture_wanted(&self) -> bool {
        self.screenshots.wanted.is_some()
    }

    pub fn picture_due(&self) -> bool {
        !self.protected()
            && self.screenshots.wanted.is_some_and(|(who, after)| {
                Instant::now() >= after && (who == For::Person || !self.shell.system_menu_open)
            })
    }

    /// Draw once more when the wait is over. A closing menu draws by itself.
    pub fn schedule_picture(&mut self, handle: &LoopHandle<'static, CalloopData>) {
        let Some((_, after)) = self.screenshots.wanted else {
            return;
        };
        if self.screenshots.timer || self.shell.system_menu_open {
            return;
        }
        let wait = after.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            self.redraw = true;
            return;
        }
        let timer = handle.insert_source(Timer::from_duration(wait), |_, _, data| {
            data.state.screenshots.timer = false;
            data.state.redraw = true;
            TimeoutAction::Drop
        });
        self.screenshots.timer = timer.is_ok();
    }

    /// Whether something on the screen asks for a password, a PIN or another secret.
    pub fn private_on_screen(&self) -> bool {
        let shell = &self.shell;
        if shell.network_input.is_some()
            || shell.network.secret_prompt.is_some()
            || shell.bluetooth.prompt.is_some()
            || shell.authorization.snapshot.request.is_some()
        {
            return true;
        }
        let kind = self.seat.text_input().active_content_type();
        kind.is_some_and(|(hint, purpose)| private_field(hint, purpose))
    }

    /// Called with the finished frame still bound.
    pub fn take_picture(
        &mut self,
        shell: &ShellRenderer,
        size: Size<i32, Physical>,
        transform: Transform,
    ) {
        if self.protected() {
            self.screenshots.wanted = None;
            return;
        }
        if !self.picture_due() {
            return;
        }
        let Some((who, _)) = self.screenshots.wanted.take() else {
            return;
        };
        let pixels = if self.private_on_screen() {
            Err(PRIVATE.to_owned())
        } else {
            shell
                .capture_current_framebuffer(size)
                .map_err(|error| error.to_string())
        };
        let (pixels, sender) = match (pixels, &self.screenshots.results) {
            (Ok(pixels), Some(sender)) => (pixels, sender.clone()),
            (Err(error), _) => {
                return self.picture_done(Done {
                    who,
                    result: Err(error),
                });
            }
            (_, None) => return,
        };
        self.screenshots.writing += 1;
        let spawned = std::thread::Builder::new()
            .name("tarot-screenshot".into())
            .spawn(move || {
                let result = save(&pixels, size, transform).map_err(|error| format!("{error:#}"));
                let _ = sender.send(Done { who, result });
            });
        if let Err(error) = spawned {
            self.screenshots.writing -= 1;
            self.picture_done(Done {
                who,
                result: Err(error.to_string()),
            });
        }
    }

    fn picture_done(&mut self, done: Done) {
        match &done.result {
            Ok(_) => tracing::info!(who = ?done.who, "screenshot saved"),
            Err(error) => tracing::info!(who = ?done.who, %error, "no screenshot"),
        }
        match done.who {
            For::App(id) => self.portal_picture(id, done.result),
            // A locked screen says nothing about what was tried.
            For::Person if done.result.as_ref().is_err_and(|error| error == LOCKED) => {}
            For::Person => {
                let (summary, body) = match done.result {
                    Ok(path) => ("Screenshot saved", place(&path)),
                    Err(error) => ("Screenshot not taken", error),
                };
                if let Some(server) = &self.notifications {
                    server.tell(summary.into(), body);
                }
            }
        }
    }
}

/// The kinds of text field that a keyboard must not learn from either.
fn private_field(hint: ContentHint, purpose: ContentPurpose) -> bool {
    matches!(purpose, ContentPurpose::Password | ContentPurpose::Pin)
        || hint.intersects(ContentHint::HiddenText | ContentHint::SensitiveData)
}

/// The path as the person knows it.
fn place(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home.and_then(|home| path.strip_prefix(home).ok().map(Path::to_owned)) {
        Some(inside) => inside.display().to_string(),
        None => path.display().to_string(),
    }
}

fn save(rgba: &[u8], size: Size<i32, Physical>, transform: Transform) -> Result<PathBuf> {
    let (rgb, size) = upright(rgba, size, transform);
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, size.w as u32, size.h as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&rgb)?;
    write_new(&pictures()?.join("Screenshots"), &stamp()?, &data)
}

/// The picture as it is seen, whichever way the panel is turned, without the alpha that a
/// screen has no use for.
fn upright(
    rgba: &[u8],
    size: Size<i32, Physical>,
    transform: Transform,
) -> (Vec<u8>, Size<i32, Physical>) {
    let seen = transform.transform_size(size);
    let mut rgb = Vec::with_capacity(seen.w as usize * seen.h as usize * 3);
    // The frame was drawn with this matrix, and flipped once more for OpenGL, whose rows
    // go up. Twice the distance from the middle keeps pixels at whole numbers.
    let turn = transform.invert().matrix();
    let turn = [turn.x.x, turn.y.x, -turn.x.y, -turn.y.y].map(|part| part as i64);
    let (width, height) = (i64::from(size.w), i64::from(size.h));
    let at = |x: i32, y: i32| -> i64 {
        let right = i64::from(2 * x + 1 - seen.w);
        let up = i64::from(seen.h - 2 * y - 1);
        let column = (turn[0] * right + turn[1] * up + width - 1) / 2;
        let row = (turn[2] * right + turn[3] * up + height - 1) / 2;
        row * width + column
    };
    for y in 0..seen.h {
        let start = at(0, y);
        let step = if seen.w > 1 { at(1, y) - start } else { 0 };
        for x in 0..i64::from(seen.w) {
            let pixel = (start + x * step) as usize * 4;
            rgb.extend_from_slice(&rgba[pixel..pixel + 3]);
        }
    }
    (rgb, seen)
}

/// The person's Pictures folder, as `user-dirs.dirs` names it.
fn pictures() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .context("There is no home folder")?;
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    let names = fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    Ok(pictures_in(&names, &home))
}

fn pictures_in(names: &str, home: &Path) -> PathBuf {
    let named = names.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        (key == "XDG_PICTURES_DIR").then(|| value.trim().trim_matches('"'))
    });
    let path = named.map(|value| match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    });
    // The home folder itself means that there is no such folder.
    path.filter(|path| path.is_absolute() && path != home)
        .unwrap_or_else(|| home.join("Pictures"))
}

fn stamp() -> Result<String> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs()
        .try_into()?;
    let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: localtime_r writes a complete tm into our owned output on success.
    if unsafe { libc::localtime_r(&seconds, local.as_mut_ptr()) }.is_null() {
        anyhow::bail!("The clock is not set");
    }
    // SAFETY: the successful call above initialized local.
    let local = unsafe { local.assume_init() };
    Ok(format!(
        "Screenshot {:04}-{:02}-{:02} {:02}.{:02}.{:02}",
        local.tm_year + 1900,
        local.tm_mon + 1,
        local.tm_mday,
        local.tm_hour,
        local.tm_min,
        local.tm_sec
    ))
}

/// Never replaces a file. Only the person can read the new one.
fn write_new(folder: &Path, name: &str, data: &[u8]) -> Result<PathBuf> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .with_context(|| format!("Cannot make the folder {}", place(folder)))?;
    for number in 1..100 {
        let path = folder.join(match number {
            1 => format!("{name}.png"),
            _ => format!("{name} ({number}).png"),
        });
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).context("The picture cannot be saved"),
        };
        if let Err(error) = file.write_all(data) {
            let _ = fs::remove_file(&path);
            return Err(error).context("The picture cannot be saved");
        }
        return Ok(path);
    }
    anyhow::bail!("Too many pictures in one second")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One byte for each pixel, in rows.
    fn turned(transform: Transform) -> (Vec<u8>, (i32, i32)) {
        // a b c
        // d e f
        let rgba: Vec<u8> = b"abcdef".iter().flat_map(|p| [*p, *p, *p, 255]).collect();
        let (rgb, size) = upright(&rgba, (3, 2).into(), transform);
        let pixels = rgb.as_chunks::<3>().0.iter().map(|p| p[0]).collect();
        (pixels, (size.w, size.h))
    }

    #[test]
    fn pictures_are_upright_however_the_panel_is_turned() {
        assert_eq!(turned(Transform::Normal), (b"abcdef".to_vec(), (3, 2)));
        assert_eq!(turned(Transform::_180), (b"fedcba".to_vec(), (3, 2)));
        // The nested window's framebuffer has its first row at the bottom.
        assert_eq!(turned(Transform::Flipped180), (b"defabc".to_vec(), (3, 2)));
        assert_eq!(turned(Transform::_90), (b"daebfc".to_vec(), (2, 3)));
        assert_eq!(turned(Transform::_270), (b"cfbead".to_vec(), (2, 3)));
        assert_eq!(turned(Transform::Flipped90), (b"adbecf".to_vec(), (2, 3)));
    }

    #[test]
    fn pictures_never_replace_a_file_and_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("Pictures/Screenshots");
        let first = write_new(&folder, "Screenshot", b"1").unwrap();
        let second = write_new(&folder, "Screenshot", b"2").unwrap();
        assert_eq!(fs::read(&first).unwrap(), b"1");
        assert_eq!(second.file_name().unwrap(), "Screenshot (2).png");
        let mode = fs::metadata(&second).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn the_folder_is_the_one_the_person_has() {
        let home = Path::new("/home/ann");
        let folder = |names| pictures_in(names, home);
        assert_eq!(folder(""), Path::new("/home/ann/Pictures"));
        let named = "XDG_PICTURES_DIR=\"$HOME/Bilder\"";
        assert_eq!(folder(named), Path::new("/home/ann/Bilder"));
        let none = "XDG_PICTURES_DIR=\"$HOME/\"";
        assert_eq!(folder(none), Path::new("/home/ann/Pictures"));
    }

    #[test]
    fn password_fields_are_private() {
        let none = ContentHint::None;
        assert!(private_field(none, ContentPurpose::Password));
        assert!(private_field(none, ContentPurpose::Pin));
        assert!(private_field(
            ContentHint::HiddenText,
            ContentPurpose::Normal
        ));
        assert!(!private_field(
            ContentHint::Spellcheck,
            ContentPurpose::Normal
        ));
    }
}
