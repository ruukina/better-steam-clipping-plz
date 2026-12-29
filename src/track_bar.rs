//! 마커와 클립을 보여주고 마우스로 옮기는 막대. Steam 마커도 함께 보여준다.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

use crate::editor::{Editor, Marker};
use crate::steam_markers::SteamMarker;
use crate::timeline::Timeline;

const BAR_HEIGHT: f32 = 22.0;
const HANDLE: egui::Vec2 = egui::vec2(16.0, 16.0);
/// 양 끝의 손잡이가 잘리지 않도록 비워 두는 너비.
const MARGIN: f32 = 20.0;
/// 띠 안에 적는 클립 번호의 글자 크기와 좌우 여백.
const NUMBER_SIZE: f32 = 12.0;
const NUMBER_MARGIN: f32 = 5.0;
/// 끌던 마커가 붙을 수 있는 마커와 이만큼 가까우면 그 위에 놓인 것으로 본다.
/// 막대에서는 1픽셀이 여러 프레임이라 마커와 똑같은 프레임을 짚기 어렵다.
const TOUCH_DISTANCE: f32 = 1.0;
/// 붙은 마커를 떼어내려면 포인터를 이만큼 움직여야 한다.
const RELEASE_DISTANCE: f32 = 8.0;

/// Steam 마커가 막대의 위아래로 넘어가는 길이. 다른 마커와 겹쳐도 양 끝이 보인다.
const STEAM_MARKER_OVERHANG: f32 = 4.0;
/// Steam 마커와 이만큼 가까운 곳을 누르면 마커를 누른 것으로 본다.
const STEAM_MARKER_REACH: f32 = 4.0;

pub enum Action {
    Focus(Marker),
    Move(Marker, usize),
    SelectClip(usize),
}

/// 누르고 있는 마커.
pub struct Drag {
    marker: Marker,
    /// 누른 지점과 마커 사이의 거리. 손잡이의 가장자리를 잡아도 마커가 튀지 않게 한다.
    grip: f32,
    pointer_x: f32,
    /// 끌던 마커가 붙어 있는 다른 마커의 프레임.
    stuck_to: Option<usize>,
}

impl Drag {
    /// 끌던 마커가 `stops`에 놓이면 붙잡고, 충분히 멀어질 때까지 놓지 않는다.
    ///
    /// `stops`는 붙을 수 있는 마커의 프레임과 가로 위치다. 붙어 있을 프레임을 돌려준다.
    fn stick(&mut self, x: f32, stops: &[(usize, f32)]) -> Option<usize> {
        let near = |distance: f32| move |(_, stop): &&(usize, f32)| (x - stop).abs() <= distance;
        let held = stops
            .iter()
            .filter(|(frame, _)| self.stuck_to == Some(*frame))
            .find(near(RELEASE_DISTANCE));
        let touched = stops.iter().find(near(TOUCH_DISTANCE));
        self.stuck_to = held.or(touched).map(|(frame, _)| *frame);
        self.stuck_to
    }
}

struct Layout {
    bar: Rect,
    first: f64,
    seconds: f64,
}

impl Layout {
    fn x(&self, timeline: &Timeline, frame: usize) -> f32 {
        let ratio = if self.seconds > 0.0 {
            timeline.elapsed(frame) / self.seconds
        } else {
            0.0
        };
        self.bar.left() + self.bar.width() * ratio as f32
    }

    fn frame(&self, timeline: &Timeline, x: f32) -> usize {
        let ratio = ((x - self.bar.left()) / self.bar.width()).clamp(0.0, 1.0);
        timeline.nearest(self.first + f64::from(ratio) * self.seconds)
    }

    /// 가로 위치 `x`에서 누를 수 있는 가장 가까운 Steam 마커.
    fn steam_marker_at<'a>(
        &self,
        timeline: &Timeline,
        markers: &'a [SteamMarker],
        x: f32,
    ) -> Option<&'a SteamMarker> {
        let distance = |marker: &SteamMarker| (self.x(timeline, marker.frame) - x).abs();
        markers
            .iter()
            .filter(|marker| distance(marker) <= STEAM_MARKER_REACH)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    /// 시작과 끝 손잡이는 막대 위에서 서로 바깥쪽을 향하고, 현재 위치 손잡이는 막대 아래에 있다.
    /// 세 마커가 한 프레임에 모여도 손잡이는 겹치지 않는다.
    fn handle(&self, marker: Marker, x: f32) -> Rect {
        let (top, bottom) = (self.bar.top() - HANDLE.y, self.bar.bottom());
        let min = match marker {
            Marker::Start => egui::pos2(x - HANDLE.x, top),
            Marker::End => egui::pos2(x, top),
            Marker::Playhead => egui::pos2(x - HANDLE.x / 2.0, bottom),
        };
        Rect::from_min_size(min, HANDLE)
    }
}

