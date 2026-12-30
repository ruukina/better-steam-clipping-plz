//! Adds this app to the Start menu of Windows and removes it.
//!
//! The shortcut always has the same name and place. Adding the app again after moving it overwrites
//! the shortcut, and a copy of the app in any folder can remove it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, IShellLinkW, KF_FLAG_CREATE, SHGetKnownFolderPath, ShellLink,
};
use windows::core::{HSTRING, Interface};

use crate::registration::{Action, Failure};
use crate::translation::tr;

/// Runs in a thread of its own, because the shortcut is made with COM.
pub fn change(action: Action) -> Result<&'static str, Failure> {
    let shortcut = programs_dir()
        .map_err(|error| (tr().menu_failed)(&error.message()))?
        .join(format!("{}.lnk", crate::NAME));
    match action {
        Action::Add => {
            let exe = std::env::current_exe().map_err(|error| (tr().cannot_find_app)(&error))?;
            let existed = shortcut.exists();
            write(&shortcut, &exe).map_err(|error| (tr().menu_failed)(&error.message()))?;
            Ok(if existed {
                tr().menu.updated
            } else {
                tr().menu.added
            })
        }
        Action::Remove => match std::fs::remove_file(&shortcut) {
            Ok(()) => Ok(tr().menu.removed),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(tr().menu.absent),
            Err(error) => Err((tr().cannot_delete)(&shortcut, &error).into()),
        },
    }
}

/// The folder of the Start menu for the current user.
fn programs_dir() -> windows::core::Result<PathBuf> {
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_CREATE, None)?;
        let path = PathBuf::from(HSTRING::from_wide(text.as_wide()).to_os_string());
        CoTaskMemFree(Some(text.as_ptr().cast()));
        Ok(path)
    }
}

fn write(shortcut: &Path, exe: &Path) -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    let written = save(shortcut, exe);
    unsafe { CoUninitialize() };
    written
}

/// COM must be initialized.
fn save(shortcut: &Path, exe: &Path) -> windows::core::Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe))?;
        link.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe)))?;
        link.SetDescription(&HSTRING::from(tr().app_comment))?;
        (link.cast::<IPersistFile>()?).Save(&HSTRING::from(shortcut), true)
    }
}
