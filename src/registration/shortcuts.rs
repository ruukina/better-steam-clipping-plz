//! Reads and changes `shortcuts.vdf`, where Steam keeps non-Steam games.
//!
//! This is a binary VDF. Each item is one byte for the type, a name ending with NUL and a value. A
//! block ends with `END`. The entries of other games are kept byte for byte.

use std::ops::Range;

const BLOCK: u8 = 0;
const TEXT: u8 = 1;
const INT: u8 = 2;
const END: u8 = 8;

/// The content without any non-Steam games.
const EMPTY: &[u8] = b"\0shortcuts\0\x08\x08";

/// The app to register.
pub struct App<'a> {
    pub name: &'a str,
    pub exe: &'a str,
    pub start_dir: &'a str,
    pub icon: &'a str,
}

#[derive(Debug, PartialEq)]
pub enum Change {
    /// Newly added. Holds the app ID used in the names of the artwork files.
    Added(u32, Vec<u8>),
    /// Updated the path of an app that was moved.
    Moved(Vec<u8>),
    Present,
}

/// Makes the content of `file` with `app` registered. `None` if the file cannot be read.
pub fn register(file: Option<&[u8]>, app: &App) -> Option<Change> {
    let file = file.unwrap_or(EMPTY);
    let shortcuts = read(file)?;

    if (shortcuts.items.iter()).any(|item| same_path(&item.text(file, "Exe"), app.exe)) {
        return Some(Change::Present);
    }
    if let Some(item) = (shortcuts.items.iter()).find(|item| item.text(file, "AppName") == app.name)
    {
        let mut edits = [
            (item.field("Exe")?.value.clone(), quoted(app.exe)),
            (
                item.field("StartDir")?.value.clone(),
                app.start_dir.to_owned(),
            ),
        ];
        // Change from the back, so that earlier changes do not shift later positions.
        edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        let mut bytes = file.to_vec();
        for (range, text) in edits {
            bytes.splice(range, text.into_bytes());
        }
        return Some(Change::Moved(bytes));
    }

    let ids: Vec<u32> = (shortcuts.items.iter())
        .filter_map(|item| item.int(file, "appid"))
        .collect();
    let mut id = crc32(format!("{}{}", quoted(app.exe), app.name).as_bytes()) | 0x8000_0000;
    while ids.contains(&id) {
        id = id.wrapping_add(1) | 0x8000_0000;
    }
    let index = (shortcuts.items.iter())
        .filter_map(|item| item.key.parse::<u32>().ok())
        .max()
        .map_or(0, |last| last + 1);
    let mut bytes = file.to_vec();
    bytes.splice(shortcuts.end..shortcuts.end, entry(index, id, app));
    Some(Change::Added(id, bytes))
}

/// The content without the entries that have the name or path of this app, and their app IDs.
/// `None` if the file cannot be read.
pub fn remove(file: Option<&[u8]>, name: &str, exe: &str) -> Option<(Vec<u32>, Vec<u8>)> {
    let file = file.unwrap_or(EMPTY);
    let shortcuts = read(file)?;
    let (ours, others): (Vec<&Item>, Vec<&Item>) = (shortcuts.items.iter()).partition(|item| {
        item.text(file, "AppName") == name || same_path(&item.text(file, "Exe"), exe)
    });
    let ids = (ours.iter())
        .map(|item| item.int(file, "appid").unwrap_or_default())
        .collect();

    // Entries are named with numbers counting up from 0, so number them again to leave no gaps.
    let mut bytes = file[..shortcuts.start].to_vec();
    for (index, item) in others.iter().enumerate() {
        bytes.push(BLOCK);
        bytes.extend(index.to_string().as_bytes());
        bytes.push(0);
        bytes.extend(&file[item.body.clone()]);
    }
    bytes.extend(&file[shortcuts.end..]);
    Some((ids, bytes))
}

struct Shortcuts {
    items: Vec<Item>,
    /// Position of the first entry.
    start: usize,
    /// Position of the byte that closes the list.
    end: usize,
}

struct Item {
    key: String,
    /// From after the name to the byte that closes the entry.
    body: Range<usize>,
    fields: Vec<Field>,
}

struct Field {
    kind: u8,
    key: String,
    /// Position of the value. For a string, this is without the NUL at the end.
    value: Range<usize>,
}

impl Item {
    /// Upper and lower case in names depends on the version of Steam.
    fn field(&self, key: &str) -> Option<&Field> {
        (self.fields.iter()).find(|field| field.key.eq_ignore_ascii_case(key))
    }

    fn text(&self, file: &[u8], key: &str) -> String {
        self.field(key)
            .filter(|field| field.kind == TEXT)
            .map(|field| String::from_utf8_lossy(&file[field.value.clone()]).into_owned())
            .unwrap_or_default()
    }

