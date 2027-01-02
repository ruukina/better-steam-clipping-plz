//! The dialog that tells what this app is.

use eframe::egui;

use crate::translation::tr;
use crate::ui::dialog;
use crate::{ICON, NAME};

const TAGLINE: &str = "Please improve the Steam recording editor. Until then...";
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
/// The tag or branch whose README describes this version. Versions in development, such as
/// `0.1.1-dev`, have no tag.
const REVISION: &str = if env!("CARGO_PKG_VERSION_PRE").is_empty() {
    concat!("v", env!("CARGO_PKG_VERSION"))
} else {
    "next"
};
const BUILT_WITH: &str = "mpv, FFmpeg, egui";
const ICON_SIZE: f32 = 96.0;
const WIDTH: f32 = 430.0;

#[derive(Default)]
pub struct About {
    open: bool,
    icon: Option<egui::TextureHandle>,
}

impl About {
    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let icon = self.icon.get_or_insert_with(|| load_icon(ctx));
        let modal = dialog::modal(ctx, "about", |ui| {
            ui.set_width(WIDTH);
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                ui.image((icon.id(), egui::Vec2::splat(ICON_SIZE)));
                ui.add_space(6.0);
                ui.heading(NAME);
                ui.weak((tr().version)(env!("CARGO_PKG_VERSION")));
                ui.add_space(10.0);
                ui.label(egui::RichText::new(TAGLINE).italics());
                ui.add_space(10.0);
                ui.label(tr().unofficial);
                ui.label(tr().made_by_claude);
            });
            ui.add_space(14.0);
            egui::Grid::new("details")
                .spacing([20.0, 6.0])
                .show(ui, |ui| {
                    ui.weak("GitHub");
                    let address = REPOSITORY.trim_start_matches("https://");
                    let readme = format!("{REPOSITORY}/blob/{REVISION}/{}", tr().readme);
                    ui.hyperlink_to(address, readme);
                    ui.end_row();
                    ui.weak(tr().license);
                    ui.label(env!("CARGO_PKG_LICENSE"));
                    ui.end_row();
                    ui.weak(tr().built_with);
                    ui.label(BUILT_WITH);
                    ui.end_row();
                });
            ui.add_space(14.0);
            ui.vertical_centered(|ui| ui.add(dialog::button(tr().close)).clicked())
                .inner
        });
        if modal.inner || modal.should_close() {
            self.open = false;
        }
    }
}

fn load_icon(ctx: &egui::Context) -> egui::TextureHandle {
    let icon = eframe::icon_data::from_png_bytes(ICON).expect("app icon");
    let size = [icon.width as usize, icon.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    // Smooth when the icon is drawn much smaller than it is.
    let options = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    ctx.load_texture("app icon", image, options)
}
