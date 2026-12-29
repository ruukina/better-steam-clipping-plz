//! 앱이 직접 그리는 제목 표시줄과, 운영체제의 테두리를 대신하는 크기 조절.

use eframe::egui::{self, ResizeDirection, ViewportCommand};

/// 일반 창에서 제목 표시줄의 높이.
pub const HEIGHT: f32 = WINDOW.height;

struct Size {
    height: f32,
    button_width: f32,
    text: f32,
    icon: f32,
}

const WINDOW: Size = Size {
    height: 28.0,
    button_width: 40.0,
    text: 13.0,
    icon: 10.0,
};
/// 전체 화면은 크게 확대되고, 창을 옮기거나 크기를 조절할 자리도 필요 없다.
const FULLSCREEN: Size = Size {
    height: 14.0,
    button_width: 28.0,
    text: 10.0,
    icon: 7.0,
};

/// 아래에 있는 목록보다 밝고 영상의 검은색과도 달라, 어디까지가 표시줄인지 보인다.
const FILL: egui::Color32 = egui::Color32::from_gray(45);
/// 창 가장자리에서 크기를 조절할 수 있는 폭.
const EDGE: f32 = 5.0;
/// 두 방향으로 함께 조절되는 모서리의 폭.
const CORNER: f32 = 14.0;

const CLOSE_HOVER: egui::Color32 = egui::Color32::from_rgb(196, 43, 28);

#[derive(Clone, Copy)]
enum Button {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// 맨 위에 제목 표시줄을 그린다. 저장 창이 떠 있어도 쓸 수 있도록 가장 위의 층에 둔다.
pub fn show(ui: &mut egui::Ui) {
    let state = ui.input(|input| input.viewport().clone());
    let maximized = state.maximized == Some(true);
    let fullscreen = state.fullscreen == Some(true);
    let size = if fullscreen { FULLSCREEN } else { WINDOW };

    egui::Panel::top("title bar")
        .exact_size(size.height)
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .show(ui, |_| {});

    let ctx = ui.ctx();
    let window = ctx.viewport_rect();
    let bar = egui::Rect::from_min_size(window.min, egui::vec2(window.width(), size.height));

    egui::Area::new(egui::Id::unique("title bar"))
        .order(egui::Order::Tooltip)
        .fixed_pos(bar.min)
        .constrain(false)
        .show(ctx, |ui| {
            let response = ui.allocate_rect(bar, egui::Sense::click_and_drag());
            let visuals = ui.visuals().clone();
            let color = if state.focused == Some(false) {
                visuals.weak_text_color()
            } else {
                visuals.strong_text_color()
            };
            let painter = ui.painter();
            painter.rect_filled(bar, 0.0, FILL);
            painter.text(
                bar.center(),
                egui::Align2::CENTER_CENTER,
                crate::NAME,
                egui::FontId::proportional(size.text),
                color,
            );

            let buttons: &[Button] = if fullscreen {
                &[Button::Close]
            } else if maximized {
                &[Button::Close, Button::Restore, Button::Minimize]
            } else {
                &[Button::Close, Button::Maximize, Button::Minimize]
            };
            for (index, button) in buttons.iter().enumerate() {
                let right = bar.right() - size.button_width * index as f32;
                let rect = egui::Rect::from_min_max(
                    egui::pos2(right - size.button_width, bar.top()),
                    egui::pos2(right, bar.bottom()),
                );
                if show_button(ui, rect, *button, size.icon, color) {
                    ui.send_viewport_cmd(match button {
                        Button::Minimize => ViewportCommand::Minimized(true),
                        Button::Maximize => ViewportCommand::Maximized(true),
                        Button::Restore => ViewportCommand::Maximized(false),
                        Button::Close => ViewportCommand::Close,
                    });
                }
            }

            if !fullscreen {
                if response.double_clicked() {
                    ui.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                } else if response.drag_started_by(egui::PointerButton::Primary) {
                    ui.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if !maximized {
                    // 배경이 어두워도 창의 경계가 보이게 한다.
                    ui.painter().with_clip_rect(window).rect_stroke(
                        window,
                        0.0,
                        visuals.widgets.noninteractive.bg_stroke,
                        egui::StrokeKind::Inside,
                    );
                }
            }
        });
}

fn show_button(
    ui: &egui::Ui,
    rect: egui::Rect,
    button: Button,
    icon: f32,
    color: egui::Color32,
) -> bool {
    let id = ui.scope_id().with(button as u8);
    let response = ui.interact(rect, id, egui::Sense::click());
    let painter = ui.painter();
    let mut color = color;
    if response.hovered() {
        let fill = match button {
            Button::Close => {
                color = egui::Color32::WHITE;
                CLOSE_HOVER
            }
            _ => ui.visuals().widgets.hovered.bg_fill,
        };
        painter.rect_filled(rect, 0.0, fill);
    }

    let stroke = egui::Stroke::new(1.2, color);
    let icon = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(icon));
    match button {
        Button::Minimize => {
            painter.line_segment([icon.left_center(), icon.right_center()], stroke);
        }
        Button::Maximize => {
            painter.rect_stroke(icon, 1.0, stroke, egui::StrokeKind::Inside);
        }
        Button::Restore => {
            let front = icon.with_max_x(icon.right() - 2.5);
            let front = front.with_min_y(icon.top() + 2.5);
            painter.rect_stroke(front, 1.0, stroke, egui::StrokeKind::Inside);
            painter.line(
                vec![
                    egui::pos2(icon.left() + 2.5, icon.top()),
                    icon.right_top(),
                    egui::pos2(icon.right(), icon.bottom() - 2.5),
                ],
                stroke,
            );
        }
        Button::Close => {
            painter.line_segment([icon.left_top(), icon.right_bottom()], stroke);
            painter.line_segment([icon.right_top(), icon.left_bottom()], stroke);
        }
    }
    response.clicked()
}

/// 창 가장자리를 누르면 크기 조절을 시작한다. 그 자리의 버튼이 함께 눌리지 않도록 입력에서 뺀다.
pub fn start_resize(ctx: &egui::Context, input: &mut egui::RawInput) {
    let state = input.viewport();
    if state.maximized == Some(true) || state.fullscreen == Some(true) {
        return;
    }
    let window = ctx.viewport_rect();
    input.events.retain(|event| {
        if let egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            ..
        } = event
            && let Some(direction) = edge(window, *pos)
        {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
            return false;
        }
        true
    });
}

