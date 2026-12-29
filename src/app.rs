//! 영상 목록, 재생 화면, 편집 조작부로 이루어진 화면.

use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::confirm::Confirm;
use crate::editor::{CannotAdd, Clip, Editor, MAX_CLIPS, Marker};
use crate::export::Span;
use crate::format_time;
use crate::library::{Change, Library};
use crate::player::Player;
use crate::recording::Recording;
use crate::save_dialog::{ClipRow, SaveDialog};
use crate::timeline::Timeline;
use crate::title_bar;
use crate::track_bar::{self, Action, Drag};

/// 화면이 충분히 클 때 처음 영상 영역의 너비.
const VIDEO_WIDTH: f32 = 1472.0;
const BUTTON_WIDTH: f32 = 76.0;

/// Big Picture에서 화면의 높이로 삼는 크기. 멀리서도 보이도록 Steam의 글자와 비슷하게 커진다.
const BIG_PICTURE_HEIGHT: f32 = 850.0;

/// 왼쪽 패널의 폭. 가장 좁을 때도 클립의 시각과 `Delete`가 겹치지 않는다.
const LIBRARY_WIDTH: f32 = 360.0;
const MIN_LIBRARY_WIDTH: f32 = 300.0;
/// 왼쪽 패널을 넓혀도 남겨 두는 폭. 재생 버튼 줄이 모두 들어간다.
const MIN_CONTROLS_WIDTH: f32 = 844.0;

/// `Play Clip` 테두리와 그 안의 버튼 사이의 간격.
const GROUP_MARGIN: egui::Vec2 = egui::vec2(8.0, 11.0);
const BUTTON_HEIGHT: f32 = 26.0;
/// 재생 버튼과 이동 버튼은 `Play Clip` 테두리와 높이가 같다.
const ROW_HEIGHT: f32 = BUTTON_HEIGHT + GROUP_MARGIN.y * 2.0;
const STEP_WIDTH: f32 = 40.0;

const CLIP_ROW_HEIGHT: f32 = 24.0;

/// 막대를 끌다가 이만큼 멈춰 있으면 소리를 다시 켠다.
const DRAG_REST: Duration = Duration::from_millis(150);

/// 이동 버튼을 누르고 있을 때 반복을 시작하기까지의 시간.
const REPEAT_DELAY: Duration = Duration::from_millis(300);
/// 누르고 있을 때 1초에 움직이는 횟수.
const FRAME_REPEATS_PER_SECOND: f64 = 36.0;
const LONG_REPEATS_PER_SECOND: f64 = 12.0;

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Frames(isize),
    /// 약 3초마다 있다.
    Keyframes(isize),
    Seconds(f64),
}

impl Step {
    /// 누르기 시작한 뒤 `held` 동안 반복했어야 하는 횟수.
    fn repeats(self, held: Duration) -> u32 {
        let rate = match self {
            Step::Frames(_) => FRAME_REPEATS_PER_SECOND,
            Step::Seconds(_) | Step::Keyframes(_) => LONG_REPEATS_PER_SECOND,
        };
        (held.saturating_sub(REPEAT_DELAY).as_secs_f64() * rate) as u32
    }

    fn forward(self) -> bool {
        match self {
            Step::Frames(count) | Step::Keyframes(count) => count > 0,
            Step::Seconds(seconds) => seconds > 0.0,
        }
    }
}

/// 누르고 있는 이동 버튼이나 방향키.
struct HeldStep {
    step: Step,
    since: Instant,
    repeats: u32,
}

