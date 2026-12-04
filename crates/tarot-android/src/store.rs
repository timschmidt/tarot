//! Installed apps: one private directory each, and one launcher entry.
//!
//! ```text
//! ~/.local/share/tarot/android/org.example.app/
//!     app.json        what the package says about itself
//!     icon.png, .svg  one of them, unless the app has no usable icon
//!     package/        base.apk, mounted read-only into the container
//!     private/        the app's own files
//!     storage/        shared storage as the app sees it
//!     data/, work/    the rest of Android's /data, an overlay on the base's
//!     image           the image that made them
//!     installed       Android has installed the package
//! ```
//!
//! `.base` beside the apps is the `/data` of an Android that has started once
//! without any app. A new image gets a new base, and every app's overlay is made
//! again; only `private` and `storage` are the user's.
use crate::apk::{Apk, Icon, Info, valid_package};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File},
    io::{self, Seek, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
};

/// The only ABI in the image. An app without native code has none to match.
pub const ABI: &str = "arm64-v8a";
/// Android 14.
pub const SDK: u32 = 34;

const ICONS: [&str; 2] = ["icon.png", "icon.svg"];

#[derive(Clone, Debug)]
pub struct Store {
    apps: PathBuf,
    entries: PathBuf,
    program: PathBuf,
}

#[derive(Clone, Debug)]
pub struct App {
    pub info: Info,
    pub directory: PathBuf,
}

impl App {
    pub fn package(&self) -> PathBuf {
        self.directory.join("package")
    }
    pub fn data(&self) -> PathBuf {
        self.directory.join("data")
    }
    pub fn work(&self) -> PathBuf {
        self.directory.join("work")
    }
    pub fn storage(&self) -> PathBuf {
        self.directory.join("storage")
    }
    /// The app's files in credential and device protected storage.
    pub fn private(&self) -> PathBuf {
        self.directory.join("private")
    }

    /// Android's side of the app was made by this image.
    pub fn belongs_to(&self, image: &str) -> bool {
        fs::read_to_string(self.directory.join("image")).is_ok_and(|found| found == image)
    }
    /// Start over with Android's side of the app. The user's files stay.
    pub fn reset(&self, image: &str) -> Result<()> {
        remove(&self.installed())?;
        for directory in [self.data(), self.work()] {
            remove(&directory)?;
            private_directory(&directory)?;
        }
        replace(&self.directory.join("image"), image.as_bytes())
    }

    fn installed(&self) -> PathBuf {
        self.directory.join("installed")
    }
    /// Android has installed the stored package.
    pub fn is_installed(&self) -> bool {
        self.installed().exists()
    }
    pub fn mark_installed(&self) -> Result<()> {
        replace(&self.installed(), b"")
    }
}

impl Store {
    /// `data_home` is `XDG_DATA_HOME`; `program` is what launcher entries run.
    pub fn new(data_home: &Path, program: &Path) -> Self {
        Self {
            apps: data_home.join("tarot/android"),
            entries: data_home.join("applications"),
            program: program.to_owned(),
        }
    }

    fn directory(&self, package: &str) -> Result<PathBuf> {
        ensure!(valid_package(package), "invalid package name {package:?}");
        Ok(self.apps.join(package))
    }

    /// Tarot recognizes Android cards and their icons by this name.
    pub fn entry_id(package: &str) -> String {
        format!("android.{package}.desktop")
    }

    pub fn get(&self, package: &str) -> Result<App> {
        let directory = self.directory(package)?;
        let file = File::open(directory.join("app.json"))
            .with_context(|| format!("{package} is not installed"))?;
        let info: Info = serde_json::from_reader(file)?;
        ensure!(info.package == package, "{package} is damaged");
        Ok(App { info, directory })
    }

