//! Adds this app to the Steam library as a non-Steam game and removes it.
//!
//! While Steam is running, it keeps its settings in memory and overwrites the file, so this asks
//! Steam directly through its debug port. While Steam is not running, this changes the file.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::Message;

use crate::shortcuts::{self, Change};
use crate::steam;
use crate::text::tr;

/// Steam's debug port.
const PORT: u16 = 8080;
/// Steam opens the debug port if this file is in its folder when it starts. Decky Loader uses it
/// too.
const PORT_FILE: &str = ".cef-enable-remote-debugging";
/// The page where `SteamClient` is available.
const PAGE: &str = "SharedJSContext";
const SCRIPT: &str = include_str!("steam_library.js");

/// The images, their type numbers for a running Steam, and the endings of their file names in the
/// `grid` folder.
const ARTWORK: [(&[u8], u8, &str); 4] = [
    (include_bytes!("../assets/steam/capsule.png"), 0, "p"),
    (include_bytes!("../assets/steam/hero.png"), 1, "_hero"),
    (include_bytes!("../assets/steam/logo.png"), 2, "_logo"),
    (include_bytes!("../assets/steam/header.png"), 3, ""),
];
const ICON: &[u8] = include_bytes!("../assets/steam/icon.png");

pub fn add() -> Result<(), String> {
    change(add_to_file, add_to_running)
}

pub fn remove() -> Result<(), String> {
    change(remove_from_file, remove_from_running)
}

/// Uses `file` if Steam is not running, and `running` if it is.
fn change(
    file: fn(&Path, &ThisApp) -> Result<(), String>,
    running: fn(&str, &ThisApp) -> Result<(), String>,
) -> Result<(), String> {
    let app = ThisApp::find()?;
    if !steam::running() {
        let account = (steam::accounts().into_iter().next()).ok_or(tr().no_account)?;
        return file(&config_dir(&account.steam, account.id), &app);
    }
    match find_page() {
        Port::Open(address) => running(&address, &app),
        Port::Closed => offer_debug_mode(),
        Port::Unknown => Err((tr().port_does_not_answer)(PORT)),
    }
}

struct ThisApp {
    exe: String,
    dir: String,
}

impl ThisApp {
    fn find() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|error| (tr().cannot_find_app)(&error))?;
        let text = |path: Option<&Path>| {
            path.and_then(Path::to_str)
                .map(str::to_owned)
                .ok_or(tr().steam_cannot_use_path)
        };
        Ok(Self {
            exe: text(Some(&exe))?,
            dir: text(exe.parent())?,
        })
    }
}

fn report(what: &str) {
    let text = match what {
        "added" => tr().steam_added,
        "moved" => tr().steam_moved,
        "removed" => tr().steam_removed,
        "absent" => tr().steam_absent,
        _ => tr().steam_present,
    };
    println!("{}", text(crate::NAME));
}

// Steam that is not running

fn add_to_file(config: &Path, app: &ThisApp) -> Result<(), String> {
    let path = config.join("shortcuts.vdf");
    let failed = |error| (tr().cannot_write_to)(config, &error);

    let old = read(&path)?;
    let icon = icon_path(config);
    let change = shortcuts::register(
        old.as_deref(),
        &shortcuts::App {
            name: crate::NAME,
            exe: &app.exe,
            start_dir: &app.dir,
            icon: icon.to_str().ok_or(tr().steam_cannot_use_own_path)?,
        },
    )
    .ok_or_else(|| cannot_understand(&path))?;

    let (what, bytes) = match change {
        Change::Present => {
            report("present");
            return Ok(());
        }
        Change::Moved(bytes) => ("moved", bytes),
        Change::Added(id, bytes) => {
            write_icon(&icon).map_err(failed)?;
            for (png, _, suffix) in ARTWORK {
                std::fs::write(icon.with_file_name(format!("{id}{suffix}.png")), png)
                    .map_err(failed)?;
            }
            ("added", bytes)
        }
    };
    replace(&path, &bytes)?;
    report(what);
    Ok(())
}

fn remove_from_file(config: &Path, app: &ThisApp) -> Result<(), String> {
    let path = config.join("shortcuts.vdf");
    let old = read(&path)?;
    let (ids, bytes) = shortcuts::remove(old.as_deref(), crate::NAME, &app.exe)
        .ok_or_else(|| cannot_understand(&path))?;
    if ids.is_empty() {
        report("absent");
        return Ok(());
    }
    replace(&path, &bytes)?;
    report("removed");
    delete_images(config, &ids)
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err((tr().cannot_read)(path, &error)),
    }
}

fn cannot_understand(path: &Path) -> String {
    (tr().bad_file)(path)
}

fn config_dir(root: &Path, account: u64) -> PathBuf {
    root.join("userdata")
        .join(account.to_string())
        .join("config")
}