pub struct App {
    library: Library,
    player: Player,
    /// 열려 있는 영상의 `session.mpd`.
    current: Option<PathBuf>,
    /// 이번 실행에서 연 영상들의 편집 상태.
    editors: HashMap<PathBuf, Editor>,
    drag: Option<Drag>,
    /// 막대에서 위치를 옮겨 소리를 껐다면, 마지막으로 옮긴 때.
    muted_at: Option<Instant>,
    held_step: Option<HeldStep>,
    /// 마우스로 누른 이동 버튼. 마우스가 벗어날 때까지 도움말이 탐색 막대를 가리지 않게 한다.
    clicked_step: Option<Step>,
    /// 재생 버튼을 누른 뒤 마우스가 아직 벗어나지 않았는지. 그동안 도움말을 숨긴다.
    clicked_play: bool,
    confirm_delete: Confirm,
    /// 목록을 스크롤해 마지막으로 보여준 클립.
    revealed_clip: Option<usize>,
    save_dialog: SaveDialog,
    /// 저장 창을 열 때의 클립. 저장하는 중에 영상 파일이 없어져도 그대로 보여준다.
    save_clips: Vec<ClipRow>,
    /// 처음 창 크기를 정하기 전까지 그린 횟수. 정한 뒤에는 `None`.
    layout_passes: Option<u32>,
    /// Steam의 Big Picture에서 실행했는지.
    big_picture: bool,
    /// 다음에 그릴 때 처리할 입력.
    late_events: Vec<egui::Event>,
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        split_quick_clicks(&mut input.events, &mut self.late_events);
        title_bar::start_resize(ctx, input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if !self.late_events.is_empty() {
            ui.ctx().request_repaint();
        }
        self.player.poll();
        if let Some(timeline) = self.player.timeline()
            && let Some(editor) = self.editor()
        {
            editor.set_timeline(&timeline);
        }
        self.follow_playback();
        self.unmute_after_drag(ui.ctx());
        self.toggle_with_space(ui.ctx());
        self.zoom_for_big_picture(ui.ctx());
        // 바깥을 눌러 드롭다운을 닫으면 그 클릭을 처리할 때는 이미 닫혀 있으므로 먼저 확인한다.
        let choosing = egui::Popup::is_any_open(ui.ctx());
        title_bar::show(ui);

        let max_width = ui.available_width() - MIN_CONTROLS_WIDTH;
        // 아래쪽 여백은 맨 아래에 있는 버튼 줄이 정한다.
        let margin = egui::Margin {
            bottom: 0,
            ..egui::Margin::symmetric(8, 2)
        };
        egui::Panel::left("library")
            .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(margin))
            .default_size(LIBRARY_WIDTH)
            .size_range(MIN_LIBRARY_WIDTH..=max_width.max(MIN_LIBRARY_WIDTH))
            .show(ui, |ui| {
                // 스크롤바가 나타나는 순간 넘친 폭을 패널이 기억해 점점 넓어지지 않도록,
                // 내용의 크기와 관계없이 주어진 자리만 차지한다.
                let rect = ui.available_rect_before_wrap();
                let mut content = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                self.clip_buttons(&mut content);
                self.clip_list(&mut content);
                content.add_space(6.0);
                match self.library.show(&mut content) {
                    Some(Change::Open(recording)) => self.open(&recording, content.ctx()),
                    Some(Change::Close) => self.close(),
                    None if self.library.take_loaded() && self.player.failed() => {
                        self.retry(content.ctx());
                    }
                    None => {}
                }
                ui.advance_cursor_after_rect(rect);
            });
        egui::Panel::bottom("controls").show(ui, |ui| self.controls(ui));

        self.show_save_dialog(ui.ctx(), frame);

        let video = ui.available_rect_before_wrap();
        self.fit_window(ui.ctx(), video.size());
        self.player.paint(ui, video);
        if !choosing {
            self.toggle_with_click(ui, video);
        }
        let message: &[&str] = if self.current.is_none() {
            &["Select a video."]
        } else if self.player.failed() {
            &["Cannot play this video.", "Try Refresh."]
        } else {
            &[]
        };
        let first = video.center().y - 14.0 * message.len().saturating_sub(1) as f32;
        for (index, line) in message.iter().enumerate() {
            ui.painter().text(
                egui::pos2(video.center().x, first + 28.0 * index as f32),
                egui::Align2::CENTER_CENTER,
                line,
                egui::FontId::proportional(18.0),
                egui::Color32::GRAY,
            );
        }
        title_bar::show_resize_cursor(ui.ctx());
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.save_dialog.shutdown();
        self.player.shutdown(gl);
    }
}

