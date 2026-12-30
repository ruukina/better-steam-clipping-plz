//! What the app remembers for the next run. Nothing is written until the user changes a setting.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::translation::tr;

/// The code of the language chosen by the user.
pub fn language() -> Option<String> {
    language_in(&path()?)
}

/// Remembers the chosen language. `None` forgets it.
pub fn set_language(code: Option<&str>) -> Result<(), String> {
    let path = path().ok_or(tr().home_not_found)?;
    write(&path, code)
}

fn path() -> Option<PathBuf> {
    let folder = if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else {
        // The specification says to ignore values that are not absolute paths.
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| Some(std::env::home_dir()?.join(".config")))?
    };
    Some(folder.join(env!("CARGO_PKG_NAME")).join("settings.json"))
}

fn language_in(path: &Path) -> Option<String> {
    let settings: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some(settings["language"].as_str()?.to_owned())
}

fn write(path: &Path, language: Option<&str>) -> Result<(), String> {
    let Some(language) = language else {
        return match std::fs::remove_file(path) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err((tr().cannot_delete)(path, &error))
            }
            _ => Ok(()),
        };
    };
    let text = format!("{:#}\n", json!({ "language": language }));
    std::fs::create_dir_all(path.parent().unwrap_or(path))
        .and_then(|()| std::fs::write(path, text))
        .map_err(|error| (tr().cannot_write)(path, &error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    #[test]
    fn remembers_and_forgets_the_language() {
        let path = test_dir("settings").join("new/settings.json");
        assert_eq!(language_in(&path), None);
        assert_eq!(write(&path, None), Ok(()));

        write(&path, Some("ko")).unwrap();
        assert_eq!(language_in(&path).as_deref(), Some("ko"));
        write(&path, Some("en")).unwrap();
        assert_eq!(language_in(&path).as_deref(), Some("en"));

        write(&path, None).unwrap();
        assert!(!path.exists());
        std::fs::write(&path, "broken").unwrap();
        assert_eq!(language_in(&path), None);
    }
}