/// Steam only remembers the path of the icon, so keep it in a place that stays when the app is
/// moved.
fn icon_path(config: &Path) -> PathBuf {
    config
        .join("grid")
        .join(concat!(env!("CARGO_PKG_NAME"), "_icon.png"))
}

fn write_icon(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(path))?;
    std::fs::write(path, ICON)
}

/// Deletes the artwork and icons of apps removed from the library.
///
/// Images changed by the user in Steam can have another extension.
fn delete_images(config: &Path, ids: &[u32]) -> Result<(), String> {
    let icon = icon_path(config);
    let names: Vec<String> = (ids.iter())
        .flat_map(|id| ARTWORK.map(|(_, _, suffix)| format!("{id}{suffix}")))
        .collect();
    let images = (std::fs::read_dir(icon.parent().unwrap_or(config)).into_iter())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            *path == icon
                || (path.file_stem().and_then(|stem| stem.to_str()))
                    .is_some_and(|stem| names.iter().any(|name| name == stem))
        });
    for path in images {
        std::fs::remove_file(&path).map_err(|error| (tr().cannot_delete)(&path, &error))?;
    }
    Ok(())
}

/// Replaces `shortcuts.vdf`, unless Steam was started in the meantime.
fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if steam::running() {
        return Err(tr().steam_just_started.to_owned());
    }
    swap(path, bytes).map_err(|error| (tr().cannot_write_to)(path, &error))
}

/// Backs up the original file and replaces it with the finished new one in a single step.
fn swap(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let beside =
        |end: &str| path.with_file_name(format!("shortcuts.vdf.{}.{end}", env!("CARGO_PKG_NAME")));
    let new = beside("tmp");
    let write = || {
        let mut file = std::fs::File::create(&new)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if path.exists() {
            std::fs::copy(path, beside("bak"))?;
            std::fs::set_permissions(&new, std::fs::metadata(path)?.permissions())?;
        }
        std::fs::rename(&new, path)
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

// Steam that is running

enum Port {
    /// The address for connecting to Steam's page.
    Open(String),
    Closed,
    /// The port is open, but Steam's page is not there.
    Unknown,
}

fn connect() -> std::io::Result<TcpStream> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, PORT));
    let stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    Ok(stream)
}

fn find_page() -> Port {
    let Ok(stream) = connect() else {
        return Port::Closed;
    };
    let address = get_json(stream).and_then(|pages| {
        (pages.as_array()?.iter())
            .find(|page| page["title"] == PAGE)
            .and_then(|page| page["webSocketDebuggerUrl"].as_str())
            .map(str::to_owned)
    });
    address.map_or(Port::Unknown, Port::Open)
}