impl App {
    /// `folder`가 있으면 Steam에 설정된 폴더에서 찾지 않고 그 폴더의 영상을 보여준다.
    /// `big_picture`이면 창이 전체 화면으로 열려 있다.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        folder: Option<PathBuf>,
        big_picture: bool,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.all_styles_mut(|style| {
            style.spacing.scroll = egui::style::ScrollStyle::solid();
            style.interaction.selectable_labels = false;
        });
        Ok(Self {
            library: Library::new(&cc.egui_ctx, folder),
            player: Player::new(cc)?,
            current: None,
            editors: HashMap::new(),
            drag: None,
            muted_at: None,
            held_step: None,
            clicked_step: None,
            clicked_play: false,
            confirm_delete: Confirm::default(),
            revealed_clip: None,
            save_dialog: SaveDialog::new(&cc.egui_ctx),
            save_clips: Vec::new(),
            layout_passes: (!big_picture).then_some(0),
            big_picture,
            late_events: Vec::new(),
        })
    }

    /// 재생하지 못한 영상이 새로 읽은 목록에 있으면 다시 열고, 없으면 닫는다.
    fn retry(&mut self, ctx: &egui::Context) {
        let current = self.current.as_deref();
        match current.and_then(|manifest| self.library.find(manifest).cloned()) {
            Some(recording) => self.open(&recording, ctx),
            None => self.close(),
        }
    }

    /// 아무 영상도 고르지 않은 상태로 돌아간다. 만들어 둔 클립은 남아 있다.
    fn close(&mut self) {
        self.library.deselect();
        self.player.close();
        self.current = None;
        self.drag = None;
        self.held_step = None;
        self.revealed_clip = None;
    }

    fn open(&mut self, recording: &Recording, ctx: &egui::Context) {
        self.save_dialog.set_recording(recording);
        let manifest = recording.manifest.clone();
        let steam = self.library.steam_dir();
        self.player.open(&manifest, steam, ctx);
        self.editors
            .entry(manifest.clone())
            .or_default()
            .set_focus(Marker::Playhead);
        self.current = Some(manifest);
        self.drag = None;
        self.held_step = None;
        self.revealed_clip = None;
    }

    fn editor(&mut self) -> Option<&mut Editor> {
        self.editors.get_mut(self.current.as_ref()?)
    }

    /// 현재 위치 마커가 포커스를 갖고 있으면 재생 위치를 따라가게 한다.
    fn follow_playback(&mut self) {
        let position = self.player.position();
        if let Some(timeline) = self.player.timeline()
            && let Some(editor) = self.editor()
            && editor.focus() == Marker::Playhead
        {
            editor.move_marker(Marker::Playhead, timeline.nearest(position), &timeline);
        }
    }

    /// 막대에서 마우스를 놓거나 멈추고, 그 위치의 장면이 나오면 소리를 다시 켠다.
    fn unmute_after_drag(&mut self, ctx: &egui::Context) {
        let Some(moved_at) = self.muted_at else {
            return;
        };
        let moving = self.drag.is_some() && moved_at.elapsed() < DRAG_REST;
        if moving || self.player.seeking() {
            ctx.request_repaint_after(DRAG_REST);
        } else {
            self.player.mute(false);
            self.muted_at = None;
        }
    }

    /// 포커스된 마커의 프레임을 영상으로 보여준다.
    fn show_focused(&mut self, timeline: &Timeline) {
        if let Some(editor) = self.editor() {
            let time = timeline.time(editor.focused_frame());
            self.player.seek(time);
        }
    }

    /// 클립을 저장하고 만드는 버튼. 클립 목록의 크기와 관계없이 항상 맨 아래에 있다.
    fn clip_buttons(&mut self, ui: &mut egui::Ui) {
        let timeline = self.player.timeline();
        let editor = self.editor().filter(|_| timeline.is_some());
        let clip_count = editor.as_ref().map_or(0, |editor| editor.clips().len());
        // 영상을 열기 전에는 이유 없이 꺼 둔다.
        let blocked = match (editor, &timeline) {
            (Some(editor), Some(timeline)) => {
                editor.new_clip(timeline).err().map(|reason| match reason {
                    CannotAdd::Full => format!("Up to {MAX_CLIPS} clips."),
                    CannotAdd::SameClip => "Same clip already exists.".to_owned(),
                })
            }
            _ => Some(String::new()),
        };

        let mut save = clip_count > 0 && self.shortcut(ui.ctx(), egui::Key::S);
        let mut add = blocked.is_none() && self.shortcut(ui.ctx(), egui::Key::A);
        egui::Panel::bottom("clip buttons")
            .resizable(false)
            .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
                    let button = |text| egui::Button::new(text).min_size(egui::vec2(width, 32.0));
                    save |= ui
                        .add_enabled(clip_count > 0, button("Save Clips (S)"))
                        .clicked();
                    let mut response = ui.add_enabled(blocked.is_none(), button("Add Clip (A)"));
                    if let Some(reason) = blocked.as_ref().filter(|reason| !reason.is_empty()) {
                        response = response.on_disabled_hover_text(reason);
                    }
                    add |= response.clicked();
                });
            });

        let Some(timeline) = timeline else {
            return;
        };
        if save {
            self.player.pause();
            if let Some(editor) = self.editor() {
                let clips = editor.clips().iter();
                self.save_clips = clips.map(|clip| clip_row(&timeline, *clip)).collect();
            }
            self.save_dialog.open(clip_count, timeline.frame_rate());
        } else if add && let Some(editor) = self.editor() {
            let watching = editor.focus() == Marker::Playhead;
            editor.add_clip(&timeline);
            self.player.pause();
            // 현재 위치를 보고 있었다면 영상이 이미 그 자리에 있다.
            if !watching {
                self.show_focused(&timeline);
            }
        }
    }

    fn show_save_dialog(&mut self, ctx: &egui::Context, window: &eframe::Frame) {
        if !self.save_dialog.is_open() {
            return;
        }
        let folder = self.library.export_dir();
        self.save_dialog.show(ctx, window, &self.save_clips, folder);
    }

    /// 영상 목록 아래에 클립을 보여준다. 클립이 없으면 자리를 차지하지 않는다.
    fn clip_list(&mut self, ui: &mut egui::Ui) {
        let Some(timeline) = self.player.timeline() else {
            return;
        };
        let delete_key = self.shortcut(ui.ctx(), egui::Key::Delete);
        let Some(editor) = self
            .current
            .as_ref()
            .and_then(|current| self.editors.get_mut(current))
        else {
            return;
        };
        if editor.clips().is_empty() {
            return;
        }

        let confirm_delete = &mut self.confirm_delete;
        let selected = editor.selected();
        let reveal = selected != self.revealed_clip;
        self.revealed_clip = selected;
        let mut picked = None;
        let mut delete = false;
        egui::Panel::bottom("clips")
            .resizable(true)
            .default_size(190.0)
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.strong("Clips");
                    ui.weak(format!("{} / {MAX_CLIPS}", editor.clips().len()));
                });
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (index, clip) in editor.clips().iter().enumerate() {
                            let [start, end, length] = clip_text(&timeline, *clip);
                            let text = format!("{}   {start} - {end}   {length}", index + 1);
                            let row = egui::Button::selectable(selected == Some(index), text)
                                .min_size(egui::vec2(ui.available_width(), CLIP_ROW_HEIGHT));
                            let row = ui.add(row);
                            if row.clicked() {
                                picked = Some(index);
                            }
                            if selected == Some(index) {
                                if reveal || delete_key {
                                    // `Delete`가 가려지지 않게 한다.
                                    row.scroll_to_me(None);
                                }
                                delete = delete_button(ui, row.rect, confirm_delete, delete_key);
                            }
                        }
                    });
            });

        if delete {
            editor.delete_selected();
        } else if let Some(index) = picked {
            editor.select(index);
            editor.set_focus(Marker::Start);
        } else {
            return;
        }
        self.player.pause();
        self.show_focused(&timeline);
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let timeline = self.player.timeline();
        ui.add_space(4.0);
        match &timeline {
            Some(timeline) => self.track_bar(ui, timeline),
            None => track_bar::show_empty(ui),
        }
        ui.add_enabled_ui(timeline.is_some(), |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), ROW_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_height(ROW_HEIGHT);
                    self.buttons(ui, timeline.as_deref());
                },
            );
        });
        // 테두리의 아래쪽 선에 걸친 `Play Clip`의 아랫부분이 들어갈 자리.
        ui.add_space(10.0);
    }

    fn track_bar(&mut self, ui: &mut egui::Ui, timeline: &Timeline) {
        let mut drag = self.drag.take();
        let steam_markers = self.player.steam_markers();
        let Some(editor) = self.editor() else {
            return;
        };
        let action = track_bar::show(ui, timeline, editor, &steam_markers, &mut drag);
        let focus = editor.focus();
        let moved = match action {
            Some(Action::Move(marker, frame)) => {
                editor.move_marker(marker, frame, timeline);
                Some(marker)
            }
            Some(Action::Focus(marker)) => {
                editor.set_focus(marker);
                // 이미 보고 있는 마커를 누르기만 했다면 재생을 방해하지 않는다.
                (marker != focus).then_some(marker)
            }
            Some(Action::SelectClip(index)) => {
                editor.select(index);
                None
            }
            None => None,
        };
        self.drag = drag;
        if let Some(marker) = moved {
            if marker != Marker::Playhead {
                self.player.pause();
            }
            // 끄는 동안에는 탐색 사이마다 소리가 토막토막 새어 나온다.
            if self.muted_at.replace(Instant::now()).is_none() {
                self.player.mute(true);
            }
            self.show_focused(timeline);
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui, timeline: Option<&Timeline>) {
        self.play_clip(ui);
        ui.add_space(8.0);

        let current = self.held_step.as_ref().map(|held| held.step);
        let mut held = held_arrow_key(ui.ctx(), current).filter(|_| !self.save_dialog.is_open());
        for (face, step, hint) in [
            (
                Face::Keyframe(Direction::Back),
                Step::Keyframes(-1),
                "Previous keyframe (Ctrl+←)",
            ),
            (
                Face::Text("-1s"),
                Step::Seconds(-1.0),
                "Back 1 second (Shift+←)",
            ),
            (
                Face::Frame(Direction::Back),
                Step::Frames(-1),
                "Previous frame (←)",
            ),
            (
                Face::Frame(Direction::Forward),
                Step::Frames(1),
                "Next frame (→)",
            ),
            (
                Face::Text("+1s"),
                Step::Seconds(1.0),
                "Forward 1 second (Shift+→)",
            ),
            (
                Face::Keyframe(Direction::Forward),
                Step::Keyframes(1),
                "Next keyframe (Ctrl+→)",
            ),
        ] {
            if step == Step::Frames(1) {
                self.play_button(ui, timeline);
            }
            // egui는 오래 누른 버튼을 클릭에서 제외하므로, 계속 누를 수 있게 드래그도 받는다.
            let sense = egui::Sense::click_and_drag();
            let button = transport_button(ui, face, STEP_WIDTH, sense, hint);
            if self.clicked_step == Some(step) && !button.hovered() {
                self.clicked_step = None;
            }
            if button.is_pointer_button_down_on() {
                self.clicked_step = Some(step);
                held = Some(step);
            }
            if self.clicked_step != Some(step) {
                button.on_hover_text(hint);
            }
        }
        self.hold_step(ui.ctx(), held, timeline);
        ui.add_space(16.0);

        if let Some(timeline) = timeline
            && let Some(editor) = self.editor()
        {
            // 어느 마커의 시각인지 글자색으로 나타낸다.
            let time = format_time(timeline.elapsed(editor.focused_frame()));
            let color = track_bar::color(editor.focus());
            ui.label(egui::RichText::new(time).monospace().color(color));
            ui.weak(format!(
                "/ {}",
                format_time(timeline.elapsed(timeline.last()))
            ));
        }
    }

    fn play_button(&mut self, ui: &mut egui::Ui, timeline: Option<&Timeline>) {
        let (face, hint) = if self.player.playing() {
            (Face::Pause, "Pause (Space)")
        } else {
            (Face::Play, "Play (Space)")
        };
        let button = transport_button(ui, face, BUTTON_WIDTH, egui::Sense::click(), hint);
        self.clicked_play &= button.hovered();
        self.clicked_play |= button.is_pointer_button_down_on();
        if button.clicked()
            && let Some(timeline) = timeline
        {
            self.toggle_playback(timeline);
        }
        if !self.clicked_play {
            button.on_hover_text(hint);
        }
    }

    /// 선택된 클립을 처음부터, 또는 포커스된 마커의 위치부터 재생하는 버튼 묶음.
    fn play_clip(&mut self, ui: &mut egui::Ui) {
        let ready = self.player.timeline().is_some();
        let target = self.editor().filter(|_| ready).and_then(|editor| {
            let clip = editor.selected_clip()?;
            Some((clip, editor.focused_frame()))
        });
        let title = match self.editor().and_then(|editor| editor.selected()) {
            Some(index) => format!("Play Clip {}", index + 1),
            None => "Play Clip".to_owned(),
        };
        let clip = target.map(|(clip, _)| clip);
        let here = target
            .filter(|(clip, frame)| (clip.start..clip.end).contains(frame))
            .map(|(_, frame)| frame);

        ui.add_space(GROUP_MARGIN.x);
        let from_start = ui.add_enabled(clip.is_some(), wide_button("From Start (C)"));
        let from_here = ui.add_enabled(here.is_some(), wide_button("From Here (V)"));
        ui.add_space(GROUP_MARGIN.x);
        let group = from_start.rect.union(from_here.rect).expand2(GROUP_MARGIN);
        paint_group(ui, group, &title, clip.is_some());

        let restart = from_start.clicked() || self.shortcut(ui.ctx(), egui::Key::C);
        let start = if restart {
            clip.map(|clip| clip.start)
        } else if from_here.clicked() || self.shortcut(ui.ctx(), egui::Key::V) {
            here
        } else {
            None
        };
        let playing = self.player.playing();
        if let (Some(clip), Some(start)) = (clip, start)
            && let Some(editor) = self.editor()
        {
            // 재생 중인 위치부터라면 이미 그 자리에 있으므로 탐색하지 않는다.
            let already_here = !restart && playing && editor.focus() == Marker::Playhead;
            editor.set_focus(Marker::Playhead);
            if already_here {
                self.player.play_on_until(clip.end);
            } else {
                self.player.play_range(start, clip.end);
            }
        }
    }

    fn toggle_with_space(&mut self, ctx: &egui::Context) {
        if self.save_dialog.is_open() {
            return;
        }
        // 위젯이 키보드 포커스를 가지면 스페이스바와 방향키를 버튼 조작으로 가로챈다.
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        if self.shortcut(ctx, egui::Key::Space)
            && let Some(timeline) = self.player.timeline()
        {
            self.toggle_playback(&timeline);
        }
    }

    /// 영상과 그 주위의 여백을 클릭하면 스페이스바를 누른 것과 같다.
    fn toggle_with_click(&mut self, ui: &egui::Ui, video: egui::Rect) {
        if self.save_dialog.is_open() || self.player.failed() {
            return;
        }
        let Some(timeline) = self.player.timeline() else {
            return;
        };
        let video = ui.interact(video, egui::Id::unique("video"), egui::Sense::click());
        if video.clicked() {
            self.toggle_playback(&timeline);
        }
    }

    /// 이번에 단축키를 눌렀는지. 저장 창에는 글자를 입력하므로, 열려 있으면 듣지 않는다.
    fn shortcut(&self, ctx: &egui::Context, key: egui::Key) -> bool {
        !self.save_dialog.is_open()
            && ctx.input(|input| input.events.iter().any(|event| is_shortcut(event, key)))
    }

    /// 포커스된 마커의 위치에서 재생하고, 포커스는 현재 위치로 옮긴다.
    ///
    /// 끝까지 재생한 뒤에는 처음부터 다시 재생한다.
    fn toggle_playback(&mut self, timeline: &Timeline) {
        if self.player.playing() {
            self.player.pause();
            return;
        }
        let at_end = self.player.at_end();
        let Some(editor) = self.editor() else {
            return;
        };
        // 마지막 프레임 뒤에는 소리만 남아 있을 수 있다.
        let at_end = at_end || editor.focused_frame() == timeline.last();
        let frame = if at_end { 0 } else { editor.focused_frame() };
        editor.move_marker(Marker::Playhead, frame, timeline);
        self.show_focused(timeline);
        self.player.play();
    }

    /// 누르는 순간 한 번 움직이고, 계속 누르고 있으면 정해진 속도로 반복한다.
    ///
    /// 탐색이 그 속도를 따라오지 못하면 화면은 중간 프레임을 건너뛰고 가장 최근 위치를 보여준다.
    fn hold_step(&mut self, ctx: &egui::Context, held: Option<Step>, timeline: Option<&Timeline>) {
        let (Some(step), Some(timeline)) = (held, timeline) else {
            self.held_step = None;
            return;
        };
        ctx.request_repaint();
        let count = match &mut self.held_step {
            Some(held) if held.step == step => {
                let repeats = step.repeats(held.since.elapsed());
                let count = repeats - held.repeats;
                held.repeats = repeats;
                count
            }
            _ => {
                self.held_step = Some(HeldStep {
                    step,
                    since: Instant::now(),
                    repeats: 0,
                });
                1
            }
        };
        let Some(editor) = self.editor() else {
            return;
        };
        if count == 0 {
            return;
        }
        let frame = editor.focused_frame();
        let target = match step {
            Step::Frames(frames) => frame.saturating_add_signed(frames * count as isize),
            Step::Keyframes(keyframes) => timeline.keyframe_from(frame, keyframes * count as isize),
            Step::Seconds(seconds) => {
                timeline.nearest(timeline.time(frame) + seconds * f64::from(count))
            }
        };
        editor.move_marker(editor.focus(), target, timeline);
        self.player.pause();
        self.show_focused(timeline);
    }

    /// Big Picture에서 창의 높이에 맞춰 확대한다. 창은 곧 전체 화면 크기가 된다.
    fn zoom_for_big_picture(&self, ctx: &egui::Context) {
        if !self.big_picture {
            return;
        }
        let height = ctx.viewport_rect().height() * ctx.pixels_per_point();
        let zoom = big_picture_scale(height) / ctx.native_pixels_per_point().unwrap_or(1.0);
        if (zoom / ctx.zoom_factor() - 1.0).abs() > 0.01 {
            ctx.set_zoom_factor(zoom);
        }
    }

    /// 처음 한 번, 영상 영역이 16:9가 되면서 화면에 들어가는 크기로 창을 맞춘다.
    fn fit_window(&mut self, ctx: &egui::Context, video: egui::Vec2) {
        let Some(passes) = &mut self.layout_passes else {
            return;
        };
        *passes += 1;
        if *passes < 3 {
            // 패널 크기가 자리 잡을 때까지 기다린다.
            ctx.request_repaint();
            return;
        }
        self.layout_passes = None;
        let monitor = ctx.input(|input| input.viewport().monitor_size);
        let panels = ctx.content_rect().size() - video;
        let size = window_size(panels, monitor);
        if (size - ctx.content_rect().size()).abs().max_elem() > 1.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
    }
}