/// 창 가장자리에서 크기 조절 커서를 보여준다. 다른 것이 커서를 정한 뒤에 부른다.
pub fn show_resize_cursor(ctx: &egui::Context) {
    let (state, pointer, down) = ctx.input(|input| {
        (
            input.viewport().clone(),
            input.pointer.latest_pos(),
            input.pointer.any_down(),
        )
    });
    if state.maximized == Some(true) || state.fullscreen == Some(true) || down {
        return;
    }
    if let Some(direction) = pointer.and_then(|pos| edge(ctx.viewport_rect(), pos)) {
        ctx.set_cursor_icon(match direction {
            ResizeDirection::North => egui::CursorIcon::ResizeNorth,
            ResizeDirection::South => egui::CursorIcon::ResizeSouth,
            ResizeDirection::East => egui::CursorIcon::ResizeEast,
            ResizeDirection::West => egui::CursorIcon::ResizeWest,
            ResizeDirection::NorthEast => egui::CursorIcon::ResizeNorthEast,
            ResizeDirection::SouthEast => egui::CursorIcon::ResizeSouthEast,
            ResizeDirection::NorthWest => egui::CursorIcon::ResizeNorthWest,
            ResizeDirection::SouthWest => egui::CursorIcon::ResizeSouthWest,
        });
    }
}

/// `pos`에서 조절할 수 있는 방향. 가장자리가 아니면 `None`.
fn edge(window: egui::Rect, pos: egui::Pos2) -> Option<ResizeDirection> {
    if !window.contains(pos) || window.shrink(EDGE).contains(pos) {
        return None;
    }
    let west = pos.x < window.left() + CORNER;
    let east = pos.x > window.right() - CORNER;
    let north = pos.y < window.top() + CORNER;
    let south = pos.y > window.bottom() - CORNER;
    Some(match (north, south, west, east) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (true, _, _, true) => ResizeDirection::NorthEast,
        (_, true, true, _) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::North,
        (_, true, ..) => ResizeDirection::South,
        (_, _, true, _) => ResizeDirection::West,
        _ => ResizeDirection::East,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn finds_the_edge_under_the_pointer() {
        let window = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        assert_eq!(edge(window, pos2(400.0, 300.0)), None);
        assert_eq!(edge(window, pos2(10.0, 10.0)), None);
        assert_eq!(edge(window, pos2(400.0, -1.0)), None);
        assert_eq!(edge(window, pos2(400.0, 2.0)), Some(ResizeDirection::North));
        assert_eq!(
            edge(window, pos2(400.0, 599.0)),
            Some(ResizeDirection::South)
        );
        assert_eq!(edge(window, pos2(1.0, 300.0)), Some(ResizeDirection::West));
        assert_eq!(
            edge(window, pos2(799.0, 300.0)),
            Some(ResizeDirection::East)
        );
        assert_eq!(
            edge(window, pos2(790.0, 2.0)),
            Some(ResizeDirection::NorthEast)
        );
        assert_eq!(
            edge(window, pos2(1.0, 590.0)),
            Some(ResizeDirection::SouthWest)
        );
    }
}
