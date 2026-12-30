//! Adds this app to the app menu of a Linux desktop and removes it.
//!
//! The files always have the same names and places. Adding the app again after moving it overwrites
//! them, and a copy of the app in any folder can remove them.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::registration::{Action, Failure};
use crate::translation::{self, tr};

const ID: &str = env!("CARGO_PKG_NAME");

macro_rules! icons {
    ($($size:literal)*) => {
        [$(($size, include_bytes!(concat!("../../assets/icon/", $size, ".png")).as_slice())),*]
    };
}
const ICONS: [(u32, &[u8]); 8] = icons!(16 24 32 48 64 128 256 512);

pub fn change(action: Action) -> Result<&'static str, Failure> {
    let data = data_dir()?;
    Ok(match action {
        Action::Add => {
            let exe = std::env::current_exe().map_err(|error| (tr().cannot_find_app)(&error))?;
            if add_to(&data, &exe)? {
                tr().menu.updated
            } else {
                tr().menu.added
            }
        }
        Action::Remove if remove_from(&data)? => tr().menu.removed,
        Action::Remove => tr().menu.absent,
    })
}

fn data_dir() -> Result<PathBuf, String> {
    // The specification says to ignore values that are not absolute paths.
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(".local/share")))
        .ok_or_else(|| tr().home_not_found.to_owned())
}

fn entry_path(data: &Path) -> PathBuf {
    data.join("applications").join(format!("{ID}.desktop"))
}

fn icon_path(data: &Path, size: u32) -> PathBuf {
    data.join(format!("icons/hicolor/{size}x{size}/apps/{ID}.png"))
}

/// `true` if it replaced an existing entry.
fn add_to(data: &Path, exe: &Path) -> Result<bool, Failure> {
    let entry = entry(exe).ok_or_else(|| Failure::lasting(tr().menu_cannot_use_path))?;
    for (size, png) in ICONS {
        write(&icon_path(data, size), png)?;
    }
    refresh_icons(data);
    let path = entry_path(data);
    let existed = path.exists();
    write(&path, entry.as_bytes())?;
    Ok(existed)
}

/// `true` if anything was deleted.
fn remove_from(data: &Path) -> Result<bool, String> {
    let icons = ICONS.map(|(size, _)| icon_path(data, size));
    let mut removed = false;
    for path in std::iter::once(entry_path(data)).chain(icons) {
        match std::fs::remove_file(&path) {
            Ok(()) => removed = true,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err((tr().cannot_delete)(&path, &error)),
        }
    }
    if removed {
        refresh_icons(data);
    }
    Ok(removed)
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().unwrap_or(path))
        .and_then(|()| std::fs::write(path, bytes))
        .map_err(|error| (tr().cannot_write)(path, &error))
}

/// Desktops look for icons again only when the time of this folder changes.
fn refresh_icons(data: &Path) {
    let _ = std::fs::File::open(data.join("icons/hicolor"))
        .and_then(|dir| dir.set_modified(SystemTime::now()));
}

/// Content of the `.desktop` file. `None` if the path cannot be written in it.
fn entry(exe: &Path) -> Option<String> {
    let comments: String = translation::app_comments()
        .map(|(language, comment)| match language {
            "en" => format!("Comment={comment}\n"),
            _ => format!("Comment[{language}]={comment}\n"),
        })
        .collect();
    Some(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={}\n\
         {comments}\
         Exec={}\n\
         Icon={ID}\n\
         StartupWMClass={ID}\n\
         Categories=AudioVideo;Video;\n",
        crate::NAME,
        quoted(exe.to_str()?)?,
    ))
}

/// The path for `Exec`. Escapes special characters inside the quotes, and then `\` for the
/// `.desktop` file.
fn quoted(path: &str) -> Option<String> {
    let mut text = String::from("\"");
    for letter in path.chars() {
        match letter {
            '"' | '`' | '$' => text.extend(["\\\\", letter.encode_utf8(&mut [0; 4])]),
            '\\' => text.push_str("\\\\\\\\"),
            '%' => text.push_str("%%"),
            _ if letter.is_control() => return None,
            _ => text.push(letter),
        }
    }
    text.push('"');
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    fn files(dir: &Path) -> usize {
        (std::fs::read_dir(dir).unwrap().flatten())
            .map(|entry| match entry.path() {
                path if path.is_dir() => files(&path),
                _ => 1,
            })
            .sum()
    }

    #[test]
    fn adds_moves_and_removes() {
        let data = test_dir("app-menu");
        let other = data.join("applications/other.desktop");
        write(&other, b"other").unwrap();
        assert_eq!(remove_from(&data), Ok(false));

        assert!(!add_to(&data, Path::new("/old place/app")).unwrap());
        assert!(add_to(&data, Path::new("/new/app")).unwrap());
        let text = std::fs::read_to_string(entry_path(&data)).unwrap();
        assert!(text.contains("\nExec=\"/new/app\"\n"), "{text}");
        assert_eq!(files(&data), 2 + ICONS.len());

        assert_eq!(remove_from(&data), Ok(true));
        assert_eq!(files(&data), 1);
        assert!(other.exists());
    }

    #[test]
    fn escapes_the_path() {
        assert_eq!(quoted("/a b/c").unwrap(), r#""/a b/c""#);
        assert_eq!(quoted(r#"/$a"`\%"#).unwrap(), r#""/\\$a\\"\\`\\\\%%""#);
        assert_eq!(quoted("/a\nb"), None);
    }
}