fn clip_row(timeline: &Timeline, clip: Clip) -> ClipRow {
    ClipRow {
        text: clip_text(timeline, clip),
        span: Span {
            recording_start: timeline.file_start(),
            start: timeline.time(clip.start),
            length: timeline.length(clip.start, clip.end),
        },
    }
}

/// 목록에 보여줄 클립의 시작, 끝, 길이.
fn clip_text(timeline: &Timeline, clip: Clip) -> [String; 3] {
    [
        format_time(timeline.elapsed(clip.start)),
        format_time(timeline.elapsed(clip.end)),
        format!("{:.1}s", timeline.length(clip.start, clip.end)),
    ]
}

/// 클립 줄의 오른쪽 끝에 겹쳐 놓는 `Delete`. 확인까지 받으면 `true`를 돌려준다.
fn delete_button(
    ui: &mut egui::Ui,
    row: egui::Rect,
    confirm: &mut Confirm,
    shortcut: bool,
) -> bool {
    let area = row.shrink2(egui::vec2(3.0, 2.0));
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(layout));
    ui.spacing_mut().button_padding.y = 0.0;
    let size = egui::vec2(58.0, area.height());
    confirm.button(&mut ui, "Delete", size, true, true, shortcut)
}

/// 버튼 묶음을 둘러싼 테두리. 아래쪽 선 위에 이름을 적는다.
fn paint_group(ui: &egui::Ui, rect: egui::Rect, title: &str, enabled: bool) {
    let visuals = ui.visuals();
    let fade = if enabled { 1.0 } else { 0.6 };
    let stroke = egui::Stroke::new(1.0, egui::Color32::from_gray(90).gamma_multiply(fade));
    let painter = ui.painter();
    painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);

    let color = visuals.widgets.inactive.text_color().gamma_multiply(fade);
    let text = painter.layout_no_wrap(title.to_owned(), egui::FontId::proportional(13.0), color);
    let place = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 10.0 + text.size().x / 2.0, rect.bottom()),
        text.size(),
    );
    // 이름이 놓이는 곳의 선을 지운다.
    painter.rect_filled(place.expand2(egui::vec2(4.0, 0.0)), 0.0, visuals.panel_fill);
    painter.galley(place.min, text, color);
}

