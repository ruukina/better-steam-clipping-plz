//! The title bar drawn by the app, and resizing in place of the system's window border.

use eframe::egui::{self, ResizeDirection, ViewportCommand};

/// Height of the title bar in a normal window.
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
/// Full screen is zoomed a lot, and needs no room for moving or resizing the window.
const FULLSCREEN: Size = Size {
    height: 14.0,
    button_width: 28.0,
    text: 10.0,
    icon: 7.0,
};

/// Lighter than the list below and different from the black of the video, so that the edge of the
/// bar is visible.
const FILL: egui::Color32 = egui::Color32::from_gray(45);
/// Width of the window edge that can be dragged to resize.
const EDGE: f32 = 5.0;
/// Width of the corners, which resize in two directions.
const CORNER: f32 = 14.0;

const CLOSE_HOVER: egui::Color32 = egui::Color32::from_rgb(196, 43, 28);

#[derive(Clone, Copy)]
enum Button {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Draws the title bar at the top. It is on the topmost layer, to stay usable while the save dialog
/// is open.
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
                    // Keep the edge of the window visible on a dark background.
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

/// Starts resizing when the edge of the window is pressed. The press is removed from the input, so
/// that a button there is not pressed too.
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

/// Shows the resize cursor at the edge of the window. Call this after everything else has set the
/// cursor.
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

/// The direction to resize in at `pos`. `None` if it is not at the edge.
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
