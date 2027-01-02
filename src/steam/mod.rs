//! Finds the Steam folder, the recordings folder of each account and the names of games.

pub mod markers;
pub mod vdf;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use vdf::Value;

/// Difference between a SteamID64 and the account number used as a folder name in `userdata`.
const STEAM_ID_BASE: u64 = 76_561_197_960_265_728;

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub id: u64,
    pub name: String,
    pub last_used: u64,
    /// The Steam folder this account belongs to.
    pub steam: PathBuf,
    /// Folders that may have videos. The folder set now comes first. Older videos can still be in the
    /// default folder.
    pub recording_dirs: Vec<PathBuf>,
    /// The folder Steam exports videos to.
    pub export_dir: Option<PathBuf>,
}

/// Returns every Steam account on this PC, the most recently used first.
pub fn accounts() -> Vec<Account> {
    let mut accounts: Vec<Account> = installations()
        .iter()
        .flat_map(|root| accounts_in(root))
        .collect();
    accounts.sort_by_key(|account| std::cmp::Reverse(account.last_used));
    accounts
}

/// Whether Steam is running.
#[cfg(not(windows))]
pub fn running() -> bool {
    std::fs::read_dir("/proc").is_ok_and(|processes| {
        processes.flatten().any(|process| {
            std::fs::read_to_string(process.path().join("comm"))
                .is_ok_and(|name| name.trim_end() == "steam")
        })
    })
}

/// Whether Steam is running. If this is unknown, it is taken as running.
#[cfg(windows)]
pub fn running() -> bool {
    use std::os::windows::process::CommandExt;

    std::process::Command::new("tasklist")
        .creation_flags(crate::CREATE_NO_WINDOW)
        .args(["/FI", "IMAGENAME eq steam.exe", "/FO", "CSV", "/NH"])
        .output()
        .map_or(true, |output| {
            String::from_utf8_lossy(&output.stdout)
                .to_lowercase()
                .contains("\"steam.exe\"")
        })
}

/// The language of Steam's interface, by Steam's own name such as `koreana`.
#[cfg(windows)]
pub fn language() -> Option<String> {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|key| key.get_value::<String, _>("Language"))
        .ok()
        .filter(|language| !language.is_empty())
}

/// The language of Steam's interface, by Steam's own name such as `koreana`.
#[cfg(not(windows))]
pub fn language() -> Option<String> {
    let home = std::env::home_dir()?;
    [
        ".steam",
        ".var/app/com.valvesoftware.Steam/.steam",
        "snap/steam/common/.steam",
    ]
    .iter()
    .find_map(|dir| language_in(&home.join(dir).join("registry.vdf")))
}

/// On Linux, Steam keeps in this file what it keeps in the registry on Windows.
#[cfg(not(windows))]
fn language_in(registry: &Path) -> Option<String> {
    let registry = read_vdf(registry)?;
    let steam = ["HKCU", "Software", "Valve", "Steam"]
        .iter()
        .try_fold(&registry, |block, key| block.get(key))?;
    let language = steam.text("language")?;
    (!language.is_empty()).then(|| language.to_owned())
}

fn installations() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for candidate in candidates() {
        if let Ok(path) = candidate.canonicalize()
            && path.join("userdata").is_dir()
            && !found.contains(&path)
        {
            found.push(path);
        }
    }
    found
}

