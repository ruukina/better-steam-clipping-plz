//! What the dialogs over the main screen have in common, and the system's folder dialog.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use eframe::egui;

/// Least width of the buttons at the bottom of a dialog.
pub const BUTTON_WIDTH: f32 = 96.0;
pub const BUTTON_HEIGHT: f32 = 26.0;

/// Shows a dialog over the main screen, which cannot be used meanwhile.
pub fn modal<R>(
    ctx: &egui::Context,
    name: &str,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::ModalResponse<R> {
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16);
    egui::Modal::new(egui::Id::unique(name))
        .frame(frame)
        .show(ctx, content)
}

/// A button at the bottom of a dialog.
pub fn button(label: &str) -> egui::Button<'_> {
    egui::Button::new(label).min_size(egui::vec2(BUTTON_WIDTH, BUTTON_HEIGHT))
}

/// Opens the system's folder dialog at `start`. Without a title, the system's own is used.
pub fn pick_folder(
    ctx: egui::Context,
    window: &eframe::Frame,
    title: Option<&str>,
    start: Option<&Path>,
) -> Receiver<Option<PathBuf>> {
    // GNOME also shows files here. Hiding them with a filter would show folders that only have files
    // as empty.
    let mut dialog = rfd::FileDialog::new();
    if cfg!(windows) {
        // Otherwise it opens in a corner of the screen away from the app, and can hide behind it.
        dialog = dialog.set_parent(window);
    }
    if let Some(title) = title {
        dialog = dialog.set_title(title);
    }
    if let Some(start) = start.filter(|start| start.is_dir()) {
        dialog = dialog.set_directory(start);
    }
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(dialog.pick_folder());
        ctx.request_repaint();
    });
    receiver
}
