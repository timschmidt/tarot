//! What installed apps are called.
use freedesktop_desktop_entry as desktop;

/// The name in the app's desktop entry, or its id.
pub fn name(app_id: &str) -> String {
    let usable = !app_id.is_empty() && !app_id.contains('/') && !app_id.starts_with('.');
    let locales = desktop::get_languages_from_env();
    let found = usable.then(|| {
        desktop::default_paths().find_map(|folder| {
            let path = folder.join(format!("{app_id}.desktop"));
            let entry = desktop::DesktopEntry::from_path(path, Some(&locales)).ok()?;
            entry.name(&locales).map(|name| name.into_owned())
        })
    });
    found.flatten().unwrap_or_else(|| app_id.to_owned())
}
