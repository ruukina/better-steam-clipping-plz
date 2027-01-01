//! The main screen: the video list, the player and the editing controls.

use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::format_time;
use crate::registration::Registration;
use crate::save::export::Span;
use crate::save::save_dialog::{ClipRow, SaveDialog, Tools};
use crate::save::screenshot::{self, Screenshot};
use crate::translation::{self, tr};
use crate::ui::about::About;
use crate::ui::confirm::Confirm;
use crate::ui::dialog;
use crate::ui::library::{Change, Library};
use crate::ui::menu::{self, Choice};
use crate::ui::notice::Notice;
use crate::ui::title_bar;
use crate::ui::track_bar::{self, Action, Drag};
use crate::video::editor::{CannotAdd, Clip, Editor, MAX_CLIPS, Marker};
use crate::video::player::Player;
use crate::video::recording::Recording;
use crate::video::timeline::Timeline;
use crate::{settings, steam};

/// Width of the video area at the start, if the screen is large enough.
const VIDEO_WIDTH: f32 = 1472.0;
const BUTTON_WIDTH: f32 = 76.0;

/// Height of the screen in Big Picture. Text becomes about as large as Steam's, to be readable from
/// a distance.
const BIG_PICTURE_HEIGHT: f32 = 850.0;

/// Width of the left panel. Even at the minimum, the times of a clip and `Delete` do not overlap.
const LIBRARY_WIDTH: f32 = 360.0;
const MIN_LIBRARY_WIDTH: f32 = 300.0;
/// The least width kept free when the left panel is widened. More is kept if the row of playback
/// buttons is longer.
const MIN_CONTROLS_WIDTH: f32 = 844.0;

/// Space between the `Play Clip` border and the buttons inside it.
const GROUP_MARGIN: egui::Vec2 = egui::vec2(8.0, 11.0);
const BUTTON_HEIGHT: f32 = 26.0;
/// The play and step buttons are as tall as the `Play Clip` border.
const ROW_HEIGHT: f32 = BUTTON_HEIGHT + GROUP_MARGIN.y * 2.0;
const STEP_WIDTH: f32 = 40.0;
/// Small enough to fit between the time and the bottom of the row.
const DECODING_TEXT_SIZE: f32 = 11.0;

const CLIP_ROW_HEIGHT: f32 = 24.0;

/// Sound comes back after a drag on the bar has rested this long.
const DRAG_REST: Duration = Duration::from_millis(150);

/// How long a step button is held before it starts to repeat.
const REPEAT_DELAY: Duration = Duration::from_millis(300);
/// Steps per second while held.
const FRAME_REPEATS_PER_SECOND: f64 = 36.0;
const LONG_REPEATS_PER_SECOND: f64 = 12.0;

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Frames(isize),
    /// There is one about every 3 seconds.
    Keyframes(isize),
    Seconds(f64),
}

impl Step {
    /// How many repeats are due after holding for `held`.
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

/// The step button or arrow key being held.
struct HeldStep {
    step: Step,
    since: Instant,
    repeats: u32,
}

pub struct App {
    library: Library,
    player: Player,
    /// `session.mpd` of the open video.
    current: Option<PathBuf>,
    /// Editing state of the videos opened in this run.
    editors: HashMap<PathBuf, Editor>,
    drag: Option<Drag>,
    /// When the position was last moved on the bar, if that muted the sound.
    muted_at: Option<Instant>,
    held_step: Option<HeldStep>,
    /// The step button pressed with the mouse. Its tooltip stays hidden until the mouse leaves, so
    /// that it does not cover the bar.
    clicked_step: Option<Step>,
    /// Whether the mouse is still on the play button after pressing it. The tooltip is hidden
    /// meanwhile.
    clicked_play: bool,
    /// The same for the screenshot button.
    clicked_screenshot: bool,
    confirm_delete: Confirm,
    /// The clip the list was last scrolled to.
    revealed_clip: Option<usize>,
    save_dialog: SaveDialog,
    /// The clips when the save dialog was opened. They stay visible even if the video files
    /// disappear while saving.
    save_clips: Vec<ClipRow>,
    /// The screenshot being saved.
    screenshot: Option<Screenshot>,
    registration: Registration,
    about: About,
    notice: Notice,
    /// The system's dialog for choosing a folder of recordings.
    folder_dialog: Option<Receiver<Option<PathBuf>>>,
    /// The code of the language chosen by the user. `None` follows Steam.
    language: Option<String>,
    /// Width of the row of playback buttons. It depends on the language.
    controls_width: f32,
    /// Number of passes drawn before the first window size is set. `None` afterwards.
    layout_passes: Option<u32>,
    /// Whether the app was started from Steam's Big Picture.
    big_picture: bool,
    /// Input to handle in the next pass.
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
        // Clicking outside closes a drop-down before the click is handled, so check this first.
        let choosing = egui::Popup::is_any_open(ui.ctx());
        self.open_chosen_folder(ui.ctx());
        self.title_bar(ui, frame);