    pub fn list(&self) -> Result<Vec<App>> {
        let mut apps = Vec::new();
        let entries = match fs::read_dir(&self.apps) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(apps),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            // Unfinished installations have names no package can have.
            if let Some(app) = entry?
                .file_name()
                .to_str()
                .and_then(|name| self.get(name).ok())
            {
                apps.push(app);
            }
        }
        apps.sort_by(|a, b| a.info.label.cmp(&b.info.label));
        Ok(apps)
    }

    /// An app's `/data` starts as a copy of this one.
    pub fn base(&self, image: &str) -> Base {
        Base {
            directory: self.apps.join(".base"),
            image: image.to_owned(),
        }
    }

    /// Install or update. An update keeps the app's data.
    pub fn install(&self, mut source: File) -> Result<App> {
        let apk = Apk::read(&source)?;
        let info = apk.info;
        ensure!(
            info.abis.is_empty() || info.abis.iter().any(|abi| abi == ABI),
            "{} has no {ABI} version",
            info.label
        );
        ensure!(
            info.min_sdk <= SDK,
            "{} needs a newer Android than 14",
            info.label
        );
        if let Ok(installed) = self.get(&info.package) {
            ensure!(
                info.version_code >= installed.info.version_code,
                "a newer version of {} is installed",
                info.label
            );
        }
        let directory = self.directory(&info.package)?;
        private_directory(&self.apps)?;
        private_directory(&directory)?;
        for name in ["data", "work", "storage", "private/user", "private/user_de"] {
            private_directory(&directory.join(name))?;
        }
        // Complete the new package beside the old one, then swap them.
        let staged = directory.join(".package");
        remove(&staged)?;
        private_directory(&staged)?;
        source.rewind()?;
        let mut target = File::create_new(staged.join("base.apk"))?;
        io::copy(&mut source, &mut target)?;
        target.sync_all()?;
        remove(&directory.join("installed"))?;
        remove(&directory.join("package"))?;
        fs::rename(&staged, directory.join("package"))?;
        for name in ICONS {
            remove(&directory.join(name))?;
        }
        match &apk.icon {
            Some(Icon::Png(icon)) => replace(&directory.join(ICONS[0]), icon)?,
            Some(Icon::Svg(icon)) => replace(&directory.join(ICONS[1]), icon.as_bytes())?,
            None => {}
        }
        replace(
            &directory.join("app.json"),
            &serde_json::to_vec_pretty(&info)?,
        )?;
        let app = App { info, directory };
        self.write_entry(&app)?;
        Ok(app)
    }

    /// Remove an app, its data and its launcher entry.
    pub fn remove(&self, package: &str) -> Result<()> {
        let directory = self.directory(package)?;
        if !directory.exists() {
            bail!("{package} is not installed");
        }
        remove(&self.entries.join(Self::entry_id(package)))?;
        remove(&directory)
    }

    fn write_entry(&self, app: &App) -> Result<()> {
        fs::create_dir_all(&self.entries)?;
        let mut icons = ICONS.iter().map(|name| app.directory.join(name));
        let mut entry = format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec={} launch {}\nCategories=X-Android;\n",
            escape(&app.info.label),
            self.program.display(),
            app.info.package,
        );
        if let Some(icon) = icons.find(|icon| icon.exists()) {
            entry.push_str(&format!("Icon={}\n", escape(&icon.to_string_lossy())));
        }
        let path = self.entries.join(Self::entry_id(&app.info.package));
        replace(&path, entry.as_bytes())
    }
}

/// Android's `/data` after a first start without apps, for one image.
#[derive(Clone, Debug)]
pub struct Base {
    directory: PathBuf,
    image: String,
}

impl Base {
    pub fn data(&self) -> PathBuf {
        self.directory.join("data")
    }
    pub fn is_ready(&self) -> bool {
        fs::read_to_string(self.directory.join("image")).is_ok_and(|found| found == self.image)
    }
    /// Empty it for a first start.
    pub fn reset(&self) -> Result<()> {
        remove(&self.directory)?;
        private_directory(&self.data())
    }
    pub fn mark_ready(&self) -> Result<()> {
        replace(&self.directory.join("image"), self.image.as_bytes())
    }
}

/// A value in a desktop entry. Labels are already one line of text.
fn escape(value: &str) -> String {
    value.replace('\\', "\\\\")
}

fn private_directory(path: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .with_context(|| format!("creating {}", path.display()))
}

fn replace(path: &Path, contents: &[u8]) -> Result<()> {
    let staged = path.with_extension("new");
    remove(&staged)?;
    let mut file = File::create_new(&staged)?;
    file.write_all(contents)?;
    file.sync_all()?;
    fs::rename(&staged, path).with_context(|| format!("writing {}", path.display()))
}