#[derive(Clone, Copy)]
enum Direction {
    Back,
    Forward,
}

/// 재생 버튼과 이동 버튼에 그리는 것.
#[derive(Clone, Copy)]
enum Face {
    Play,
    Pause,
    /// 삼각형과 막대.
    Frame(Direction),
    /// 삼각형 두 개.
    Keyframe(Direction),
    Text(&'static str),
}

/// `name`은 화면을 읽어 주는 프로그램에 알려 줄 이름이다.
fn transport_button(
    ui: &mut egui::Ui,
    face: Face,
    width: f32,
    sense: egui::Sense,
    name: &str,
) -> egui::Response {
    let text = match face {
        Face::Text(text) => text,
        _ => "",
    };
    let button = egui::Button::new(egui::RichText::new(text).size(15.0))
        .min_size(egui::vec2(width, ROW_HEIGHT))
        .sense(sense);
    let response = ui.add(button);
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let color = ui.style().interact(&response).text_color();
    paint_icon(ui.painter(), response.rect.center(), face, color);
    response
}

fn paint_icon(painter: &egui::Painter, center: egui::Pos2, face: Face, color: egui::Color32) {
    let bar = |x: f32, size: egui::Vec2| {
        let rect = egui::Rect::from_center_size(center + egui::vec2(x, 0.0), size);
        painter.rect_filled(rect, 1.0, color);
    };
    // `x`는 가운데에서 삼각형의 가운데까지의 거리. 뒤로 가는 아이콘은 좌우를 뒤집는다.
    let triangle = |x: f32, size: egui::Vec2, direction: Direction| {
        let flip = match direction {
            Direction::Back => -1.0,
            Direction::Forward => 1.0,
        };
        let half = size / 2.0;
        let mut points = vec![
            center + egui::vec2((x - half.x) * flip, -half.y),
            center + egui::vec2((x + half.x) * flip, 0.0),
            center + egui::vec2((x - half.x) * flip, half.y),
        ];
        if flip < 0.0 {
            points.reverse();
        }
        let shape = egui::Shape::convex_polygon(points, color, egui::Stroke::NONE);
        painter.add(shape);
    };
    match face {
        Face::Play => triangle(1.5, egui::vec2(18.0, 22.0), Direction::Forward),
        Face::Pause => {
            for x in [-5.0, 5.0] {
                bar(x, egui::vec2(6.0, 20.0));
            }
        }
        Face::Frame(direction) => {
            triangle(2.5, egui::vec2(10.0, 13.0), direction);
            let x = match direction {
                Direction::Back => 6.0,
                Direction::Forward => -6.0,
            };
            bar(x, egui::vec2(2.0, 13.0));
        }
        Face::Keyframe(direction) => {
            for x in [-5.0, 5.0] {
                triangle(x, egui::vec2(10.0, 13.0), direction);
            }
        }
        Face::Text(_) => {}
    }
}

fn wide_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(text).min_size(egui::vec2(BUTTON_WIDTH, BUTTON_HEIGHT))
}

