//! A button that asks for a second press.

use std::time::{Duration, Instant};

use eframe::egui;

use crate::translation::tr;

/// How long presses are ignored after the button turns into `Sure?`, so that a double-click does
/// not confirm.
const CONFIRM_DELAY: Duration = Duration::from_millis(400);

/// When the first press started waiting for the second.
#[derive(Default)]
pub struct Confirm(Option<Instant>);

impl Confirm {
    /// The first press turns the button into `Sure?`, and the second returns `true`.
    /// Clicking elsewhere or pressing a key in between brings the label back.
    ///
    /// If `needed` is `false`, one press returns `true`.
    /// `shortcut` is whether the shortcut of this button was just pressed. It counts as a press of
    /// the button.
    pub fn button(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        min_size: egui::Vec2,
        enabled: bool,
        needed: bool,
        shortcut: bool,
    ) -> bool {
        if !enabled || !needed {
            self.0 = None;
        }
        let button = match self.0 {
            Some(_) => egui::Button::new(tr().sure).fill(egui::Color32::from_rgb(160, 45, 45)),
            None => egui::Button::new(label),
        };
        let response = ui.add_enabled(enabled, button.min_size(min_size));
        if response.clicked() || (enabled && shortcut) {
            match self.0 {
                _ if !needed => return true,
                Some(since) if since.elapsed() >= CONFIRM_DELAY => {
                    self.0 = None;
                    return true;
                }
                Some(_) => {}
                None => self.0 = Some(Instant::now()),
            }
        } else if self.0.is_some()
            && ui.input(pressed_anything)
            && !response.is_pointer_button_down_on()
        {
            self.0 = None;
            ui.ctx().request_repaint();
        }
        false
    }
}

fn pressed_anything(input: &egui::InputState) -> bool {
    input.pointer.any_pressed()
        || input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    pressed: true,
                    repeat: false,
                    ..
                } | egui::Event::Text(_)
                    | egui::Event::Ime(_)
                    | egui::Event::Paste(_)
            )
        })
}