/// The list of pages from the debug port.
fn get_json(mut stream: TcpStream) -> Option<Value> {
    write!(
        stream,
        "GET /json HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut stream = BufReader::new(stream);
    let mut size = None;
    loop {
        let mut line = String::new();
        stream.read_line(&mut line).ok()?;
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            size = value.trim().parse().ok();
        }
    }
    let mut body = Vec::new();
    stream.take(size?).read_to_end(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

/// Tells the user to exit Steam and try again, or asks whether to turn on debug mode.
fn offer_debug_mode() -> Result<(), String> {
    let account = (steam::accounts().into_iter().next()).ok_or(tr().no_account)?;
    let file = account.steam.join(PORT_FILE);
    if file.exists() {
        return Err(tr().debug_not_started.to_owned());
    }

    println!("{}", tr().steam_running);
    if !ask(tr().turn_on_debug) {
        return Err(tr().nothing_changed.to_owned());
    }
    std::fs::write(&file, "").map_err(|error| (tr().cannot_create)(&file, &error))?;
    println!("{}", tr().restart_steam);
    Ok(())
}

/// Asks whether to turn off debug mode when done. Also says that other programs may be using it.
fn offer_debug_mode_off(steam: &Path) -> Result<(), String> {
    let file = steam.join(PORT_FILE);
    if !file.exists() {
        // Already set to turn off when Steam starts again.
        return Ok(());
    }
    println!("\n{}", tr().debug_is_on);
    if !ask(tr().turn_off_debug) {
        println!("{}", tr().debug_stays_on);
        return Ok(());
    }
    std::fs::remove_file(&file).map_err(|error| (tr().cannot_delete)(&file, &error))?;
    println!("{}", tr().debug_turns_off);
    Ok(())
}

/// No answer or an unclear answer counts as no.
fn ask(question: &str) -> bool {
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

fn add_to_running(address: &str, app: &ThisApp) -> Result<(), String> {
    let (steam, config) = signed_in_dirs(address)?;
    let icon = icon_path(&config);
    write_icon(&icon).map_err(|error| (tr().cannot_write)(&icon, &error))?;

    let artwork: Vec<Value> = ARTWORK
        .iter()
        .map(|(png, kind, _)| json!({ "kind": kind, "png": data_encoding::BASE64.encode(png) }))
        .collect();
    let input = json!({
        "action": "add",
        "name": crate::NAME,
        "exe": app.exe,
        "startDir": app.dir,
        "icon": icon.to_str().ok_or(tr().steam_cannot_use_own_path)?,
        "artwork": artwork,
        "windows": cfg!(windows),
        "texts": script_texts(),
    });
    let what = run_script(address, &input)?;
    report(what.as_str().unwrap_or_default());
    offer_debug_mode_off(&steam)
}

fn remove_from_running(address: &str, app: &ThisApp) -> Result<(), String> {
    let (steam, config) = signed_in_dirs(address)?;
    let input = json!({
        "action": "remove",
        "name": crate::NAME,
        "exe": app.exe,
        "windows": cfg!(windows),
        "texts": script_texts(),
    });
    let ids: Vec<u32> = serde_json::from_value(run_script(address, &input)?)
        .map_err(|error| (tr().bad_answer)(&error.to_string()))?;
    if ids.is_empty() {
        report("absent");
    } else {
        report("removed");
        delete_images(&config, &ids)?;
    }
    offer_debug_mode_off(&steam)
}

/// The Steam folder and the `config` folder of the signed-in account.
fn signed_in_dirs(address: &str) -> Result<(PathBuf, PathBuf), String> {
    let account = signed_in(address)?;
    let steam = (steam::accounts().into_iter())
        .find(|found| found.id == account)
        .ok_or(tr().no_account_folder)?
        .steam;
    let config = config_dir(&steam, account);
    Ok((steam, config))
}

/// The reasons to show when the script fails.
fn script_texts() -> Value {
    json!({
        "noDetails": tr().no_app_details,
        "notAccepted": tr().change_not_accepted,
        "notRemoved": tr().app_not_removed,
    })
}

fn run_script(address: &str, input: &Value) -> Result<Value, String> {
    evaluate(address, &format!("{}({input})", SCRIPT.trim_end()))
}

/// Number of the signed-in account. The port opens a few seconds before sign-in.
fn signed_in(address: &str) -> Result<u64, String> {
    let give_up = Instant::now() + Duration::from_secs(10);
    loop {
        let id = evaluate(address, "globalThis.App?.m_CurrentUser?.strSteamID ?? ''")?;
        if let Some(id) = id.as_str().and_then(|id| id.parse::<u64>().ok())
            && id & 0xFFFF_FFFF != 0
        {
            return Ok(id & 0xFFFF_FFFF);
        }
        if Instant::now() > give_up {
            return Err(tr().sign_in.to_owned());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Runs JavaScript in Steam's page and returns the result.
fn evaluate(address: &str, script: &str) -> Result<Value, String> {
    let lost = |error: String| (tr().connection_lost)(&error);
    let stream = connect().map_err(|error| lost(error.to_string()))?;
    let (mut socket, _) =
        tungstenite::client(address, stream).map_err(|error| lost(error.to_string()))?;
    (socket.get_ref())
        .set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(|error| lost(error.to_string()))?;
    let request = json!({
        "id": 1,
        "method": "Runtime.evaluate",
        "params": { "expression": script, "awaitPromise": true, "returnByValue": true },
    });
    (socket.send(Message::text(request.to_string()))).map_err(|error| lost(error.to_string()))?;
    let reply = loop {
        let message = socket.read().map_err(|error| lost(error.to_string()))?;
        if let Message::Text(text) = message
            && let Ok(reply) = serde_json::from_str::<Value>(&text)
            && reply["id"] == 1
        {
            break reply;
        }
    };
    let result = &reply["result"];
    if let Some(error) = result.get("exceptionDetails").or(reply.get("error")) {
        let detail = (error["exception"]["description"].as_str())
            .or(error["message"].as_str())
            .and_then(|text| text.lines().next())
            .unwrap_or(tr().unknown_error);
        return Err((tr().steam_failed)(detail));
    }
    Ok(result["result"]["value"].clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    #[test]
    fn replaces_the_file_and_keeps_a_backup() {
        let path = test_dir("shortcuts").join("shortcuts.vdf");
        swap(&path, b"first").unwrap();
        swap(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        let mut names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "shortcuts.vdf",
                "shortcuts.vdf.better-steam-clipping-plz.bak"
            ]
        );
    }

    #[test]
    fn deletes_only_its_own_images() {
        let config = test_dir("images");
        let icon = icon_path(&config);
        write_icon(&icon).unwrap();
        let put = |name: &str| std::fs::write(icon.with_file_name(name), "").unwrap();
        let ours = ["12.png", "12p.jpg", "12_hero.png", "12_logo.png"];
        let others = ["112.png", "123p.png", "13_hero.png"];
        ours.iter().chain(&others).for_each(|name| put(name));
        delete_images(&config, &[12]).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(icon.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, others);
        delete_images(&config.join("none"), &[12]).unwrap();
    }
}
