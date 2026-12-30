//! The menu at the left end of the title bar.

use eframe::egui;
use eframe::egui::containers::menu::SubMenuButton;

use crate::registration::{Action, Place};
use crate::translation::{self, tr};
use crate::ui::title_bar;

/// What the user chose in the menu.
pub enum Choice {
    /// Choose another folder of recordings and open it.
    OpenFolder,
    /// Go back to the recordings of the account.
    LeaveFolder,
    Register(Action, Place),
    /// The code of a language. `None` follows Steam.
    Language(Option<&'static str>),
    About,
}

/// What the menu needs to know about the app.
pub struct State<'a> {
    pub can_open_folder: bool,
    pub in_folder: bool,
    pub can_register: bool,
    /// The code of the chosen language.
    pub language: Option<&'a str>,
}

/// Draws the menu button and the menu.
pub fn show(ui: &mut egui::Ui, state: &State) -> Option<Choice> {
    let mut choice = None;
    let button = title_bar::menu_button(ui);
    egui::Popup::menu(&button).show(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        ui.add_enabled_ui(state.can_open_folder, |ui| {
            if ui.button(tr().open_folder).clicked() {
                choice = Some(Choice::OpenFolder);
            }
        });
        if state.in_folder && ui.button(tr().leave_folder).clicked() {
            choice = Some(Choice::LeaveFolder);
        }
        ui.separator();

        ui.add_enabled_ui(state.can_register, |ui| {
            let places = [
                (
                    Action::Add,
                    tr().add_app,
                    tr().steam_add_hint,
                    tr().menu.add_hint,
                ),
                (
                    Action::Remove,
                    tr().remove_app,
                    tr().steam_remove_hint,
                    tr().menu.remove_hint,
                ),
            ];
            for (action, label, steam_hint, menu_hint) in places {
                SubMenuButton::new(label).ui(ui, |ui| {
                    for (place, name, hint) in [
                        (Place::SteamLibrary, tr().steam_library, steam_hint),
                        (Place::AppMenu, tr().menu.name, menu_hint),
                    ] {
                        if ui.button(name).on_hover_text(hint).clicked() {
                            choice = Some(Choice::Register(action, place));
                        }
                    }
                });
            }
        });
        ui.separator();

        SubMenuButton::new(tr().language).ui(ui, |ui| {
            let languages = translation::languages().map(|(code, name)| (Some(code), name));
            for (code, name) in std::iter::once((None, tr().automatic)).chain(languages) {
                if ui.radio(state.language == code, name).clicked() {
                    choice = Some(Choice::Language(code));
                }
            }
        });
        if ui.button(tr().about).clicked() {
            choice = Some(Choice::About);
        }
    });
    choice
}