/// `key`만 새로 눌렀는지. 계속 누르고 있어 반복된 것은 세지 않는다.
///
/// 키 배열이 영문이 아니어서 다른 글자로 들어오면 egui가 키의 위치로 `key`를 정한다.
fn is_shortcut(event: &egui::Event, wanted: egui::Key) -> bool {
    matches!(
        event,
        egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
            if *key == wanted && !modifiers.ctrl && !modifiers.alt && !modifiers.command
    )
}

/// 누르고 있는 좌우 방향키에 해당하는 이동. `current`는 지금 하고 있는 이동이다.
fn held_arrow_key(ctx: &egui::Context, current: Option<Step>) -> Option<Step> {
    // 한 번 그리는 사이에 눌렀다 뗀 키도 놓치지 않도록 누른 순간도 함께 본다.
    let held = |key| ctx.input(|input| input.key_down(key) || input.key_pressed(key));
    let forward = match (held(egui::Key::ArrowLeft), held(egui::Key::ArrowRight)) {
        (true, false) => false,
        (false, true) => true,
        _ => return None,
    };
    let (newly_pressed, modifiers) = ctx.input(|input| {
        let pressed = |event: &egui::Event| {
            matches!(
                event,
                egui::Event::Key {
                    key: egui::Key::ArrowLeft | egui::Key::ArrowRight,
                    pressed: true,
                    repeat: false,
                    ..
                }
            )
        };
        (input.events.iter().any(pressed), input.modifiers)
    });
    // Ctrl이나 Shift를 방향키보다 먼저 떼어도 한 프레임이 더 움직이지 않도록,
    // 이동의 크기는 방향키를 누르는 순간에 정한다.
    if !newly_pressed && let Some(step) = current.filter(|step| step.forward() == forward) {
        return Some(step);
    }
    Some(arrow_step(forward, modifiers))
}

