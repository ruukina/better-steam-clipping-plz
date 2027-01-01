//! A short message at the top of the window that goes away by itself.

use std::path::{MAIN_SEPARATOR_STR, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::ui::title_bar;

/// How long a message stays.
const SHOWN_FOR: Duration = Duration::from_secs(4);
/// How long it stays after the mouse leaves it.
const AFTER_HOVER: Duration = Duration::from_secs(1);
/// Space below the title bar.
const GAP: f32 = 14.0;
const MARGIN: egui::Margin = egui::Margin::symmetric(16, 10);

#[derive(Default)]
pub struct Notice(Option<(Message, Instant)>);

enum Message {
    Text(String),
    /// Folders in the middle are left out if it is too long for the window.
    Path(PathBuf),
}

impl Notice {
    /// Shows `message` in place of the previous one.
    pub fn set(&mut self, message: String) {
        self.0 = Some((Message::Text(message), Instant::now() + SHOWN_FOR));
    }

    /// Shows the path of a file in place of the previous message.
    pub fn set_path(&mut self, path: PathBuf) {
        self.0 = Some((Message::Path(path), Instant::now() + SHOWN_FOR));
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        let Some((message, until)) = &mut self.0 else {
            return;
        };
        let response = match message {
            Message::Text(text) => draw(ctx, text),
            Message::Path(path) => {
                let font = egui::TextStyle::Body.resolve(&ctx.global_style());
                let fits = |text: &str| {
                    let width = ctx.fonts_mut(|fonts| {
                        fonts
                            .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE)
                            .size()
                            .x
                    });
                    width <= max_text_width(ctx)
                };
                draw(ctx, &shorten(&path.display().to_string(), fits))
            }
        };
        let now = Instant::now();
        if response.contains_pointer() {
            *until = (*until).max(now + AFTER_HOVER);
        }
        if response.clicked() || now >= *until {
            self.0 = None;
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(*until - now);
        }
    }
}

/// Draws a message for this pass only.
pub fn draw(ctx: &egui::Context, message: &str) -> egui::Response {
    let window = ctx.viewport_rect();
    let top = egui::pos2(window.center().x, window.top() + title_bar::HEIGHT + GAP);
    egui::Area::new(egui::Id::unique("notice"))
        .order(egui::Order::Foreground)
        .sense(egui::Sense::click())
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(top)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(MARGIN)
                .show(ui, |ui| {
                    ui.set_max_width(max_text_width(ctx));
                    ui.strong(message);
                });
        })
        .response
}

fn max_text_width(ctx: &egui::Context) -> f32 {
    ctx.viewport_rect().width() - GAP * 2.0 - MARGIN.sum().x
}

/// Replaces folders in the middle of a path with `…` until it fits. The file name always stays.
fn shorten(path: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(path) {
        return path.to_owned();
    }
    let parts: Vec<&str> = path.split(MAIN_SEPARATOR_STR).collect();
    let Some((name, folders)) = parts.split_last() else {
        return path.to_owned();
    };
    let mut text = String::new();
    for kept in (0..folders.len()).rev() {
        let first = kept.div_ceil(2);
        let last = folders.len() - (kept - first);
        let mut parts = folders[..first].to_vec();
        parts.push("…");
        parts.extend(&folders[last..]);
        parts.push(name);
        text = parts.join(MAIN_SEPARATOR_STR);
        if fits(&text) {
            break;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paths_lose_folders_in_the_middle() {
        let path = ["", "mnt", "win", "a folder", "Steam", "x.png"].join(MAIN_SEPARATOR_STR);
        let within = |max| {
            let text = shorten(&path, |text| text.chars().count() <= max);
            text.replace(MAIN_SEPARATOR_STR, "/")
        };
        assert_eq!(within(100), "/mnt/win/a folder/Steam/x.png");
        assert_eq!(within(27), "/mnt/…/a folder/Steam/x.png");
        assert_eq!(within(20), "/mnt/…/Steam/x.png");
        assert_eq!(within(10), "/…/x.png");
        assert_eq!(within(1), "…/x.png");
    }
}
