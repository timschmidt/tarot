//! The file chooser: a program of its own for each question, so that a crash or a slow disk
//! harms nothing else. The person's choice is the permission; Tarot asks nothing further.
use crate::{
    CANCELLED, DONE, FAILED, Results, apps,
    ask::{label, owned, text},
    desk::Desk,
};
use anyhow::{Context, Result};
use futures_lite::{AsyncReadExt, AsyncWriteExt};
use std::{
    collections::HashMap,
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tarot_core::portal::{Extra, FileAnswer, FileRequest, Filter, Purpose};
use zbus::{
    Connection, ObjectServer, fdo, interface,
    message::Header,
    zvariant::{ObjectPath, OwnedValue},
};

/// Replaces the installed dialog, for tests.
const DIALOG: &str = "TAROT_PORTAL_DIALOG";
/// Dialogs at one time.
const MANY: usize = 4;
/// A list of files longer than this is no longer a person's choice.
const ANSWER: u64 = 4 * 1024 * 1024;

type Options = HashMap<String, OwnedValue>;
type RawFilter = (String, Vec<(u32, String)>);
type RawChoice = (String, String, Vec<(String, String)>, String);

pub struct FileChooser(pub Arc<Desk>);

fn take<T: TryFrom<OwnedValue>>(options: &Options, key: &str) -> Option<T> {
    T::try_from(options.get(key)?.try_clone().ok()?).ok()
}

/// A path as the portal sends it: bytes that end with a zero.
fn path(mut bytes: Vec<u8>) -> Option<PathBuf> {
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    let path = PathBuf::from(OsStr::from_bytes(&bytes));
    (path.is_absolute() && !bytes.contains(&0)).then_some(path)
}

fn filter((name, rules): &RawFilter) -> Filter {
    let kind = |wanted: u32| {
        let rules = rules.iter().filter(move |(kind, _)| *kind == wanted);
        rules.map(|(_, rule)| rule.clone()).collect()
    };
    Filter {
        name: name.clone(),
        patterns: kind(0),
        types: kind(1),
    }
}

/// The filters as the app sent them, which is also how the chosen one goes back.
fn filters(options: &Options) -> (Vec<RawFilter>, usize) {
    let mut all: Vec<RawFilter> = take(options, "filters").unwrap_or_default();
    let current: Option<RawFilter> = take(options, "current_filter");
    let at = current.map(|current| {
        all.iter()
            .position(|filter| *filter == current)
            .unwrap_or_else(|| {
                all.insert(0, current);
                0
            })
    });
    (all, at.unwrap_or(0))
}

fn request(purpose: Purpose, app_id: &str, title: &str, options: &Options) -> FileRequest {
    let (all, at) = filters(options);
    let choices: Vec<RawChoice> = take(options, "choices").unwrap_or_default();
    let mut folder = take(options, "current_folder").and_then(path);
    let mut name = text(options, "current_name");
    if purpose == Purpose::Save
        && let Some(file) = take(options, "current_file").and_then(path)
    {
        folder = file.parent().map(Path::to_owned);
        if let Some(last) = file.file_name() {
            name = last.to_string_lossy().into_owned();
        }
    }
    FileRequest {
        purpose,
        app: apps::name(app_id),
        title: title.to_owned(),
        accept: label(&text(options, "accept_label")),
        multiple: purpose == Purpose::Open && take(options, "multiple").unwrap_or(false),
        filters: all.iter().map(filter).collect(),
        filter: at,
        extras: choices
            .into_iter()
            .map(|(id, label, options, chosen)| Extra {
                id,
                label,
                options,
                chosen,
            })
            .collect(),
        folder: folder.map(|folder| folder.as_os_str().as_bytes().to_vec()),
        name,
    }
}

/// Run the dialog. Dropping this closes it.
async fn dialog(request: &FileRequest) -> Result<Option<FileAnswer>> {
    let program = std::env::var_os(DIALOG).unwrap_or_else(|| "/usr/bin/tarot-apps".into());
    let mut child = async_process::Command::new(&program)
        .arg("choose-file")
        .env_remove(tarot_core::portal::SOCKET)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("starting {}", program.display()))?;
    let mut input = child.stdin.take().context("no way to ask the dialog")?;
    input.write_all(&serde_json::to_vec(request)?).await?;
    drop(input);
    let output = child.stdout.take().context("no way to hear the dialog")?;
    let mut answer = Vec::new();
    output.take(ANSWER).read_to_end(&mut answer).await?;
    let status = child.status().await?;
    anyhow::ensure!(status.success(), "the dialog ended with {status}");
    Ok(serde_json::from_slice(&answer)?)
}

