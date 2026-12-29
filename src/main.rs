//! A program that finds videos recorded in Steam, plays them and edits them.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
#[cfg(not(windows))]
mod app_menu;
mod cli;
mod confirm;
mod editor;
mod export;
mod ffmpeg;
mod file_name;
mod library;
mod mpv_render;
mod player;
mod playlist;
mod recording;
mod save_dialog;
mod shortcuts;
mod steam;
mod steam_library;
mod steam_markers;
mod text;
mod timeline;
mod title_bar;
mod track_bar;
mod vdf;

use eframe::egui;

const NAME: &str = "Better Steam Clipping Plz";
const ICON: &[u8] = include_bytes!("../assets/icon/256.png");

fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1).collect();
    let language = cli::take_language(&mut args);
    // Steam's settings are not read if the language is given or only the help is shown.
    let steam_language = if language.is_some() || cli::wants_help(&args) {
        None
    } else {
        steam::language()
    };
    text::init(language.as_deref(), steam_language.as_deref());
    let folder = match cli::parse(language.as_deref(), args) {
        cli::Request::Open(folder) => folder,
        cli::Request::Run(command) => std::process::exit(cli::run(command)),
    };
    // The playlist is made in another folder, so the path of the video must be absolute.
    let folder = folder.map(|folder| std::path::absolute(&folder).unwrap_or(folder.into()));
    // Steam sets this when it starts the app from Big Picture.
    let big_picture = std::env::var_os("SteamGamepadUI").is_some_and(|value| value == "1");
    let mut viewport = egui::ViewportBuilder::default()
        // On Wayland, the icon comes from the `.desktop` file with this name.
        .with_app_id(env!("CARGO_PKG_NAME"))
        .with_icon(eframe::icon_data::from_png_bytes(ICON).expect("app icon"))
        .with_decorations(false)
        .with_fullscreen(big_picture)
        .with_min_inner_size([1150.0, 618.0 + title_bar::HEIGHT]);
    if !big_picture {
        viewport = viewport.with_inner_size([1840.0, 930.0 + title_bar::HEIGHT]);
    } else if cfg!(not(windows)) {
        // Without a size, a small window opens first and then grows. eframe reduces this to the
        // size of the monitor. On Windows, the window is full screen from the start, and a size
        // would shrink it.
        viewport = viewport.with_inner_size([16000.0, 16000.0]);
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        NAME,
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc, folder, big_picture)?))),
    )
}

/// Writes seconds as `mm:ss.mmm`, or `h:mm:ss.mmm` from one hour.
fn format_time(seconds: f64) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let (hours, minutes) = (ms / 3_600_000, ms / 60_000 % 60);
    let rest = format!("{:02}:{:02}.{:03}", minutes, ms / 1000 % 60, ms % 1000);
    if hours > 0 {
        format!("{hours}:{rest}")
    } else {
        rest
    }
}

/// Makes an empty folder for a test inside the build folder.
#[cfg(test)]
fn test_dir(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/test-data")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::format_time;

    #[test]
    fn formats_times() {
        assert_eq!(format_time(0.0), "00:00.000");
        assert_eq!(format_time(278.485), "04:38.485");
        assert_eq!(format_time(59.9996), "01:00.000");
        assert_eq!(format_time(3725.5), "1:02:05.500");
    }
}