        let max_width = ui.available_width() - self.controls_width.max(MIN_CONTROLS_WIDTH);
        // The row of buttons at the bottom sets the bottom margin.
        let margin = egui::Margin {
            bottom: 0,
            ..egui::Margin::symmetric(8, 2)
        };
        egui::Panel::left("library")
            .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(margin))
            .default_size(LIBRARY_WIDTH)
            .size_range(MIN_LIBRARY_WIDTH..=max_width.max(MIN_LIBRARY_WIDTH))
            .show(ui, |ui| {
                // Takes only the given space whatever the size of the content. Otherwise the panel
                // remembers the overflow at the moment the scroll bar appears and keeps growing.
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
        if let Some(result) = self.screenshot.as_ref().and_then(Screenshot::result) {
            self.screenshot = None;
            match result {
                Ok(path) => self.notice.set_path(path),
                Err(message) => self.notice.set(message),
            }
        }
        self.about.show(ui.ctx());
        self.registration.show(ui.ctx(), &mut self.notice);
        self.notice.show(ui.ctx());

        let video = ui.available_rect_before_wrap();
        self.fit_window(ui.ctx(), video.size());
        self.player.paint(ui, video);
        if !choosing {
            self.toggle_with_click(ui, video);
        }
        let message: &[&str] = if self.current.is_none() {
            &[tr().select_video]
        } else if self.player.failed() {
            tr().cannot_play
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
        if let Some(screenshot) = self.screenshot.take() {
            screenshot.finish();
        }
        self.save_dialog.shutdown();
        self.player.shutdown(gl);
    }
}

impl App {
    /// `language` is the code of the language chosen by the user.
    /// With `big_picture`, the window is open in full screen.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        language: Option<String>,
        big_picture: bool,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.all_styles_mut(|style| {
            style.spacing.scroll = egui::style::ScrollStyle::solid();
            style.interaction.selectable_labels = false;
        });
        Ok(Self {
            library: Library::new(&cc.egui_ctx),
            player: Player::new(cc)?,
            current: None,
            editors: HashMap::new(),
            drag: None,
            muted_at: None,
            held_step: None,
            clicked_step: None,
            clicked_play: false,
            clicked_screenshot: false,
            confirm_delete: Confirm::default(),
            revealed_clip: None,
            save_dialog: SaveDialog::new(&cc.egui_ctx),
            save_clips: Vec::new(),
            screenshot: None,
            registration: Registration::new(),
            about: About::default(),
            notice: Notice::default(),
            folder_dialog: None,
            language,
            controls_width: 0.0,
            layout_passes: (!big_picture).then_some(0),
            big_picture,
            late_events: Vec::new(),
        })
    }

    /// Opens the video that failed to play again if it is in the new list, and closes it if not.
    fn retry(&mut self, ctx: &egui::Context) {
        let current = self.current.as_deref();
        match current.and_then(|manifest| self.library.find(manifest).cloned()) {
            Some(recording) => self.open(&recording, ctx),
            None => self.close(),
        }
    }

    /// Goes back to having no video selected. The clips made so far are kept.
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

    /// Whether a dialog covers the main screen.
    fn dialog_open(&self) -> bool {
        self.save_dialog.is_open() || self.registration.is_asking() || self.about.is_open()
    }

    /// The title bar, with the menu and the account at the left.
    fn title_bar(&mut self, ui: &mut egui::Ui, window: &eframe::Frame) {
        let enabled = !self.dialog_open();
        let state = menu::State {
            can_open_folder: self.folder_dialog.is_none(),
            in_folder: self.library.in_folder(),
            can_register: !self.registration.is_busy(),
            language: self.language.as_deref(),
        };
        let mut choice = None;
        let moving = title_bar::show(ui, |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                choice = menu::show(ui, &state);
                if self.library.has_accounts() {
                    self.library.show_accounts(ui);
                }
            });
        });
        match choice {
            Some(Choice::OpenFolder) => {
                let title = Some(tr().choose_folder);
                let start = self.library.folder();
                let dialog = dialog::pick_folder(ui.ctx().clone(), window, title, start);
                self.folder_dialog = Some(dialog);
            }
            Some(Choice::LeaveFolder) => self.library.leave_folder(ui.ctx()),
            Some(Choice::Register(action, place)) => {
                self.notice.clear();
                self.registration.start(action, place, ui.ctx());
            }
            Some(Choice::Language(code)) => self.set_language(code, ui.ctx()),
            Some(Choice::About) => self.about.open(),
            None => {}
        }
        if moving {
            // On Linux, the system does not tell the app that the mouse was released while it moves
            // the window.
            self.late_events.push(egui::Event::PointerButton {
                pos: ui.input(|input| input.pointer.interact_pos().unwrap_or_default()),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            ui.ctx().request_repaint();
        }
    }

    /// Opens the folder chosen in the system's dialog.
    fn open_chosen_folder(&mut self, ctx: &egui::Context) {
        if let Some(dialog) = &self.folder_dialog
            && let Ok(choice) = dialog.try_recv()
        {
            self.folder_dialog = None;
            if let Some(folder) = choice {
                self.library.open_folder(folder, ctx);
            }
        }
    }

    /// Changes the language and remembers it. `None` follows Steam.
    fn set_language(&mut self, code: Option<&str>, ctx: &egui::Context) {
        self.language = code.map(str::to_owned);
        translation::set_language(code, steam::language().as_deref());
        if let Err(message) = settings::set_language(code) {
            self.notice.set(message);
        }
        // The list and the markers contain texts of the previous language.
        self.library.reload(ctx);
        if let Some(manifest) = &self.current {
            let steam = self.library.steam_dir();
            self.player.reload_steam_markers(manifest, steam.as_deref());
        }
    }

    /// Makes the playhead follow playback while it has the focus.
    fn follow_playback(&mut self) {
        let position = self.player.position();
        if let Some(timeline) = self.player.timeline()
            && let Some(editor) = self.editor()
            && editor.focus() == Marker::Playhead
        {
            editor.move_marker(Marker::Playhead, timeline.nearest(position), &timeline);
        }
    }

    /// Turns the sound back on when the mouse is released or rests on the bar and the frame there
    /// is shown.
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

    /// Shows the frame of the focused marker.
    fn show_focused(&mut self, timeline: &Timeline) {
        if let Some(editor) = self.editor() {
            let time = timeline.time(editor.focused_frame());
            self.player.seek(time);
        }
    }

    /// The buttons to save and add clips. Always at the bottom, whatever the size of the clip list.
    fn clip_buttons(&mut self, ui: &mut egui::Ui) {
        let timeline = self.player.timeline();
        let editor = self.editor().filter(|_| timeline.is_some());
        let clip_count = editor.as_ref().map_or(0, |editor| editor.clips().len());
        // Before a video is open, the button is disabled without a reason.
        let blocked = match (editor, &timeline) {
            (Some(editor), Some(timeline)) => {
                editor.new_clip(timeline).err().map(|reason| match reason {
                    CannotAdd::Full => (tr().too_many_clips)(MAX_CLIPS),
                    CannotAdd::SameClip => tr().same_clip.to_owned(),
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
                        .add_enabled(clip_count > 0, button(tr().save_clips))
                        .clicked();
                    let mut response = ui.add_enabled(blocked.is_none(), button(tr().add_clip));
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
            // If the playhead was being watched, the video is already there.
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

    /// Shows the clips below the video list. Takes no space without clips.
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
                    ui.strong(tr().clips);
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
                                    // Keeps `Delete` in view.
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
                    let screenshot_width = ui.spacing().item_spacing.x + STEP_WIDTH;
                    self.controls_width = ui.min_rect().width() + screenshot_width + 16.0;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.screenshot_button(ui, timeline.as_deref());
                    });
                },
            );
        });
        // Room for the lower half of `Play Clip`, which sits on the bottom line of the border.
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
                // Clicking the marker already being watched does not interrupt playback.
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
            // During a drag, bits of sound would leak out between seeks.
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
        let mut held = held_arrow_key(ui.ctx(), current).filter(|_| !self.dialog_open());
        for (face, step, hint) in [
            (
                Face::Keyframe(Direction::Back),
                Step::Keyframes(-1),
                tr().previous_keyframe,
            ),
            (
                Face::Text(tr().back_one_second),
                Step::Seconds(-1.0),
                tr().back_one_second_hint,
            ),
            (
                Face::Frame(Direction::Back),
                Step::Frames(-1),
                tr().previous_frame,
            ),
            (
                Face::Frame(Direction::Forward),
                Step::Frames(1),
                tr().next_frame,
            ),
            (
                Face::Text(tr().forward_one_second),
                Step::Seconds(1.0),
                tr().forward_one_second_hint,
            ),
            (
                Face::Keyframe(Direction::Forward),
                Step::Keyframes(1),
                tr().next_keyframe,
            ),
        ] {
            if step == Step::Frames(1) {
                self.play_button(ui, timeline);
            }
            // egui does not count a long press as a click, so drags are also accepted to allow
            // holding.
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
        ui.add_space(8.0);

        let gpu_decoding = self.player.gpu_decoding();
        if let Some(timeline) = timeline
            && let Some(editor) = self.editor()
        {
            // The text color shows which marker the time belongs to.
            let time = format_time(timeline.elapsed(editor.focused_frame()));
            let color = track_bar::color(editor.focus());
            let time = ui.label(egui::RichText::new(time).monospace().color(color));
            if let Some(gpu) = gpu_decoding {
                // Only painted, so that the time stays centered in the row.
                ui.painter().text(
                    time.rect.left_bottom() + egui::vec2(0.0, 1.0),
                    egui::Align2::LEFT_TOP,
                    if gpu {
                        tr().gpu_decoding
                    } else {
                        tr().cpu_decoding
                    },
                    egui::FontId::proportional(DECODING_TEXT_SIZE),
                    ui.visuals().weak_text_color(),
                );
            }
            ui.weak(format!(
                "/ {}",
                format_time(timeline.elapsed(timeline.last()))
            ));
        }
    }

    fn play_button(&mut self, ui: &mut egui::Ui, timeline: Option<&Timeline>) {
        let (face, hint) = if self.player.playing() {
            (Face::Pause, tr().pause)
        } else {
            (Face::Play, tr().play)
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

    /// The button that saves the frame being shown, at the right end of the row. Only works while
    /// paused.
    fn screenshot_button(&mut self, ui: &mut egui::Ui, timeline: Option<&Timeline>) {
        let hint = tr().screenshot;
        let ready = !self.player.playing() && self.screenshot.is_none();
        let button = ui
            .add_enabled_ui(ready, |ui| {
                transport_button(ui, Face::Camera, STEP_WIDTH, egui::Sense::click(), hint)
            })
            .inner;
        self.clicked_screenshot &= button.hovered();
        self.clicked_screenshot |= button.is_pointer_button_down_on();
        if (button.clicked() || self.shortcut(ui.ctx(), egui::Key::D))
            && ready
            && let Some(timeline) = timeline
        {
            self.take_screenshot(ui.ctx(), timeline);
        }
        if !self.clicked_screenshot {
            button.on_hover_text(hint).on_disabled_hover_text(hint);
        }
    }

    fn take_screenshot(&mut self, ctx: &egui::Context, timeline: &Timeline) {
        let Some(frame) = self.editor().map(|editor| editor.focused_frame()) else {
            return;
        };
        let folder = self.save_dialog.folder(self.library.export_dir());
        let (Some(manifest), Some(folder)) = (self.current.clone(), folder) else {
            return;
        };
        let name = format!(
            "{} {}",
            self.save_dialog.default_name(),
            screenshot::position_text(timeline.elapsed(frame))
        );
        let frame = span(timeline, frame, frame);
        match self.save_dialog.tools() {
            Tools::Ready(ffmpeg) => {
                let screenshot = Screenshot::start(ffmpeg, manifest, frame, &folder, &name, ctx);
                self.screenshot = Some(screenshot);
            }
            Tools::Missing => {
                let message = (tr().screenshot_failed)(tr().ffmpeg_not_found);
                self.notice.set(message);
            }
            // Only for about a second after the app starts.
            Tools::Checking(_) => {}
        }
    }

    /// The buttons that play the selected clip from its start or from the focused marker.
    fn play_clip(&mut self, ui: &mut egui::Ui) {
        let ready = self.player.timeline().is_some();
        let target = self.editor().filter(|_| ready).and_then(|editor| {
            let clip = editor.selected_clip()?;
            Some((clip, editor.focused_frame()))
        });
        let selected = self.editor().and_then(|editor| editor.selected());
        let title = (tr().play_clip)(selected.map(|index| index + 1));
        let clip = target.map(|(clip, _)| clip);
        let here = target
            .filter(|(clip, frame)| (clip.start..clip.end).contains(frame))
            .map(|(_, frame)| frame);

        ui.add_space(GROUP_MARGIN.x);
        let from_start = ui.add_enabled(clip.is_some(), wide_button(tr().from_start));
        let from_here = ui.add_enabled(here.is_some(), wide_button(tr().from_here));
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
            // Playback is already at this position, so do not seek.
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
        if self.dialog_open() {
            return;
        }
        // A widget with keyboard focus would take the space bar and the arrow keys for itself.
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

    /// Clicking the video or the space around it is the same as pressing the space bar.
    fn toggle_with_click(&mut self, ui: &egui::Ui, video: egui::Rect) {
        if self.dialog_open() || self.player.failed() {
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

    /// Whether the shortcut was just pressed. Ignored while a dialog is open, because text can be
    /// typed there.
    fn shortcut(&self, ctx: &egui::Context, key: egui::Key) -> bool {
        !self.dialog_open()
            && ctx.input(|input| input.events.iter().any(|event| is_shortcut(event, key)))
    }

    /// Plays from the focused marker and moves the focus to the playhead.
    ///
    /// After playing to the end, starts again from the beginning.
    fn toggle_playback(&mut self, timeline: &Timeline) {
        if self.player.playing() {
            self.player.pause();
            return;
        }
        let at_end = self.player.at_end();
        let Some(editor) = self.editor() else {
            return;
        };
        // There may be only sound after the last frame.
        let at_end = at_end || editor.focused_frame() == timeline.last();
        let frame = if at_end { 0 } else { editor.focused_frame() };
        editor.move_marker(Marker::Playhead, frame, timeline);
        self.show_focused(timeline);
        self.player.play();
    }

    /// Moves once when pressed, and repeats at a fixed rate while held.
    ///
    /// If seeking cannot keep up, frames in between are skipped and the latest position is shown.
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

    /// Zooms to fit the height of the window in Big Picture. The window soon becomes as large as
    /// the screen.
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

    /// Once at the start, sizes the window so that the video area is 16:9 and the window fits the
    /// screen.
    fn fit_window(&mut self, ctx: &egui::Context, video: egui::Vec2) {
        let Some(passes) = &mut self.layout_passes else {
            return;
        };
        *passes += 1;
        if *passes < 3 {
            // Wait for the panel sizes to settle.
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
        span: span(timeline, clip.start, clip.end),
    }
}

/// The part from frame `start` to frame `end`, including both.
fn span(timeline: &Timeline, start: usize, end: usize) -> Span {
    Span {
        recording_start: timeline.file_start(),
        start: timeline.time(start),
        length: timeline.length(start, end),
    }
}

/// Start, end and length of a clip as shown in the lists.
fn clip_text(timeline: &Timeline, clip: Clip) -> [String; 3] {
    [
        format_time(timeline.elapsed(clip.start)),
        format_time(timeline.elapsed(clip.end)),
        (tr().clip_length)(timeline.length(clip.start, clip.end)),
    ]
}

/// `Delete`, placed over the right end of the clip row. Returns `true` once confirmed.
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
    confirm.button(&mut ui, tr().delete, size, true, true, shortcut)
}

/// The border around a group of buttons. The title is on the bottom line.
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
    // Erase the line behind the title.
    painter.rect_filled(place.expand2(egui::vec2(4.0, 0.0)), 0.0, visuals.panel_fill);
    painter.galley(place.min, text, color);
}

#[derive(Clone, Copy)]
enum Direction {
    Back,
    Forward,
}

/// What is drawn on the play, step and screenshot buttons.
#[derive(Clone, Copy)]
enum Face {
    Play,
    Pause,
    /// A triangle and a bar.
    Frame(Direction),
    /// Two triangles.
    Keyframe(Direction),
    Camera,
    Text(&'static str),
}

/// `name` is what screen readers say.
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
    // `x` is the distance from the center to the center of the triangle. Icons for going back are
    // mirrored.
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
        Face::Camera => {
            let stroke = egui::Stroke::new(1.5, color);
            let body =
                egui::Rect::from_center_size(center + egui::vec2(0.0, 1.5), egui::vec2(22.0, 15.0));
            painter.rect_stroke(body, 2.5, stroke, egui::StrokeKind::Inside);
            painter.circle_stroke(body.center(), 4.0, stroke);
            let top = egui::Rect::from_center_size(
                egui::pos2(center.x, body.top() - 1.0),
                egui::vec2(9.0, 3.0),
            );
            painter.rect_filled(top, 1.0, color);
        }
        Face::Text(_) => {}
    }
}

fn wide_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(text).min_size(egui::vec2(BUTTON_WIDTH, BUTTON_HEIGHT))
}

/// Whether `key` was newly pressed. Repeats from holding it are not counted.
///
/// If the keyboard layout gives a non-English letter, egui sets `key` from the position of the key.
fn is_shortcut(event: &egui::Event, wanted: egui::Key) -> bool {
    matches!(
        event,
        egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
            if *key == wanted && !modifiers.ctrl && !modifiers.alt && !modifiers.command
    )
}

/// The step for the left or right arrow key being held. `current` is the step already in progress.
fn held_arrow_key(ctx: &egui::Context, current: Option<Step>) -> Option<Step> {
    // Also looks at press events, so that a key pressed and released within one pass is not missed.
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
    // The size of the step is set when the arrow key is pressed. Otherwise releasing Ctrl or Shift
    // before the arrow key would move one more frame.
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

/// If the mouse was pressed and released within one pass, keeps the events from the release on in
/// `late` for the next pass.
///
/// The bar and the step buttons act while held, so they would miss the press if both came together.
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

/// Zoom in Big Picture for a window `height` pixels tall.
fn big_picture_scale(height: f32) -> f32 {
    (height / BIG_PICTURE_HEIGHT).max(1.0)
}

/// The window size at which the video is exactly 16:9, when the rest of the screen takes `panels`.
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

        // Two quick clicks keep their order and count.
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