fn arrow_step(forward: bool, modifiers: egui::Modifiers) -> Step {
    let direction = if forward { 1 } else { -1 };
    if modifiers.ctrl {
        Step::Keyframes(direction)
    } else if modifiers.shift {
        Step::Seconds(direction as f64)
    } else {
        Step::Frames(direction)
    }
}

/// 한 번 그리는 사이에 마우스를 눌렀다 떼었으면, 뗀 것부터 `late`에 두었다가 다음에 그릴 때 처리한다.
///
/// 탐색 막대와 이동 버튼은 누르고 있는 동안 움직이므로, 함께 처리하면 누른 것을 놓친다.
fn split_quick_clicks(events: &mut Vec<egui::Event>, late: &mut Vec<egui::Event>) {
    events.splice(0..0, late.drain(..));
    let mut down = Vec::new();
    let release = events.iter().position(|event| match event {
        egui::Event::PointerButton {
            button, pressed, ..
        } => {
            if *pressed {
                down.push(*button);
            }
            !pressed && down.contains(button)
        }
        _ => false,
    });
    if let Some(release) = release {
        *late = events.split_off(release);
    }
}

/// 창의 높이가 `height`픽셀일 때 Big Picture에서 쓰는 배율.
fn big_picture_scale(height: f32) -> f32 {
    (height / BIG_PICTURE_HEIGHT).max(1.0)
}