fn link(path: &Path) -> Result<String> {
    let link = url::Url::from_file_path(path);
    link.map(String::from)
        .map_err(|()| anyhow::anyhow!("not an absolute path"))
}

/// Names in one folder that are not taken yet: `a.txt`, `a (2).txt`.
fn unused(folder: &Path, names: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for name in names {
        // A name from an app is a name, never a way out of the folder.
        let Some(name) = name.file_name() else {
            continue;
        };
        let stem = Path::new(name).file_stem().unwrap_or(name);
        let ending = Path::new(name).extension();
        let mut candidate = folder.join(name);
        let mut number = 2;
        while found.contains(&candidate) || candidate.symlink_metadata().is_ok() {
            let mut next = stem.to_owned();
            next.push(format!(" ({number})"));
            if let Some(ending) = ending {
                next.push(".");
                next.push(ending);
            }
            candidate = folder.join(next);
            number += 1;
        }
        found.push(candidate);
    }
    found
}

fn results(options: &Options, paths: &[PathBuf], answer: FileAnswer) -> Result<Results> {
    let links = paths.iter().map(|path| link(path));
    let links = links.collect::<Result<Vec<String>>>()?;
    let (mut all, _) = filters(options);
    let mut results = Results::from([
        ("uris".to_owned(), owned(links)),
        ("choices".to_owned(), owned(answer.extras)),
        ("writable".to_owned(), owned(true)),
    ]);
    if answer.filter < all.len() {
        let chosen = all.swap_remove(answer.filter);
        results.insert("current_filter".to_owned(), owned(chosen));
    }
    Ok(results)
}

impl FileChooser {
    #[allow(clippy::too_many_arguments)]
    async fn choose(
        &self,
        purpose: Purpose,
        handle: ObjectPath<'_>,
        app_id: &str,
        title: &str,
        options: Options,
        connection: &Connection,
        server: &ObjectServer,
        header: Header<'_>,
    ) -> fdo::Result<(u32, Results)> {
        static OPEN: AtomicUsize = AtomicUsize::new(0);
        struct One;
        impl Drop for One {
            fn drop(&mut self) {
                OPEN.fetch_sub(1, Ordering::Relaxed);
            }
        }
        self.0.check(connection, &header).await?;
        let before = OPEN.fetch_add(1, Ordering::Relaxed);
        let _one = One;
        if self.0.shell.locked() || before >= MANY {
            return Ok((FAILED, Results::new()));
        }
        let names: Vec<Vec<u8>> = take(&options, "files").unwrap_or_default();
        let work = async {
            let request = request(purpose, app_id, title, &options);
            let Some(answer) = dialog(&request).await? else {
                return Ok(None);
            };
            let paths = answer.paths.iter().map(|path| OsStr::from_bytes(path));
            let mut paths: Vec<_> = paths.map(PathBuf::from).collect();
            if purpose == Purpose::SaveInto {
                let folder = paths.pop().context("no folder was chosen")?;
                let names: Vec<_> = names
                    .into_iter()
                    .map(|mut name| {
                        name.retain(|byte| *byte != 0);
                        PathBuf::from(OsStr::from_bytes(&name))
                    })
                    .collect();
                paths = unused(&folder, &names);
            }
            if paths.is_empty() {
                return Ok(None);
            }
            results(&options, &paths, answer).map(Some)
        };
        let result = self.0.request(server, &handle, Ok(None), work).await?;
        Ok(match result {
            Ok(Some(results)) => (DONE, results),
            Ok(None) => (CANCELLED, Results::new()),
            Err(error) => {
                eprintln!("tarot-portal: file chooser: {error:#}");
                (FAILED, Results::new())
            }
        })
    }
}

