//! 한 번 더 눌러 확인받는 버튼.

use std::time::{Duration, Instant};

use eframe::egui;

/// `Sure?`로 바뀐 뒤 누름을 무시하는 시간. 더블클릭으로 바로 실행되지 않게 한다.
const CONFIRM_DELAY: Duration = Duration::from_millis(400);

/// 한 번 눌러 확인을 기다리기 시작한 때.
#[derive(Default)]
pub struct Confirm(Option<Instant>);

impl Confirm {
    /// 한 번 누르면 `Sure?`로 바뀌고, 다시 누르면 `true`를 돌려준다.
    /// 그사이에 다른 곳이나 키를 누르면 원래 글자로 돌아간다.
    ///
    /// `needed`가 `false`이면 한 번만 눌러도 `true`를 돌려준다.
    /// `shortcut`은 이번에 이 버튼의 단축키를 눌렀는지이고, 버튼을 누른 것과 똑같이 다룬다.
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
            Some(_) => egui::Button::new("Sure?").fill(egui::Color32::from_rgb(160, 45, 45)),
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
