//! The bar that shows the markers and clips and moves them with the mouse. It also shows Steam
//! markers.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

use crate::steam::markers::SteamMarker;
use crate::video::editor::{Editor, Marker};
use crate::video::timeline::Timeline;

const BAR_HEIGHT: f32 = 22.0;
const HANDLE: egui::Vec2 = egui::vec2(16.0, 16.0);
/// Empty width at both ends, so that the handles are not cut off.
const MARGIN: f32 = 20.0;
/// Size and side margin of the clip numbers in the bands.
const NUMBER_SIZE: f32 = 12.0;
const NUMBER_MARGIN: f32 = 5.0;
/// A dragged marker counts as placed on a marker it can stick to when it is this close. One pixel
/// of the bar is several frames, so it is hard to hit exactly the same frame.
const TOUCH_DISTANCE: f32 = 1.0;
/// How far the pointer must move to pull a stuck marker away.
const RELEASE_DISTANCE: f32 = 8.0;

/// How far Steam markers reach above and below the bar. Both ends stay visible under other markers.
const STEAM_MARKER_OVERHANG: f32 = 4.0;
/// Clicking this close to a Steam marker counts as clicking the marker.
const STEAM_MARKER_REACH: f32 = 4.0;

pub enum Action {
    Focus(Marker),
    Move(Marker, usize),
    SelectClip(usize),
}

/// The marker being held.
pub struct Drag {
    marker: Marker,
    /// Distance between the pressed point and the marker, so that the marker does not jump when
    /// grabbed at the edge of its handle.
    grip: f32,
    pointer_x: f32,
    /// Frame of the other marker that the dragged marker is stuck to.
    stuck_to: Option<usize>,
}

impl Drag {
    /// Catches the dragged marker when it is placed on one of `stops`, and holds it until it is far
    /// enough away.
    ///
    /// `stops` are the frames and horizontal positions of the markers it can stick to. Returns the
    /// frame to stay at.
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

    /// The nearest Steam marker that can be clicked from the horizontal position `x`.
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

    /// The start and end handles are above the bar and face away from each other, and the playhead
    /// handle is below the bar. They do not overlap even when all three markers are on one frame.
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

/// An empty bar that takes up the same space before a video is open.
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
            // Also stick to a Steam marker slightly away from the pressed point.
            let marker = layout.steam_marker_at(timeline, steam_markers, pointer.x);
            drag.stuck_to = marker.map(|marker| marker.frame);
        }
        let x = pointer.x - drag.grip;
        // The playhead keeps moving during playback, so move it only when the pointer has moved.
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

/// Shows the kind and name of a Steam marker above the bar.
fn name_steam_marker(ui: &egui::Ui, layout: &Layout, timeline: &Timeline, marker: &SteamMarker) {
    let line = Rect::from_x_y_ranges(
        egui::Rangef::point(layout.x(timeline, marker.frame)),
        layout.bar.y_range().expand(HANDLE.y),
    );
    let id = ui.scope_id().with("steam marker");
    let mut tooltip = egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, line);
    // Even without room to center it, only move it along the top, so that it does not cover the
    // buttons.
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

/// The markers that `marker` can stick to when dragged.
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
        // Leave out the number if the band is too narrow for it.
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
        // Coming close is not enough to stick.
        assert_eq!(drag.stick(95.0, &stops), None);
        assert_eq!(drag.stick(98.0, &stops), None);
        // It sticks when it reaches the marker, and small movements do not pull it away.
        assert_eq!(drag.stick(100.5, &stops), Some(10));
        assert_eq!(drag.stick(107.0, &stops), Some(10));
        assert_eq!(drag.stick(93.0, &stops), Some(10));
        // It comes off after moving far enough, and is not pulled back when it returns close.
        assert_eq!(drag.stick(109.0, &stops), None);
        assert_eq!(drag.stick(103.0, &stops), None);
        assert_eq!(drag.stick(300.0, &stops), Some(50));
    }
}
