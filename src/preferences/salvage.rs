//! Settings this Tarot cannot take as a whole, mostly those of a newer one after going
//! back to an older package. What it does understand is used, but never written back:
//! the file stays as it is for the version that wrote it.
use super::{Preferences, check};
use toml::{Table, Value};

/// Every section that is understood, without the entries that are not.
pub(super) fn understood(text: &str) -> Preferences {
    let mut found = Preferences::default();
    let Ok(sections) = text.parse::<Table>() else {
        return found;
    };
    let mut kept = Table::new();
    kept.insert("version".into(), i64::from(found.version).into());
    for (name, mut section) in sections {
        if name == "version" {
            continue;
        }
        // Each turn removes one unknown entry; a file has at most this many.
        for _ in 0..256 {
            let mut trial = kept.clone();
            trial.insert(name.clone(), section.clone());
            let error = match trial.clone().try_into::<Preferences>() {
                Ok(preferences) => {
                    if check(&preferences).is_ok() {
                        (kept, found) = (trial, preferences);
                    }
                    break;
                }
                Err(error) => error.to_string(),
            };
            let unknown = error
                .strip_prefix("unknown field `")
                .and_then(|rest| rest.split_once('`'))
                .map(|(field, _)| field);
            if !unknown.is_some_and(|field| remove(&mut section, field)) {
                break;
            }
        }
    }
    found
}

fn remove(value: &mut Value, field: &str) -> bool {
    match value {
        Value::Table(table) => {
            table.remove(field).is_some() || table.iter_mut().any(|(_, value)| remove(value, field))
        }
        Value::Array(list) => list.iter_mut().any(|value| remove(value, field)),
        _ => false,
    }
}