/// Remove a file or a directory, including ones Android made unreadable.
fn remove(path: &Path) -> Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_dir() {
        return Ok(fs::remove_file(path)?);
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    for entry in fs::read_dir(path)? {
        remove(&entry?.path())?;
    }
    Ok(fs::remove_dir(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    struct Home {
        _directory: tempfile::TempDir,
        root: PathBuf,
        store: Store,
    }

    fn home() -> Home {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().to_owned();
        let store = Store::new(&root, Path::new("/usr/bin/tarot-android"));
        Home {
            _directory: directory,
            root,
            store,
        }
    }

    fn apk(home: &Home, package: &str, label: &str, extra: &[(&str, &[u8])]) -> File {
        let manifest = fixture::manifest(package, ".Main");
        let table = fixture::table(&[(1, &[0, 0], 0, label), (2, &[0, 0], 320, "icon.png")]);
        let icon = fixture::png();
        let mut files: Vec<(&str, &[u8])> = vec![
            ("AndroidManifest.xml", &manifest),
            ("resources.arsc", &table),
            ("icon.png", &icon),
        ];
        files.extend(extra);
        let path = home.root.join("download.apk");
        fs::write(&path, fixture::package(&files)).unwrap();
        File::open(path).unwrap()
    }

    #[test]
    fn an_app_is_installed_listed_updated_and_removed() {
        let home = home();
        assert!(home.store.list().unwrap().is_empty());
        let app = home
            .store
            .install(apk(&home, "org.example.notes", "Notes", &[]))
            .unwrap();
        let entry = home
            .root
            .join("applications/android.org.example.notes.desktop");
        let text = fs::read_to_string(&entry).unwrap();
        assert!(text.contains("\nName=Notes\n"), "{text}");
        assert!(text.contains("\nExec=/usr/bin/tarot-android launch org.example.notes\n"));
        assert!(text.contains("icon.png\n"));
        assert!(app.package().join("base.apk").is_file());
        assert!(!app.belongs_to("image 1") && !app.is_installed());
        app.reset("image 1").unwrap();
        app.mark_installed().unwrap();
        assert!(app.belongs_to("image 1") && !app.belongs_to("image 2"));
        fs::write(app.private().join("user/photo"), "kept").unwrap();
        assert_eq!(
            fs::metadata(&app.directory).unwrap().permissions().mode() & 0o777,
            0o700
        );
        fs::write(app.data().join("note"), "kept").unwrap();

        home.store
            .install(apk(&home, "org.example.notes", "Better notes", &[]))
            .unwrap();
        assert_eq!(fs::read_to_string(app.data().join("note")).unwrap(), "kept");
        let apps = home.store.list().unwrap();
        assert_eq!(apps.len(), 1);
        assert!(!apps[0].is_installed(), "Android installs the update first");
        apps[0].reset("image 2").unwrap();
        assert!(!app.data().join("note").exists());
        assert!(app.private().join("user/photo").exists());
        assert_eq!(apps[0].info.label, "Better notes");

        // Android leaves directories its user cannot enter.
        let sealed = app.data().join("sealed/inner");
        fs::create_dir_all(&sealed).unwrap();
        fs::set_permissions(app.data().join("sealed"), fs::Permissions::from_mode(0o000)).unwrap();
        home.store.remove("org.example.notes").unwrap();
        assert!(!app.directory.exists() && !entry.exists());
        assert!(home.store.remove("org.example.notes").is_err());
    }

    #[test]
    fn a_base_belongs_to_one_image_and_is_not_an_app() {
        let home = home();
        let base = home.store.base("image 1");
        base.reset().unwrap();
        assert!(!base.is_ready(), "not until Android has started once");
        base.mark_ready().unwrap();
        assert!(base.is_ready());
        assert!(!home.store.base("image 2").is_ready());
        assert!(home.store.list().unwrap().is_empty());
        assert!(home.store.remove(".base").is_err());
    }

    #[test]
    fn apps_that_cannot_run_are_refused_before_anything_is_written() {
        let home = home();
        let foreign = apk(
            &home,
            "org.example.x86",
            "X",
            &[("lib/x86_64/libx.so", b"")],
        );
        let error = home.store.install(foreign).unwrap_err().to_string();
        assert!(error.contains(ABI), "{error}");
        assert!(!home.root.join("tarot").exists());
        let native = apk(
            &home,
            "org.example.arm",
            "A",
            &[("lib/arm64-v8a/liba.so", b"")],
        );
        home.store.install(native).unwrap();
    }

    #[test]
    fn names_never_lead_outside_the_store() {
        let home = home();
        fs::write(home.root.join("keep"), "").unwrap();
        for name in [
            "..",
            "../..",
            "a/../../keep",
            "",
            "/etc",
            "org.example.notes/..",
        ] {
            assert!(home.store.get(name).is_err(), "{name}");
            assert!(home.store.remove(name).is_err(), "{name}");
        }
        assert!(home.root.join("keep").exists());
        // Removing an app does not follow links it planted.
        let app = home
            .store
            .install(apk(&home, "org.example.links", "L", &[]))
            .unwrap();
        std::os::unix::fs::symlink(&home.root, app.data().join("out")).unwrap();
        home.store.remove("org.example.links").unwrap();
        assert!(home.root.join("keep").exists());
    }
}