    fn int(&self, file: &[u8], key: &str) -> Option<u32> {
        let field = self.field(key).filter(|field| field.kind == INT)?;
        Some(u32::from_le_bytes(
            file[field.value.clone()].try_into().ok()?,
        ))
    }
}

fn read(file: &[u8]) -> Option<Shortcuts> {
    let (root, end) = read_block(file, 0)?;
    let [list] = root.as_slice() else {
        return None;
    };
    if end != file.len() || list.kind != BLOCK || !list.key.eq_ignore_ascii_case("shortcuts") {
        return None;
    }
    let items = read_block(file, list.value.start)?
        .0
        .into_iter()
        .map(|item| {
            (item.kind == BLOCK).then_some(())?;
            Some(Item {
                fields: read_block(file, item.value.start)?.0,
                key: item.key,
                body: item.value,
            })
        })
        .collect::<Option<_>>()?;
    Some(Shortcuts {
        items,
        start: list.value.start,
        end: list.value.end - 1,
    })
}

/// Content of the block starting at `at`, and the position after its end.
fn read_block(file: &[u8], mut at: usize) -> Option<(Vec<Field>, usize)> {
    let mut fields = Vec::new();
    loop {
        let kind = *file.get(at)?;
        at += 1;
        if kind == END {
            return Some((fields, at));
        }
        let key_end = text_end(file, at)?;
        let key = String::from_utf8_lossy(&file[at..key_end]).into_owned();
        let start = key_end + 1;
        let (end, next) = match kind {
            BLOCK => read_block(file, start).map(|(_, end)| (end, end))?,
            TEXT => text_end(file, start).map(|end| (end, end + 1))?,
            // 4-byte integer, float, pointer and color.
            INT | 3 | 4 | 6 => (start + 4, start + 4),
            // 8-byte integers.
            7 | 10 => (start + 8, start + 8),
            _ => return None,
        };
        file.get(start..end)?;
        fields.push(Field {
            kind,
            key,
            value: start..end,
        });
        at = next;
    }
}

fn text_end(file: &[u8], at: usize) -> Option<usize> {
    Some(at + file.get(at..)?.iter().position(|&byte| byte == 0)?)
}

/// Writes the same fields in the same order as Steam.
fn entry(index: u32, id: u32, app: &App) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut put = |kind: u8, key: &str, value: &[u8]| {
        bytes.push(kind);
        bytes.extend(key.as_bytes());
        bytes.push(0);
        bytes.extend(value);
    };
    let text = |value: &str| [value.as_bytes(), b"\0"].concat();

    put(BLOCK, &index.to_string(), &[]);
    put(INT, "appid", &id.to_le_bytes());
    put(TEXT, "AppName", &text(app.name));
    put(TEXT, "Exe", &text(&quoted(app.exe)));
    put(TEXT, "StartDir", &text(app.start_dir));
    put(TEXT, "icon", &text(app.icon));
    put(TEXT, "ShortcutPath", &text(""));
    put(TEXT, "LaunchOptions", &text(""));
    put(INT, "IsHidden", &[0; 4]);
    put(INT, "AllowDesktopConfig", &[1, 0, 0, 0]);
    put(INT, "AllowOverlay", &[1, 0, 0, 0]);
    put(INT, "OpenVR", &[0; 4]);
    put(INT, "Devkit", &[0; 4]);
    put(TEXT, "DevkitGameID", &text(""));
    put(INT, "DevkitOverrideAppID", &[0; 4]);
    put(INT, "LastPlayTime", &[0; 4]);
    put(TEXT, "FlatpakAppID", &text(""));
    put(TEXT, "sortas", &text(""));
    put(BLOCK, "tags", &[END]);
    bytes.push(END);
    bytes
}

/// Quotes are needed to run a path with spaces.
fn quoted(path: &str) -> String {
    format!("\"{path}\"")
}