/// 영상을 뺀 나머지 화면의 크기가 `panels`일 때, 영상이 16:9로 들어맞는 창 크기.
fn window_size(panels: egui::Vec2, monitor: Option<egui::Vec2>) -> egui::Vec2 {
    let mut width = VIDEO_WIDTH;
    if let Some(monitor) = monitor {
        let room = monitor * 0.9 - panels;
        width = width.min(room.x).min(room.y * 16.0 / 9.0).max(320.0);
    }
    panels + egui::vec2(width, width * 9.0 / 16.0)
}

#[cfg(test)]
mod tests {
    use super::{
        Step, arrow_step, big_picture_scale, is_shortcut, split_quick_clicks, window_size,
    };
    use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
    use std::time::Duration;

    #[test]
    fn big_picture_never_shrinks_the_text() {
        assert_eq!(big_picture_scale(1700.0), 2.0);
        assert_eq!(big_picture_scale(800.0), 1.0);
    }

    #[test]
    fn quick_clicks_are_pressed_for_one_frame() {
        let click = |pressed| Event::PointerButton {
            pos: Pos2::ZERO,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let (press, release) = (|| click(true), || click(false));
        let mut late = Vec::new();
        let mut frame = |mut events: Vec<Event>| {
            split_quick_clicks(&mut events, &mut late);
            events
        };

        // 빠르게 두 번 눌러도 순서와 횟수가 그대로다.
        let double_click = vec![press(), release(), press(), release()];
        assert_eq!(frame(double_click), [press()]);
        assert_eq!(frame(vec![Event::PointerGone]), [release(), press()]);
        assert_eq!(frame(vec![]), [release(), Event::PointerGone]);
        assert_eq!(frame(vec![]), []);

        assert_eq!(frame(vec![press()]), [press()]);
        assert_eq!(frame(vec![release()]), [release()]);
    }

    #[test]
    fn held_steps_repeat_after_a_delay() {
        let repeats = |step: Step, ms| step.repeats(Duration::from_millis(ms));
        assert_eq!(repeats(Step::Frames(1), 0), 0);
        assert_eq!(repeats(Step::Frames(1), 299), 0);
        assert_eq!(repeats(Step::Frames(-1), 1310), 36);
        assert_eq!(repeats(Step::Seconds(1.0), 1310), 12);
        assert_eq!(repeats(Step::Keyframes(1), 1310), 12);
    }

    #[test]
    fn modifiers_choose_the_step() {
        assert!(arrow_step(true, Modifiers::NONE) == Step::Frames(1));
        assert!(arrow_step(false, Modifiers::SHIFT) == Step::Seconds(-1.0));
        assert!(arrow_step(false, Modifiers::CTRL) == Step::Keyframes(-1));
        let both = Modifiers::CTRL | Modifiers::SHIFT;
        assert!(arrow_step(true, both) == Step::Keyframes(1));
    }

    #[test]
    fn shortcuts_need_a_new_press_without_modifiers() {
        let event = |repeat, modifiers| Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers,
        };
        assert!(is_shortcut(&event(false, Modifiers::NONE), Key::A));
        assert!(!is_shortcut(&event(false, Modifiers::NONE), Key::S));
        assert!(!is_shortcut(&event(true, Modifiers::NONE), Key::A));
        assert!(!is_shortcut(&event(false, Modifiers::CTRL), Key::A));
        assert!(!is_shortcut(&event(false, Modifiers::ALT), Key::A));
    }

    #[test]
    fn window_keeps_video_at_16_9() {
        let panels = vec2(360.0, 100.0);
        for monitor in [None, Some(vec2(3840.0, 2160.0)), Some(vec2(1366.0, 768.0))] {
            let size = window_size(panels, monitor);
            let video = size - panels;
            assert!((video.x / video.y - 16.0 / 9.0).abs() < 0.001);
            if let Some(monitor) = monitor {
                assert!(size.x <= monitor.x && size.y <= monitor.y);
            }
        }
    }
}
