//! Lets controllers move the mouse in this app, which takes no gamepad input.
//!
//! Steam keeps the layout of a non-Steam app by its name, in one file for each type of controller.
//! This changes the files while Steam is not running. `steam_library.js` asks a running Steam.

use std::path::{Path, PathBuf};

use crate::steam::vdf;

/// "Mouse Only", made for the Steam Deck. It uses only inputs that other controllers also have.
///
/// The templates with WASD would press A and S, which are shortcuts of this app.
const TEMPLATE: &str = "controller_neptune_mouse.vdf";
/// The Steam Deck file is also used for the Steam Controller.
const TYPES: [&str; 7] = [
    "neptune",
    "xbox360",
    "xboxone",
    "ps4",
    "ps5",
    "switch_pro",
    "generic",
];

/// Uses the mouse layout for the types of controllers that have no layout for this app yet.
///
/// The app works without it, so files that cannot be changed are skipped.
pub fn use_mouse(steam: &Path, account: u64) {
    change_files(steam, account, with_entry);
}

/// Removes the layouts added by [`use_mouse`], but not another layout chosen by the user.
pub fn forget(steam: &Path, account: u64) {
    change_files(steam, account, |file| {
        let changed = file.replacen(&entry(), "", 1);
        (changed != file).then_some(changed)
    });
}

fn change_files(steam: &Path, account: u64, change: impl Fn(&str) -> Option<String>) {
    let dir = steam
        .join("steamapps/common/Steam Controller Configs")
        .join(account.to_string())
        .join("config");
    for kind in TYPES {
        let path = dir.join(format!("configset_controller_{kind}.vdf"));
        let _ = change_file(&path, &change);
    }
}

fn change_file(path: &PathBuf, change: impl Fn(&str) -> Option<String>) -> std::io::Result<()> {
    // Steam makes these files itself. Without them, controllers have never been used.
    let old = std::fs::read_to_string(path)?;
    let Some(new) = change(&old) else {
        return Ok(());
    };
    let part = path.with_extension(concat!(env!("CARGO_PKG_NAME"), ".tmp"));
    let write = || {
        std::fs::write(&part, new)?;
        std::fs::set_permissions(&part, std::fs::metadata(path)?.permissions())?;
        std::fs::rename(&part, path)
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}

/// As Steam writes it.
fn entry() -> String {
    let name = crate::NAME.to_lowercase();
    format!("\t\"{name}\"\n\t{{\n\t\t\"template\"\t\t\"{TEMPLATE}\"\n\t}}\n")
}

/// `None` if there already is a layout, or the file cannot be understood.
fn with_entry(file: &str) -> Option<String> {
    if vdf::parse(file)?.get(crate::NAME).is_some() {
        return None;
    }
    let end = file.rfind('}')?;
    Some(format!("{}{}{}", &file[..end], entry(), &file[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    const OTHER: &str =
        "\"controller_config\"\n{\n\t\"292030\"\n\t{\n\t\t\"autosave\"\t\t\"1\"\n\t}\n}\n";

    #[test]
    fn adds_and_removes_only_its_own_layout() {
        let steam = test_dir("controller-layouts");
        let dir = steam.join("steamapps/common/Steam Controller Configs/7/config");
        std::fs::create_dir_all(&dir).unwrap();
        let deck = dir.join("configset_controller_neptune.vdf");
        let xbox = dir.join("configset_controller_xboxone.vdf");
        let chosen = with_entry(OTHER).unwrap().replace(TEMPLATE, "chosen.vdf");
        std::fs::write(&deck, OTHER).unwrap();
        std::fs::write(&xbox, &chosen).unwrap();
        let read = |path| std::fs::read_to_string(path).unwrap();

        use_mouse(&steam, 7);
        let layouts = vdf::parse(&read(&deck)).unwrap();
        let layout = layouts.get("better steam clipping plz").unwrap();
        assert_eq!(layout.text("template"), Some(TEMPLATE));
        assert!(layouts.get("292030").is_some());
        assert_eq!(read(&xbox), chosen);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);

        forget(&steam, 7);
        assert_eq!(read(&deck), OTHER);
        assert_eq!(read(&xbox), chosen);
    }

    #[test]
    fn leaves_files_it_cannot_understand() {
        assert_eq!(with_entry(""), None);
        assert_eq!(with_entry("\"controller_config\"\n{\n"), None);
        let empty = with_entry("\"controller_config\"\n{\n}\n").unwrap();
        assert!(vdf::parse(&empty).unwrap().get(crate::NAME).is_some());
    }
}
