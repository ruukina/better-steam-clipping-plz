//! 이 앱을 Steam 라이브러리에 비 Steam 게임으로 넣고 뺀다.
//!
//! 켜져 있는 Steam은 설정을 메모리에 두고 파일을 덮어쓰므로 디버그 포트로 직접
//! 요청하고, 꺼져 있으면 파일을 고친다.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::Message;

use crate::shortcuts::{self, Change};
use crate::steam;

/// Steam의 디버그 포트.
const PORT: u16 = 8080;
/// Steam 폴더에 이 파일이 있는 채로 Steam을 켜면 디버그 포트가 열린다. Decky Loader도 쓴다.
const PORT_FILE: &str = ".cef-enable-remote-debugging";
/// `SteamClient`를 쓸 수 있는 페이지.
const PAGE: &str = "SharedJSContext";
const SCRIPT: &str = include_str!("steam_library.js");

/// 그림과, 켜져 있는 Steam에 넘기는 종류 번호, `grid` 폴더의 파일 이름에 붙는 말.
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

/// Steam이 꺼져 있으면 `file`로, 켜져 있으면 `running`으로 고친다.
fn change(
    file: fn(&Path, &ThisApp) -> Result<(), String>,
    running: fn(&str, &ThisApp) -> Result<(), String>,
) -> Result<(), String> {
    let app = ThisApp::find()?;
    if !steam::running() {
        let account = (steam::accounts().into_iter().next())
            .ok_or("No Steam account was found on this PC.")?;
        return file(&config_dir(&account.steam, account.id), &app);
    }
    match find_page() {
        Port::Open(address) => running(&address, &app),
        Port::Closed => offer_debug_mode(),
        Port::Unknown => Err(format!(
            "Port {PORT} is open, but Steam does not answer there.\n\
             Try again in a moment, or exit Steam and run this again."
        )),
    }
}

struct ThisApp {
    exe: String,
    dir: String,
}

impl ThisApp {
    fn find() -> Result<Self, String> {
        let exe = std::env::current_exe()
            .map_err(|error| format!("Cannot find the path of this app: {error}"))?;
        let text = |path: Option<&Path>| {
            path.and_then(Path::to_str)
                .map(str::to_owned)
                .ok_or("Steam cannot use the path of this app.")
        };
        Ok(Self {
            exe: text(Some(&exe))?,
            dir: text(exe.parent())?,
        })
    }
}

fn report(what: &str) {
    let name = crate::NAME;
    match what {
        "added" => println!("Added '{name}' to the Steam library."),
        "moved" => println!("'{name}' was already in the Steam library. Updated its path."),
        "removed" => println!("Removed '{name}' from the Steam library."),
        "absent" => println!("'{name}' is not in the Steam library."),
        _ => println!("'{name}' is already in the Steam library."),
    }
}

// 꺼져 있는 Steam

fn add_to_file(config: &Path, app: &ThisApp) -> Result<(), String> {
    let path = config.join("shortcuts.vdf");
    let failed = |error| format!("Cannot write to {}: {error}", config.display());

    let old = read(&path)?;
    let icon = icon_path(config);
    let change = shortcuts::register(
        old.as_deref(),
        &shortcuts::App {
            name: crate::NAME,
            exe: &app.exe,
            start_dir: &app.dir,
            icon: icon.to_str().ok_or("Steam cannot use its own path.")?,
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
        Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
    }
}

fn cannot_understand(path: &Path) -> String {
    format!("Cannot understand {}. Nothing was changed.", path.display())
}

fn config_dir(root: &Path, account: u64) -> PathBuf {
    root.join("userdata")
        .join(account.to_string())
        .join("config")
}

/// Steam은 아이콘의 경로만 기억하므로, 앱을 옮겨도 남아 있는 곳에 둔다.
fn icon_path(config: &Path) -> PathBuf {
    config
        .join("grid")
        .join(concat!(env!("CARGO_PKG_NAME"), "_icon.png"))
}

fn write_icon(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(path))?;
    std::fs::write(path, ICON)
}

/// 라이브러리에서 뺀 앱들의 그림과 아이콘을 지운다.
///
/// 사용자가 Steam에서 바꾼 그림은 확장자가 다를 수 있다.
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
        std::fs::remove_file(&path)
            .map_err(|error| format!("Cannot delete {}: {error}", path.display()))?;
    }
    Ok(())
}

/// Steam이 그 사이에 켜지지 않았으면 `shortcuts.vdf`를 바꾼다.
fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if steam::running() {
        return Err("Steam has just started. Exit Steam and run this again.".to_owned());
    }
    swap(path, bytes).map_err(|error| format!("Cannot write to {}: {error}", path.display()))
}

