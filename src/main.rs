//! A program that finds videos recorded in Steam, plays them and edits them.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod app;
#[cfg(not(windows))]
mod app_menu;
#[cfg(not(windows))]
mod cli;
mod confirm;
mod dialog;
mod editor;
mod export;
mod ffmpeg;
mod file_name;
mod library;
mod menu;
mod mpv_render;
mod notice;
mod output_config;
mod player;
mod playlist;
mod recording;
mod registration;
mod save_dialog;
mod settings;
mod shortcuts;
#[cfg(windows)]
mod start_menu;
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

/// Keeps a console window from opening for a program that the app runs.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn main() -> eframe::Result {
    let language = settings::language();
    text::set_language(language.as_deref(), steam::language().as_deref());
    #[cfg(not(windows))]
    {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        if !args.is_empty() {
            std::process::exit(cli::run(&args));
        }
    }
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
        Box::new(|cc| Ok(Box::new(app::App::new(cc, language, big_picture)?))),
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