/// 영상을 열기 전에 같은 크기로 자리를 차지하는 빈 막대.
pub fn show_empty(ui: &mut egui::Ui) {
    let size = egui::vec2(ui.available_width(), BAR_HEIGHT + HANDLE.y * 2.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let bar = rect.shrink2(egui::vec2(MARGIN, HANDLE.y));
    ui.painter().rect_filled(bar, 3.0, Color32::from_gray(38));
}

pub fn show(
    ui: &mut egui::Ui,
    timeline: &Timeline,
    editor: &Editor,
    steam_markers: &[SteamMarker],
    drag: &mut Option<Drag>,
) -> Option<Action> {
    let size = egui::vec2(ui.available_width(), BAR_HEIGHT + HANDLE.y * 2.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let layout = Layout {
        bar: rect.shrink2(egui::vec2(MARGIN, HANDLE.y)),
        first: timeline.time(0),
        seconds: timeline.elapsed(timeline.last()),
    };

    let mut action = None;
    if response.is_pointer_button_down_on()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let pressed_handle = match drag {
            Some(_) => None,
            None => handle_at(&layout, timeline, editor, pointer),
        };
        let first_press = drag.is_none();
        let drag = drag.get_or_insert_with(|| {
            let (marker, grip) = pressed_handle.unwrap_or((Marker::Playhead, 0.0));
            Drag {
                marker,
                grip,
                pointer_x: pointer.x,
                stuck_to: None,
            }
        });
        if first_press && pressed_handle.is_none() {
            // 누른 자리와 조금 떨어진 Steam 마커에도 붙여 둔다.
            let marker = layout.steam_marker_at(timeline, steam_markers, pointer.x);
            drag.stuck_to = marker.map(|marker| marker.frame);
        }
        let x = pointer.x - drag.grip;
        // 재생 중에는 현재 위치가 계속 움직이므로 포인터가 움직였을 때만 옮긴다.
        let moved = drag.pointer_x != pointer.x;
        drag.pointer_x = pointer.x;
        if first_press || moved {
            let stops: Vec<(usize, f32)> = sticks_to(drag.marker)
                .iter()
                .filter_map(|marker| editor.frame(*marker))
                .chain(steam_markers.iter().map(|marker| marker.frame))
                .map(|frame| (frame, layout.x(timeline, frame)))
                .collect();
            let stuck = drag.stick(x, &stops);
            action = Some(if pressed_handle.is_some() {
                Action::Focus(drag.marker)
            } else {
                let frame = stuck.unwrap_or_else(|| layout.frame(timeline, x));
                Action::Move(drag.marker, frame)
            });
        }
    } else {
        *drag = None;
        if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
            && layout.bar.y_range().contains(pointer.y)
            && let marker = layout.steam_marker_at(timeline, steam_markers, pointer.x)
            && let frame = marker.map(|marker| marker.frame)
            && let frame = frame.unwrap_or_else(|| layout.frame(timeline, pointer.x))
            && let Some(index) = editor.clip_at(frame)
            && editor.selected() != Some(index)
        {
            action = Some(Action::SelectClip(index));
        }
    }

    let hovered = match drag {
        Some(drag) => Some(drag.marker),
        None => response
            .hover_pos()
            .and_then(|pointer| handle_at(&layout, timeline, editor, pointer))
            .map(|(marker, _)| marker),
    };
    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    paint(ui, &layout, timeline, editor, steam_markers, hovered);
    if hovered.is_none()
        && let Some(pointer) = response.hover_pos()
        && let reach = layout.bar.y_range().expand(STEAM_MARKER_OVERHANG)
        && reach.contains(pointer.y)
        && let Some(marker) = layout.steam_marker_at(timeline, steam_markers, pointer.x)
    {
        name_steam_marker(ui, &layout, timeline, marker);
    }
    action
}

/// Steam 마커의 종류와 이름을 막대 위쪽에 띄운다.
fn name_steam_marker(ui: &egui::Ui, layout: &Layout, timeline: &Timeline, marker: &SteamMarker) {
    let line = Rect::from_x_y_ranges(
        egui::Rangef::point(layout.x(timeline, marker.frame)),
        layout.bar.y_range().expand(HANDLE.y),
    );
    let id = ui.scope_id().with("steam marker");
    let mut tooltip = egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, line);
    // 가운데에 맞출 자리가 없어도 버튼을 가리지 않도록 위쪽에서만 옮긴다.
    tooltip.popup = tooltip
        .popup
        .align(egui::RectAlign::TOP)
        .align_alternatives(&[egui::RectAlign::TOP_END, egui::RectAlign::TOP_START]);
    tooltip.show(|ui| {
        let kind = marker.kind.label();
        match &marker.name {
            Some(name) => {
                ui.add(egui::Label::new(egui::RichText::new(kind).weak()).extend());
                ui.add(egui::Label::new(egui::RichText::new(name).strong()).extend());
            }
            None => {
                ui.add(egui::Label::new(kind).extend());
            }
        }
    });
}

/// `marker`를 끌 때 붙을 수 있는 마커.
fn sticks_to(marker: Marker) -> &'static [Marker] {
    match marker {
        Marker::Playhead => &[Marker::Start, Marker::End],
        Marker::Start | Marker::End => &[Marker::Playhead],
    }
}