/// 원래 파일을 백업하고, 다 쓴 새 파일로 한 번에 바꾼다.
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

// 켜져 있는 Steam

enum Port {
    /// Steam의 페이지에 붙는 주소.
    Open(String),
    Closed,
    /// 포트는 열려 있지만 Steam의 페이지가 없다.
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

/// 디버그 포트가 보여주는 페이지 목록.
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

/// Steam을 끄고 다시 하라고 안내하고, 아니면 디버그 모드를 켤지 묻는다.
fn offer_debug_mode() -> Result<(), String> {
    let account =
        (steam::accounts().into_iter().next()).ok_or("No Steam account was found on this PC.")?;
    let file = account.steam.join(PORT_FILE);
    if file.exists() {
        return Err(
            "Steam is running, but its debug mode has not started yet.\n\
             Restart Steam, then run this again."
                .to_owned(),
        );
    }

    println!(
        "Steam is running. Exit Steam and run this again.\n\n\
         Or this can be done while Steam is running, in its debug mode.\n\
         In debug mode, any program on this PC can control Steam."
    );
    if !ask("Turn on debug mode?") {
        return Err("Nothing was changed.".to_owned());
    }
    std::fs::write(&file, "")
        .map_err(|error| format!("Cannot create {}: {error}", file.display()))?;
    println!("Restart Steam, then run this again.");
    Ok(())
}

/// 일을 마친 뒤 디버그 모드를 끌지 묻는다. 다른 프로그램도 쓸 수 있다는 것을 함께 알린다.
fn offer_debug_mode_off(steam: &Path) -> Result<(), String> {
    let file = steam.join(PORT_FILE);
    if !file.exists() {
        // 이미 끄기로 해서 Steam이 다시 켜질 때 꺼진다.
        return Ok(());
    }
    println!(
        "\nSteam is in debug mode, where any program on this PC can control Steam.\n\
         Some tools, such as DECKY LOADER, need it and stop working without it."
    );
    if !ask("Turn off debug mode?") {
        println!("Debug mode stays on.");
        return Ok(());
    }
    std::fs::remove_file(&file)
        .map_err(|error| format!("Cannot delete {}: {error}", file.display()))?;
    println!("Debug mode turns off when Steam restarts.");
    Ok(())
}

/// 답이 없거나 알아볼 수 없으면 아니라고 본다.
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
    write_icon(&icon).map_err(|error| format!("Cannot write {}: {error}", icon.display()))?;

    let artwork: Vec<Value> = ARTWORK
        .iter()
        .map(|(png, kind, _)| json!({ "kind": kind, "png": data_encoding::BASE64.encode(png) }))
        .collect();
    let input = json!({
        "action": "add",
        "name": crate::NAME,
        "exe": app.exe,
        "startDir": app.dir,
        "icon": icon.to_str().ok_or("Steam cannot use its own path.")?,
        "artwork": artwork,
        "windows": cfg!(windows),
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
    });
    let ids: Vec<u32> = serde_json::from_value(run_script(address, &input)?)
        .map_err(|error| format!("Cannot understand the answer from Steam: {error}"))?;
    if ids.is_empty() {
        report("absent");
    } else {
        report("removed");
        delete_images(&config, &ids)?;
    }
    offer_debug_mode_off(&steam)
}

/// Steam 폴더와, 로그인한 계정의 `config` 폴더.
fn signed_in_dirs(address: &str) -> Result<(PathBuf, PathBuf), String> {
    let account = signed_in(address)?;
    let steam = (steam::accounts().into_iter())
        .find(|found| found.id == account)
        .ok_or("Cannot find the folder of the account signed in to Steam.")?
        .steam;
    let config = config_dir(&steam, account);
    Ok((steam, config))
}

fn run_script(address: &str, input: &Value) -> Result<Value, String> {
    evaluate(address, &format!("{}({input})", SCRIPT.trim_end()))
}

/// 로그인한 계정의 번호. 포트는 로그인보다 몇 초 먼저 열린다.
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
            return Err("Sign in to Steam, then run this again.".to_owned());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Steam의 페이지에서 JavaScript를 실행하고 결과를 돌려준다.
fn evaluate(address: &str, script: &str) -> Result<Value, String> {
    let lost = |error: String| format!("Lost the connection to Steam: {error}");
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
            .unwrap_or("unknown error");
        return Err(format!(
            "Steam could not do this: {detail}\n\
             A Steam update may have changed how it works. Exit Steam and run this again."
        ));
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
