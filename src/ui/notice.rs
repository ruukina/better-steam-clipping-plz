//! A short message at the top of the window that goes away by itself.

use std::time::{Duration, Instant};

use eframe::egui;

use crate::ui::title_bar;

/// How long a message stays.
const SHOWN_FOR: Duration = Duration::from_secs(4);
/// How long it stays after the mouse leaves it.
const AFTER_HOVER: Duration = Duration::from_secs(1);
/// Space below the title bar.
const GAP: f32 = 14.0;

#[derive(Default)]
pub struct Notice(Option<(String, Instant)>);

impl Notice {
    /// Shows `message` in place of the previous one.
    pub fn set(&mut self, message: String) {
        self.0 = Some((message, Instant::now() + SHOWN_FOR));
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        let Some((message, until)) = &mut self.0 else {
            return;
        };
        let response = draw(ctx, message);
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
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::symmetric(16, 10))
                .show(ui, |ui| ui.strong(message));
        })
        .response
}
