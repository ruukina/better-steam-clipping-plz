//! Linux 데스크톱의 앱 목록에 이 앱을 넣고 뺀다.
//!
//! 파일의 이름과 위치가 항상 같아서, 앱을 옮긴 뒤 다시 넣으면 덮어쓰고 어디에 있는
//! 앱으로든 뺄 수 있다.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const ID: &str = env!("CARGO_PKG_NAME");

macro_rules! icons {
    ($($size:literal)*) => {
        [$(($size, include_bytes!(concat!("../assets/icon/", $size, ".png")).as_slice())),*]
    };
}
const ICONS: [(u32, &[u8]); 8] = icons!(16 24 32 48 64 128 256 512);

pub fn add() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("Cannot find the path of this app: {error}"))?;
    let name = crate::NAME;
    if add_to(&data_dir()?, &exe)? {
        println!("'{name}' was already in the app menu. Updated it.");
    } else {
        println!("Added '{name}' to the app menu.");
    }
    Ok(())
}

pub fn remove() -> Result<(), String> {
    let name = crate::NAME;
    if remove_from(&data_dir()?)? {
        println!("Removed '{name}' from the app menu.");
    } else {
        println!("'{name}' is not in the app menu.");
    }
    Ok(())
}

fn data_dir() -> Result<PathBuf, String> {
    // 절대 경로가 아닌 값은 무시하도록 규격에 정해져 있다.
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(".local/share")))
        .ok_or_else(|| "Cannot find your home folder.".to_owned())
}

fn entry_path(data: &Path) -> PathBuf {
    data.join("applications").join(format!("{ID}.desktop"))
}

fn icon_path(data: &Path, size: u32) -> PathBuf {
    data.join(format!("icons/hicolor/{size}x{size}/apps/{ID}.png"))
}

/// 이미 있던 것을 덮어썼으면 `true`.
fn add_to(data: &Path, exe: &Path) -> Result<bool, String> {
    let entry = entry(exe).ok_or("The app menu cannot use the path of this app.")?;
    for (size, png) in ICONS {
        write(&icon_path(data, size), png)?;
    }
    refresh_icons(data);
    let path = entry_path(data);
    let existed = path.exists();
    write(&path, entry.as_bytes())?;
    Ok(existed)
}

/// 지운 것이 있으면 `true`.
fn remove_from(data: &Path) -> Result<bool, String> {
    let icons = ICONS.map(|(size, _)| icon_path(data, size));
    let mut removed = false;
    for path in std::iter::once(entry_path(data)).chain(icons) {
        match std::fs::remove_file(&path) {
            Ok(()) => removed = true,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Cannot delete {}: {error}", path.display())),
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
        .map_err(|error| format!("Cannot write {}: {error}", path.display()))
}

/// 데스크톱은 이 폴더의 시각이 바뀌어야 아이콘을 다시 찾는다.
fn refresh_icons(data: &Path) {
    let _ = std::fs::File::open(data.join("icons/hicolor"))
        .and_then(|dir| dir.set_modified(SystemTime::now()));
}

/// `.desktop` 파일의 내용. 적을 수 없는 경로면 `None`.
fn entry(exe: &Path) -> Option<String> {
    Some(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={}\n\
         Comment=Cut and save clips from Steam game recordings\n\
         Exec={}\n\
         Icon={ID}\n\
         StartupWMClass={ID}\n\
         Categories=AudioVideo;Video;\n",
        crate::NAME,
        quoted(exe.to_str()?)?,
    ))
}

/// `Exec`에 적는 경로. 따옴표 안의 특수 문자와 `.desktop` 파일의 `\`를 차례로 처리한다.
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

        assert_eq!(add_to(&data, Path::new("/old place/app")), Ok(false));
        assert_eq!(add_to(&data, Path::new("/new/app")), Ok(true));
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