#[interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooser {
    #[allow(clippy::too_many_arguments)] // Standard D-Bus signature.
    async fn open_file(
        &self,
        handle: ObjectPath<'_>,
        app_id: &str,
        _parent: &str,
        title: &str,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<(u32, Results)> {
        let purpose = if take(&options, "directory").unwrap_or(false) {
            Purpose::Folder
        } else {
            Purpose::Open
        };
        self.choose(
            purpose, handle, app_id, title, options, connection, server, header,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)] // Standard D-Bus signature.
    async fn save_file(
        &self,
        handle: ObjectPath<'_>,
        app_id: &str,
        _parent: &str,
        title: &str,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<(u32, Results)> {
        let purpose = Purpose::Save;
        self.choose(
            purpose, handle, app_id, title, options, connection, server, header,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)] // Standard D-Bus signature.
    async fn save_files(
        &self,
        handle: ObjectPath<'_>,
        app_id: &str,
        _parent: &str,
        title: &str,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<(u32, Results)> {
        let purpose = Purpose::SaveInto;
        self.choose(
            purpose, handle, app_id, title, options, connection, server, header,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pictures() -> RawFilter {
        let rules = vec![(0, "*.png".to_owned()), (1, "image/*".to_owned())];
        ("Pictures".into(), rules)
    }

    fn options() -> Options {
        HashMap::from([
            ("accept_label".to_owned(), owned("_Attach")),
            ("multiple".to_owned(), owned(true)),
            ("filters".to_owned(), owned(vec![pictures()])),
            ("current_file".to_owned(), owned(b"/tmp/a/b.txt\0".to_vec())),
            ("current_folder".to_owned(), owned(b"/tmp/other\0".to_vec())),
        ])
    }

    #[test]
    fn the_apps_wishes_reach_the_dialog() {
        let open = request(Purpose::Open, "", "Attach", &options());
        assert_eq!((open.accept.as_str(), open.multiple), ("Attach", true));
        assert_eq!(open.folder.as_deref(), Some(b"/tmp/other".as_slice()));
        assert_eq!(open.filters[0].patterns, ["*.png"]);
        assert_eq!(open.filters[0].types, ["image/*"]);
        let save = request(Purpose::Save, "", "Save", &options());
        assert_eq!((save.name.as_str(), save.multiple), ("b.txt", false));
        assert_eq!(save.folder.as_deref(), Some(b"/tmp/a".as_slice()));
    }

    #[test]
    fn an_unlisted_current_filter_joins_the_list() {
        let mut options = options();
        let other: RawFilter = ("Text".into(), vec![(1, "text/plain".into())]);
        options.insert("current_filter".into(), owned(other.clone()));
        assert_eq!(filters(&options), (vec![other, pictures()], 0));
        options.insert("current_filter".into(), owned(pictures()));
        assert_eq!(filters(&options), (vec![pictures()], 0));
    }

    #[test]
    fn answers_are_links_even_for_odd_names() {
        let answer = FileAnswer {
            paths: vec![],
            filter: 0,
            extras: vec![("a".into(), "b".into())],
        };
        let odd = PathBuf::from(OsStr::from_bytes(b"/tmp/a b%\xff.txt"));
        let results = results(&options(), &[odd], answer).unwrap();
        let links: Vec<String> = take(&results, "uris").unwrap();
        assert_eq!(links, ["file:///tmp/a%20b%25%FF.txt"]);
        assert_eq!(
            take::<RawFilter>(&results, "current_filter"),
            Some(pictures())
        );
    }

    #[test]
    fn several_files_never_replace_one_or_leave_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("a.txt"), "").unwrap();
        let names = ["a.txt", "b", "b", "../../etc/passwd", ".."].map(PathBuf::from);
        let found = unused(folder.path(), &names);
        let expected = ["a (2).txt", "b", "b (2)", "passwd"].map(|name| folder.path().join(name));
        assert_eq!(found, expected);
    }
}
