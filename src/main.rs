//! Steam에서 녹화한 영상을 찾아 재생하고 편집하는 프로그램.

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
mod timeline;
mod title_bar;
mod track_bar;
mod vdf;

use eframe::egui;

const NAME: &str = "Better Steam Clipping Plz";
const ICON: &[u8] = include_bytes!("../assets/icon/256.png");

fn main() -> eframe::Result {
    if let Some(command) = std::env::args_os()
        .nth(1)
        .and_then(|arg| cli::command(&arg))
    {
        std::process::exit(cli::run(command));
    }
    // 재생목록은 다른 폴더에 만들어지므로 영상의 위치를 절대 경로로 바꿔 둔다.
    let folder = std::env::args_os()
        .nth(1)
        .map(|folder| std::path::absolute(&folder).unwrap_or(folder.into()));
    // Steam이 Big Picture 화면에서 앱을 실행할 때 넣는 값이다.
    let big_picture = std::env::var_os("SteamGamepadUI").is_some_and(|value| value == "1");
    let mut viewport = egui::ViewportBuilder::default()
        // Wayland에서는 이 이름과 같은 `.desktop` 파일의 아이콘이 쓰인다.
        .with_app_id(env!("CARGO_PKG_NAME"))
        .with_icon(eframe::icon_data::from_png_bytes(ICON).expect("app icon"))
        .with_decorations(false)
        .with_fullscreen(big_picture)
        .with_min_inner_size([1150.0, 618.0 + title_bar::HEIGHT]);
    if !big_picture {
        viewport = viewport.with_inner_size([1840.0, 930.0 + title_bar::HEIGHT]);
    } else if cfg!(not(windows)) {
        // 크기를 정하지 않으면 작은 창으로 열린 뒤에 커진다. eframe이 모니터의 크기로 줄여 준다.
        // Windows에서는 처음부터 전체 화면이고, 크기를 정하면 오히려 그 크기로 줄어든다.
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

/// 초를 `분:초.밀리초`로, 한 시간이 넘으면 `시:분:초.밀리초`로 쓴다.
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

/// 테스트가 쓸 빈 폴더를 빌드 폴더 안에 만든다.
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