fn handle_at(
    layout: &Layout,
    timeline: &Timeline,
    editor: &Editor,
    pointer: Pos2,
) -> Option<(Marker, f32)> {
    [Marker::Start, Marker::End, Marker::Playhead]
        .into_iter()
        .find_map(|marker| {
            let x = layout.x(timeline, editor.frame(marker)?);
            layout
                .handle(marker, x)
                .contains(pointer)
                .then_some((marker, pointer.x - x))
        })
}

fn paint(
    ui: &egui::Ui,
    layout: &Layout,
    timeline: &Timeline,
    editor: &Editor,
    steam_markers: &[SteamMarker],
    hovered: Option<Marker>,
) {
    let painter = ui.painter();
    let bar = layout.bar;
    painter.rect_filled(bar, 3.0, Color32::from_gray(50));

    let band = |index: usize, color, number_color| {
        let clip = editor.clips()[index];
        let left = layout.x(timeline, clip.start);
        let right = layout.x(timeline, clip.end).max(left + 2.0);
        let band = Rect::from_x_y_ranges(left..=right, bar.y_range());
        painter.rect_filled(band, 0.0, color);
        let number = painter.layout_no_wrap(
            (index + 1).to_string(),
            egui::FontId::proportional(NUMBER_SIZE),
            number_color,
        );
        // 띠가 좁아 다 들어가지 않으면 숫자를 생략한다.
        if band.width() >= number.size().x + NUMBER_MARGIN * 2.0 {
            let y = band.center().y - number.size().y / 2.0;
            painter.galley(
                egui::pos2(band.left() + NUMBER_MARGIN, y),
                number,
                number_color,
            );
        }
    };
    for index in 0..editor.clips().len() {
        if editor.selected() != Some(index) {
            band(
                index,
                Color32::from_rgb(58, 82, 104),
                Color32::from_gray(190),
            );
        }
    }
    if let Some(index) = editor.selected() {
        band(index, Color32::from_rgb(88, 140, 186), Color32::WHITE);
    }

    for marker in steam_markers {
        let x = layout.x(timeline, marker.frame);
        let line = bar.y_range().expand(STEAM_MARKER_OVERHANG);
        painter.vline(x, line, Stroke::new(2.0, Color32::WHITE));
    }

    for marker in [Marker::Start, Marker::End, Marker::Playhead] {
        let Some(frame) = editor.frame(marker) else {
            continue;
        };
        let x = layout.x(timeline, frame);
        let focused = editor.focus() == marker;
        let color = color(marker);
        let color = if focused || hovered == Some(marker) {
            color
        } else {
            color.gamma_multiply(0.55)
        };
        painter.vline(x, bar.y_range(), Stroke::new(2.0, color));

        let handle = layout.handle(marker, x).shrink(1.0);
        let points = match marker {
            Marker::Start => vec![
                handle.left_top(),
                handle.right_top(),
                handle.right_bottom(),
                egui::pos2(handle.left(), handle.center().y),
            ],
            Marker::End => vec![
                handle.left_top(),
                handle.right_top(),
                egui::pos2(handle.right(), handle.center().y),
                handle.left_bottom(),
            ],
            Marker::Playhead => vec![
                handle.center_top(),
                egui::pos2(handle.right(), handle.center().y),
                handle.right_bottom(),
                handle.left_bottom(),
                egui::pos2(handle.left(), handle.center().y),
            ],
        };
        let outline = if focused {
            Stroke::new(2.0, Color32::WHITE)
        } else {
            Stroke::NONE
        };
        painter.add(egui::Shape::convex_polygon(points, color, outline));
    }
}

pub fn color(marker: Marker) -> Color32 {
    match marker {
        Marker::Playhead => Color32::from_rgb(255, 170, 40),
        Marker::Start => Color32::from_rgb(80, 210, 110),
        Marker::End => Color32::from_rgb(240, 90, 90),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_resist_only_after_touching_another() {
        let stops = [(10, 100.0), (50, 300.0)];
        let mut drag = Drag {
            marker: Marker::Playhead,
            grip: 0.0,
            pointer_x: 0.0,
            stuck_to: None,
        };
        // 가까이 가기만 해서는 붙지 않는다.
        assert_eq!(drag.stick(95.0, &stops), None);
        assert_eq!(drag.stick(98.0, &stops), None);
        // 마커에 닿으면 붙고, 조금 움직여서는 떨어지지 않는다.
        assert_eq!(drag.stick(100.5, &stops), Some(10));
        assert_eq!(drag.stick(107.0, &stops), Some(10));
        assert_eq!(drag.stick(93.0, &stops), Some(10));
        // 충분히 움직이면 떨어지고, 가까이 돌아와도 다시 끌려가지 않는다.
        assert_eq!(drag.stick(109.0, &stops), None);
        assert_eq!(drag.stick(103.0, &stops), None);
        assert_eq!(drag.stick(300.0, &stops), Some(50));
    }
}