fn same_path(shortcut: &str, exe: &str) -> bool {
    let shortcut = shortcut.trim_matches('"');
    if cfg!(windows) {
        shortcut.to_lowercase() == exe.to_lowercase()
    } else {
        shortcut == exe
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: App = App {
        name: "My App",
        exe: "/new place/app",
        start_dir: "/new place",
        icon: "/icon.png",
    };

    /// A file with one game that has unknown fields.
    fn other_game() -> Vec<u8> {
        let mut file = b"\0shortcuts\0\0".to_vec();
        file.extend(b"4\0\x02appid\0\x01\0\0\x80\x01appname\0Other\0\x01exe\0\"/other\"\0");
        file.extend(b"\x07Later\0\x08\x08\x08\x08\x08\x08\x08\x08\0tags\0\x010\0Fun\0\x08\x08");
        file.extend(b"\x08\x08");
        file
    }

    fn added(change: Option<Change>) -> (u32, Vec<u8>) {
        match change {
            Some(Change::Added(id, bytes)) => (id, bytes),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn starts_a_new_file() {
        let (id, bytes) = added(register(None, &APP));
        let shortcuts = read(&bytes).unwrap();
        let [item] = shortcuts.items.as_slice() else {
            panic!()
        };
        assert_eq!(item.key, "0");
        assert_eq!(item.int(&bytes, "appid"), Some(id));
        assert!(id >= 0x8000_0000);
        assert_eq!(item.text(&bytes, "AppName"), "My App");
        assert_eq!(item.text(&bytes, "Exe"), "\"/new place/app\"");
        assert_eq!(item.text(&bytes, "StartDir"), "/new place");
        assert_eq!(item.text(&bytes, "icon"), "/icon.png");
        assert_eq!(register(Some(&bytes), &APP), Some(Change::Present));
    }

    #[test]
    fn keeps_every_byte_of_other_games() {
        let file = other_game();
        let (_, bytes) = added(register(Some(&file), &APP));
        let end = file.len() - 2;
        assert_eq!(bytes[..end], file[..end]);
        assert_eq!(bytes[bytes.len() - 2..], file[end..]);
        let shortcuts = read(&bytes).unwrap();
        assert_eq!(shortcuts.items.len(), 2);
        assert_eq!(shortcuts.items[1].key, "5");
    }

    #[test]
    fn points_a_moved_app_to_its_new_place() {
        let old = App {
            exe: "/a much longer old place/app",
            start_dir: "/old",
            ..APP
        };
        let (id, before) = added(register(Some(&other_game()), &old));
        let Some(Change::Moved(after)) = register(Some(&before), &APP) else {
            panic!()
        };
        let shortcuts = read(&after).unwrap();
        assert_eq!(shortcuts.items.len(), 2);
        assert_eq!(shortcuts.items[1].int(&after, "appid"), Some(id));
        // Only the app ID differs from registering it at the new place from the start.
        let (new_id, mut expected) = added(register(Some(&other_game()), &APP));
        let at = (expected.windows(4))
            .position(|bytes| bytes == new_id.to_le_bytes())
            .unwrap();
        expected[at..at + 4].copy_from_slice(&id.to_le_bytes());
        assert_eq!(after, expected);
    }

    #[test]
    fn removes_only_this_app() {
        // If the numbers start at 0, not a single byte of the other games changes.
        let mut others = other_game();
        others[12] = b'0';
        let (id, both) = added(register(Some(&others), &APP));
        for (name, exe) in [(APP.name, "/elsewhere/app"), ("Renamed", APP.exe)] {
            let (ids, after) = remove(Some(&both), name, exe).unwrap();
            assert_eq!(ids, [id]);
            assert_eq!(after, others);
        }
        assert_eq!(
            remove(Some(&others), APP.name, APP.exe),
            Some((vec![], others))
        );
        let (_, alone) = added(register(None, &APP));
        assert_eq!(
            remove(Some(&alone), APP.name, APP.exe).unwrap().1,
            EMPTY.to_vec()
        );
        assert_eq!(
            remove(None, APP.name, APP.exe),
            Some((vec![], EMPTY.to_vec()))
        );
    }

    #[test]
    fn renumbers_the_games_after_a_removed_one() {
        let (_, first) = added(register(None, &APP));
        let second = App {
            name: "Second",
            exe: "/second",
            ..APP
        };
        let (id, both) = added(register(Some(&first), &second));
        let (_, after) = remove(Some(&both), APP.name, APP.exe).unwrap();
        let left = read(&after).unwrap();
        assert_eq!(left.items.len(), 1);
        assert_eq!(left.items[0].key, "0");
        assert_eq!(left.items[0].int(&after, "appid"), Some(id));
        assert_eq!(left.items[0].text(&after, "Exe"), "\"/second\"");
    }

    #[test]
    fn does_not_reuse_an_app_id() {
        let (id, bytes) = added(register(None, &APP));
        // When another game already uses the same number.
        let mut taken = bytes.clone();
        for text in [&b"My App"[..], b"/new place/app"] {
            let at = taken.windows(text.len()).position(|b| b == text).unwrap();
            taken[at..at + 2].copy_from_slice(b"xx");
        }
        assert_ne!(added(register(Some(&taken), &APP)).0, id);
    }

    #[test]
    fn refuses_a_file_it_cannot_read() {
        let file = other_game();
        for size in 0..file.len() {
            assert_eq!(register(Some(&file[..size]), &APP), None, "{size}");
            assert_eq!(remove(Some(&file[..size]), APP.name, APP.exe), None);
        }
        assert_eq!(register(Some(b"\"shortcuts\" { }"), &APP), None);
        assert_eq!(register(Some(&[&file[..], b"\0"].concat()), &APP), None);
    }

    #[test]
    fn computes_crc32() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