#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let read = |root, key: &str, value: &str| {
        RegKey::predef(root)
            .open_subkey(key)
            .and_then(|key| key.get_value::<String, _>(value))
            .ok()
            .map(PathBuf::from)
    };
    [
        read(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        read(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
        Some(PathBuf::from(r"C:\Program Files (x86)\Steam")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(not(windows))]
fn candidates() -> Vec<PathBuf> {
    let Some(home) = std::env::home_dir() else {
        return Vec::new();
    };
    [
        ".steam/steam",
        ".local/share/Steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        "snap/steam/common/.local/share/Steam",
    ]
    .iter()
    .map(|path| home.join(path))
    .collect()
}

fn accounts_in(root: &Path) -> Vec<Account> {
    let logins = read_vdf(&root.join("config/loginusers.vdf"));
    let Ok(entries) = std::fs::read_dir(root.join("userdata")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let id: u64 = entry.file_name().to_str()?.parse().ok()?;
            if id == 0 {
                return None;
            }
            let login = logins
                .as_ref()
                .and_then(|logins| logins.get(&(STEAM_ID_BASE + id).to_string()));
            let field = |key| login.and_then(|login| login.text(key));

            let default_dir = entry.path().join("gamerecordings");
            let config = read_vdf(&entry.path().join("config/localconfig.vdf"));
            let configured_dir = |key| {
                config
                    .as_ref()
                    .and_then(|config| config.get("GameRecording")?.text(key))
                    .filter(|path| !path.is_empty())
                    .map(PathBuf::from)
            };
            let mut recording_dirs: Vec<PathBuf> =
                configured_dir("BackgroundRecordPath").into_iter().collect();
            if !recording_dirs.contains(&default_dir) {
                recording_dirs.push(default_dir);
            }

            Some(Account {
                id,
                name: field("PersonaName").map_or_else(|| id.to_string(), str::to_owned),
                last_used: field("Timestamp").and_then(|t| t.parse().ok()).unwrap_or(0),
                steam: root.to_owned(),
                recording_dirs,
                export_dir: configured_dir("ExportDirectory"),
            })
        })
        .collect()
}

/// App IDs and names of the installed games.
pub fn game_names(root: &Path) -> HashMap<String, String> {
    let mut libraries = vec![root.to_owned()];
    if let Some(folders) = read_vdf(&root.join("steamapps/libraryfolders.vdf")) {
        libraries.extend(
            folders
                .entries()
                .iter()
                .filter_map(|(_, folder)| folder.text("path").map(PathBuf::from)),
        );
    }

    let mut names = HashMap::new();
    for library in libraries {
        let Ok(entries) = std::fs::read_dir(library.join("steamapps")) else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(app_id) = file_name
                .to_str()
                .and_then(|name| name.strip_prefix("appmanifest_")?.strip_suffix(".acf"))
            else {
                continue;
            };
            if let Some(manifest) = read_vdf(&entry.path())
                && let Some(name) = manifest.text("name")
            {
                names.insert(app_id.to_owned(), name.to_owned());
            }
        }
    }
    names
}

fn read_vdf(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    vdf::parse(&String::from_utf8_lossy(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    #[cfg(not(windows))]
    #[test]
    fn reads_language() {
        let path = test_dir("steam-language").join("registry.vdf");
        let write = |language: &str| {
            let text = format!(
                r#""Registry" {{ "HKLM" {{ }} "HKCU" {{ "Software" {{ "Valve" {{ "Steam" {{
                    "Rate" "30000" {language}
                }} }} }} }} }}"#
            );
            std::fs::write(&path, text).unwrap();
        };
        write(r#""language" "koreana""#);
        assert_eq!(language_in(&path).as_deref(), Some("koreana"));
        write(r#""language" """#);
        assert_eq!(language_in(&path), None);
        write("");
        assert_eq!(language_in(&path), None);
        assert_eq!(language_in(&path.with_file_name("none")), None);
    }

    #[test]
    fn finds_configured_and_default_folders_per_account() {
        let root = test_dir("steam-accounts");
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "config/loginusers.vdf",
            r#""users" { "76561197960265729" { "PersonaName" "First" "timestamp" "10" } }"#,
        );
        write(
            "userdata/1/config/localconfig.vdf",
            r#""UserLocalConfigStore" { "GameRecording" { "BackgroundRecordPath" "D:\\Steam Recordings" "ExportDirectory" "D:\\Videos" } }"#,
        );
        write(
            "userdata/2/config/localconfig.vdf",
            r#""UserLocalConfigStore" { }"#,
        );
        std::fs::create_dir_all(root.join("userdata/0")).unwrap();
        std::fs::create_dir_all(root.join("userdata/anonymous")).unwrap();

        let mut accounts = accounts_in(&root);
        accounts.sort_by_key(|account| account.id);

        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].name, "First");
        assert_eq!(accounts[0].last_used, 10);
        assert_eq!(
            accounts[0].recording_dirs,
            [
                PathBuf::from(r"D:\Steam Recordings"),
                root.join("userdata/1/gamerecordings"),
            ]
        );
        assert_eq!(accounts[0].export_dir, Some(PathBuf::from(r"D:\Videos")));
        assert_eq!(accounts[1].name, "2");
        assert_eq!(accounts[1].export_dir, None);
        assert_eq!(
            accounts[1].recording_dirs,
            [root.join("userdata/2/gamerecordings")]
        );
    }

    #[test]
    fn reads_game_names_from_every_library() {
        let root = test_dir("steam-games");
        let other = root.join("other");
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::create_dir_all(other.join("steamapps")).unwrap();
        let escaped = other.display().to_string().replace('\\', "\\\\");
        std::fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!(r#""libraryfolders" {{ "1" {{ "path" "{escaped}" }} }}"#),
        )
        .unwrap();
        std::fs::write(
            other.join("steamapps/appmanifest_42.acf"),
            r#""AppState" { "appid" "42" "name" "Some Game" }"#,
        )
        .unwrap();

        assert_eq!(game_names(&root)["42"], "Some Game");
    }
}
