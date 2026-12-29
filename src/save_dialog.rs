//! 클립을 저장할 때 쓸 설정을 고르는 창.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::egui::text::CCursorRange;

use crate::confirm::Confirm;
use crate::export::{Export, Kind, Output, Size, Span, Status};
use crate::ffmpeg::{CODECS, Codec, Encoder, Ffmpeg, Quality};
use crate::file_name::{self, FileName};
use crate::recording::Recording;

/// 저장할 파일의 형식. WebP와 GIF는 소리 없이 반복되는 움직이는 이미지다.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Format {
    Mp4,
    WebP,
    Gif,
}

const FORMATS: [Format; 3] = [Format::Mp4, Format::WebP, Format::Gif];

impl Format {
    fn label(self) -> &'static str {
        match self {
            Format::Mp4 => "MP4",
            Format::WebP => "WebP",
            Format::Gif => "GIF",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::WebP => "webp",
            Format::Gif => "gif",
        }
    }

    /// 큰 것부터.
    fn sizes(self) -> &'static [Size] {
        match self {
            Format::Mp4 => &[
                Size::Original,
                Size::Height(2160),
                Size::Height(1440),
                Size::Height(1080),
                Size::Height(720),
            ],
            Format::WebP => &[
                Size::Width(1280),
                Size::Width(800),
                Size::Width(640),
                Size::Width(500),
            ],
            Format::Gif => &[
                Size::Width(800),
                Size::Width(640),
                Size::Width(500),
                Size::Width(320),
            ],
        }
    }

    /// 큰 것부터.
    fn frame_rates(self) -> &'static [u32] {
        match self {
            Format::Mp4 => &[60, 30],
            Format::WebP => &[30, 24, 15, 12],
            Format::Gif => &[20, 15, 12, 10],
        }
    }
}

const QUALITIES: [Quality; 3] = [Quality::High, Quality::Medium, Quality::Low];

fn quality_label(quality: Quality) -> &'static str {
    match quality {
        Quality::High => "High",
        Quality::Medium => "Medium",
        Quality::Low => "Low",
    }
}

fn codec_label(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "H.264",
        Codec::H265 => "H.265 (HEVC)",
        Codec::Av1 => "AV1",
    }
}

/// 열려 있는 영상의 정보. 알아내지 못한 값은 `None`.
#[derive(Debug, Clone, Copy, Default)]
struct Source {
    /// 가로와 세로 픽셀 수.
    resolution: Option<(u32, u32)>,
    frame_rate: Option<f64>,
}

impl Source {
    /// 원본보다 크지 않은 크기인지.
    fn allows_size(&self, size: Size) -> bool {
        self.resolution
            .is_none_or(|(source_width, source_height)| match size {
                Size::Original => true,
                Size::Width(width) => width <= source_width,
                Size::Height(height) => height <= source_height,
            })
    }

    /// 한 단계 낮은 값으로도 원본의 모든 프레임을 담을 수 있으면 쓸모없이 높은 값이다.
    ///
    /// `rates`는 높은 것부터 있다.
    fn allows_frame_rate(&self, rates: &[u32], rate: u32) -> bool {
        let lower = rates.iter().find(|other| **other < rate);
        match (self.frame_rate, lower) {
            (Some(source), Some(lower)) => f64::from(*lower) * 1.05 < source,
            _ => true,
        }
    }

    /// 이 크기로 저장한 영상의 가로와 세로 픽셀 수.
    fn dimensions(&self, size: Size) -> (u32, u32) {
        let (width, height) = self.resolution.unwrap_or((3840, 2160));
        match size {
            Size::Original => (width, height),
            Size::Width(to) => (to, to * height / width.max(1)),
            Size::Height(to) => (to * width / height.max(1), to),
        }
    }

    fn size_label(&self, size: Size) -> String {
        match (size, self.resolution) {
            (Size::Original, Some((_, height))) => format!("Original ({height}p)"),
            (Size::Original, None) => "Original".to_owned(),
            (Size::Height(2160), _) => "2160p (4K)".to_owned(),
            (Size::Height(height), _) => format!("{height}p"),
            (Size::Width(width), _) => width.to_string(),
        }
    }
}

/// 한 형식의 설정. 그 형식에 없는 항목은 `None`.
struct Settings {
    format: Format,
    enabled: bool,
    /// 사용자가 고른 크기. 실제로 쓰는 크기는 [`Settings::size`]다.
    chosen_size: Size,
    /// 사용자가 고른 FPS. 실제로 쓰는 FPS는 [`Settings::frame_rate`]다.
    chosen_frame_rate: u32,
    quality: Option<Quality>,
    /// 사용자가 고른 코덱. 실제로 쓰는 코덱은 [`Settings::codec`]이다.
    chosen_codec: Option<Codec>,
    sound: Option<bool>,
}

impl Settings {
    /// 고른 크기가 원본보다 크면 원본을 넘지 않는 가장 큰 크기.
    fn size(&self, source: &Source) -> Size {
        let sizes = self.format.sizes();
        std::iter::once(&self.chosen_size)
            .chain(sizes)
            .find(|size| source.allows_size(**size))
            .copied()
            .unwrap_or(sizes[sizes.len() - 1])
    }

    fn frame_rate(&self, source: &Source) -> u32 {
        let rates = self.format.frame_rates();
        std::iter::once(&self.chosen_frame_rate)
            .chain(rates)
            .find(|rate| source.allows_frame_rate(rates, **rate))
            .copied()
            .unwrap_or(rates[rates.len() - 1])
    }

    /// 고른 코덱을 이 PC에서 쓸 수 없으면 쓸 수 있는 첫 코덱.
    fn codec(&self, tools: &Tools, source: &Source) -> Option<Codec> {
        let dimensions = self.dimensions(source);
        std::iter::once(&self.chosen_codec?)
            .chain(&CODECS)
            .find(|codec| tools.has_codec(**codec, dimensions))
            .copied()
    }

    fn dimensions(&self, source: &Source) -> (u32, u32) {
        source.dimensions(self.size(source))
    }

    /// 이 PC에서 만들 수 있는지.
    fn available(&self, tools: &Tools, source: &Source) -> bool {
        match self.format {
            Format::Mp4 => self.codec(tools, source).is_some(),
            Format::WebP => tools.ready().is_none_or(Ffmpeg::has_webp),
            Format::Gif => tools.ready().is_none_or(Ffmpeg::has_gif),
        }
    }

    /// 체크되어 있고 이 PC에서 만들 수 있는지.
    fn active(&self, tools: &Tools, source: &Source) -> bool {
        self.enabled && self.available(tools, source)
    }

    /// H.265로 바꾸면 GPU로 저장할 수 있는데 CPU로 저장하게 되는지.
    fn slow_h264(&self, tools: &Tools, source: &Source) -> bool {
        let dimensions = self.dimensions(source);
        self.active(tools, source)
            && self.codec(tools, source) == Some(Codec::H264)
            && tools.ready().is_some_and(|ffmpeg| {
                ffmpeg.too_large_for_gpu(Codec::H264, dimensions)
                    && ffmpeg.encoder(Codec::H265, dimensions) == Some(Encoder::Nvidia(Codec::H265))
            })
    }

    fn output_kind(&self, tools: &Tools, source: &Source) -> Option<Kind> {
        let (width, height) = self.dimensions(source);
        Some(match self.format {
            Format::Mp4 => Kind::Mp4 {
                encoder: tools
                    .ready()?
                    .encoder(self.codec(tools, source)?, (width, height))?,
                quality: self.quality?,
                sound: self.sound?,
                pixels: u64::from(width) * u64::from(height),
            },
            Format::WebP => Kind::WebP(self.quality?),
            Format::Gif => Kind::Gif,
        })
    }

    fn output(
        &self,
        tools: &Tools,
        source: &Source,
        span: Span,
        path: PathBuf,
        replace: bool,
    ) -> Option<Output> {
        let rate = self.frame_rate(source);
        // 고른 FPS로 줄일 필요가 없는 MP4는 영상의 프레임을 모두 그대로 둔다.
        let keep_frames = self.format == Format::Mp4
            && source
                .frame_rate
                .is_none_or(|source| source <= f64::from(rate) * 1.05);
        Some(Output {
            path,
            replace,
            span,
            kind: self.output_kind(tools, source)?,
            size: self.size(source),
            frame_rate: (!keep_frames).then_some(rate),
        })
    }
}

/// 저장에 쓸 ffmpeg.
enum Tools {
    /// 앱을 켠 뒤 쓸 수 있는 인코더를 알아내는 중이다.
    Checking(Receiver<Option<Ffmpeg>>),
    Ready(Ffmpeg),
    Missing,
}

impl Tools {
    fn find(ctx: &egui::Context) -> Self {
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(Ffmpeg::find());
            ctx.request_repaint();
        });
        Tools::Checking(receiver)
    }

    fn poll(&mut self) {
        if let Tools::Checking(receiver) = self
            && let Ok(found) = receiver.try_recv()
        {
            *self = found.map_or(Tools::Missing, Tools::Ready);
        }
    }

    fn ready(&self) -> Option<&Ffmpeg> {
        match self {
            Tools::Ready(ffmpeg) => Some(ffmpeg),
            _ => None,
        }
    }

    /// 알아내기 전에는 모두 쓸 수 있는 것으로 본다.
    fn has_codec(&self, codec: Codec, dimensions: (u32, u32)) -> bool {
        self.ready()
            .is_none_or(|ffmpeg| ffmpeg.encoder(codec, dimensions).is_some())
    }
}

/// 진행 중이거나 끝난 저장 작업.
struct Saving {
    export: Export,
    /// 저장할 파일의 클립과 형식. [`Export::statuses`]와 순서가 같다.
    files: Vec<(usize, usize)>,
    /// 이번에 화면을 그릴 때의 상태.
    statuses: Vec<Status>,
}

impl Saving {
    fn finished(&self) -> bool {
        !self
            .statuses
            .iter()
            .any(|status| matches!(status, Status::Waiting | Status::Running(_)))
    }

    /// 전체 진행률.
    fn progress(&self) -> f32 {
        let done: f32 = self
            .statuses
            .iter()
            .map(|status| match status {
                Status::Waiting => 0.0,
                Status::Running(progress) => *progress,
                _ => 1.0,
            })
            .sum();
        done / self.statuses.len().max(1) as f32
    }

    fn status(&self, clip: usize, format: usize) -> Option<&Status> {
        let index = self.files.iter().position(|file| *file == (clip, format))?;
        self.statuses.get(index)
    }

    fn count(&self, matches: impl Fn(&Status) -> bool) -> usize {
        self.statuses
            .iter()
            .filter(|status| matches(status))
            .count()
    }
}

/// 클립 표의 한 줄.
pub struct ClipRow {
    /// 시작, 끝, 길이.
    pub text: [String; 3],
    pub span: Span,
}

const WIDTH: f32 = 650.0;
const LABEL_WIDTH: f32 = 50.0;
const FIELD_WIDTH: f32 = WIDTH - LABEL_WIDTH - 8.0;
const ROW_HEIGHT: f32 = 24.0;
/// 덮어쓰기와 실패.
const ALERT_COLOR: egui::Color32 = egui::Color32::from_rgb(235, 100, 100);
const DONE_COLOR: egui::Color32 = egui::Color32::from_rgb(110, 200, 120);

/// 형식 표의 열 너비: 형식, 크기, FPS, 품질, 코덱, 소리.
const SETTINGS_COLUMNS: [f32; 6] = [80.0, 150.0, 70.0, 100.0, 140.0, 50.0];
/// 클립 표의 열 너비: 클립, 시작, 끝, 길이, 형식 셋.
const CLIP_COLUMNS: [f32; 7] = [80.0, 100.0, 100.0, 80.0, 70.0, 70.0, 70.0];

/// 같은 이름의 파일이 있는지 다시 확인하는 간격.
const FILE_CHECK_INTERVAL: Duration = Duration::from_secs(1);

pub struct SaveDialog {
    open: bool,
    /// 열려 있는 영상의 `session.mpd`.
    recording: PathBuf,
    source: Source,
    /// 이번 실행에서 연 영상들의 파일 이름.
    names: HashMap<PathBuf, FileName>,
    /// 마우스를 누르기 전에 이름 칸이 키보드 포커스를 갖고 있었는지.
    name_focused: bool,
    /// 클립마다 저장할지 여부.
    checked: Vec<bool>,
    existing: ExistingFiles,
    settings: [Settings; 3],
    /// 사용자가 고른 폴더. 고르기 전에는 Steam에 설정된 폴더를 쓴다.
    folder: Option<PathBuf>,
    folder_dialog: Option<Receiver<Option<PathBuf>>>,
    confirm: Confirm,
    tools: Tools,
    saving: Option<Saving>,
}

impl SaveDialog {
    pub fn new(ctx: &egui::Context) -> Self {
        Self::with_tools(Tools::find(ctx))
    }

    fn with_tools(tools: Tools) -> Self {
        Self {
            open: false,
            recording: PathBuf::new(),
            source: Source::default(),
            names: HashMap::new(),
            name_focused: false,
            checked: Vec::new(),
            existing: ExistingFiles::default(),
            settings: [
                Settings {
                    format: Format::Mp4,
                    enabled: true,
                    chosen_size: Size::Original,
                    chosen_frame_rate: 60,
                    quality: Some(Quality::High),
                    chosen_codec: Some(Codec::H264),
                    sound: Some(true),
                },
                Settings {
                    format: Format::WebP,
                    enabled: false,
                    chosen_size: Size::Width(800),
                    chosen_frame_rate: 24,
                    quality: Some(Quality::Medium),
                    chosen_codec: None,
                    sound: None,
                },
                Settings {
                    format: Format::Gif,
                    enabled: false,
                    chosen_size: Size::Width(500),
                    chosen_frame_rate: 12,
                    quality: None,
                    chosen_codec: None,
                    sound: None,
                },
            ],
            folder: None,
            folder_dialog: None,
            confirm: Confirm::default(),
            tools,
            saving: None,
        }
    }

    /// 앱을 끌 때 저장하던 작업을 취소한다.
    pub fn shutdown(&mut self) {
        self.saving = None;
    }

    pub fn set_recording(&mut self, recording: &Recording) {
        self.recording = recording.manifest.clone();
        self.source = Source {
            resolution: recording.resolution,
            frame_rate: None,
        };
        self.names
            .entry(recording.manifest.clone())
            .or_insert_with(|| default_name(recording));
    }

    pub fn open(&mut self, clip_count: usize, frame_rate: Option<f64>) {
        self.open = true;
        for settings in &mut self.settings {
            settings.enabled = settings.format == Format::Mp4;
        }
        self.source.frame_rate = frame_rate;
        self.checked = vec![true; clip_count];
        self.existing = ExistingFiles::default();
        self.name_focused = false;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        window: &eframe::Frame,
        clips: &[ClipRow],
        default_folder: Option<PathBuf>,
    ) {
        self.tools.poll();
        if let Some(saving) = &mut self.saving {
            saving.statuses = saving.export.statuses();
        }
        if let Some(dialog) = &self.folder_dialog
            && let Ok(choice) = dialog.try_recv()
        {
            self.folder_dialog = None;
            self.folder = choice.or(self.folder.take());
        }
        if !self.open {
            return;
        }

        let folder = self.folder.clone().or(default_folder);
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16);
        let modal = egui::Modal::new(egui::Id::unique("save"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                ui.heading("Save");
                ui.add_space(8.0);
                ui.add_enabled_ui(self.saving.is_none(), |ui| {
                    self.name_row(ui);
                    self.folder_row(ui, window, folder.as_deref());
                    ui.add_space(10.0);
                    self.settings_table(ui);
                });
                ui.separator();
                self.clip_table(ui, clips, folder.as_deref());
                ui.separator();
                if self.saving.is_some() {
                    self.progress(ui)
                } else {
                    self.buttons(ui, clips, folder.as_deref())
                }
            });
        let running = self
            .saving
            .as_ref()
            .is_some_and(|saving| !saving.finished());
        if modal.inner || (modal.should_close() && !running) {
            self.open = false;
            self.saving = None;
        }
    }

    fn name_row(&mut self, ui: &mut egui::Ui) {
        let name = self.names.entry(self.recording.clone()).or_default();
        ui.horizontal(|ui| {
            cell(ui, LABEL_WIDTH, |ui| {
                ui.label("Name");
            });
            let mut output = egui::TextEdit::singleline(name)
                .desired_width(FIELD_WIDTH)
                .hint_text("Enter a name.")
                .show(ui);
            // 처음 클릭하면 바로 새 이름을 입력할 수 있게 전체를 선택한다.
            // 다시 클릭하면 커서를 놓고, 드래그하면 그 부분만 선택한다.
            if output.response.clicked() && !self.name_focused {
                let all = CCursorRange::select_all(&output.galley);
                output.state.cursor.set_char_range(Some(all));
                output.state.store(ui.ctx(), output.response.id);
            }
            if !ui.input(|input| input.pointer.any_down()) {
                self.name_focused = output.response.has_focus();
            }
        });
        ui.horizontal(|ui| {
            cell(ui, LABEL_WIDTH, |_| {});
            self.file_names(ui);
        });
    }

    /// 저장할 첫 파일의 이름과 나머지 파일의 수. 저장할 파일이 없으면 자리만 차지한다.
    fn file_names(&self, ui: &mut egui::Ui) {
        let files = self.files();
        let name = self.names.get(&self.recording);
        let (Some((clip, format, _)), Some(name)) =
            (files.first(), name.filter(|name| !name.is_empty()))
        else {
            ui.label("");
            return;
        };
        let extension = self.settings[*format].format.extension();
        let mut ending = file_name::ending(clip + 1, self.checked.len(), extension);
        if files.len() > 1 {
            ending += &format!(" and {} more", files.len() - 1);
        }

        // 이름이 길면 이름만 줄이고 뒷부분은 다 보여준다.
        let font = egui::TextStyle::Body.resolve(ui.style());
        let color = ui.visuals().weak_text_color();
        let painter = ui.painter();
        let ending = painter.layout_no_wrap(ending, font.clone(), color);
        let name = name.trimmed().to_owned();
        let mut job = egui::text::LayoutJob::simple_singleline(name, font, color);
        let room = (FIELD_WIDTH - ending.size().x).max(0.0);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let name = painter.layout_job(job);
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add(egui::Label::new(name).show_tooltip_when_elided(false));
        ui.label(ending);
    }

    fn folder_row(&mut self, ui: &mut egui::Ui, window: &eframe::Frame, folder: Option<&Path>) {
        ui.horizontal(|ui| {
            cell(ui, LABEL_WIDTH, |ui| {
                ui.label("Folder");
            });
            let text = folder.map_or_else(String::new, |folder| folder.display().to_string());
            let button_width = 80.0;
            cell(
                ui,
                FIELD_WIDTH - button_width - ui.spacing().item_spacing.x,
                |ui| {
                    ui.add(egui::Label::new(&text).truncate())
                        .on_hover_text(&text);
                },
            );
            let change = egui::Button::new("Change").min_size(egui::vec2(button_width, 0.0));
            if ui
                .add_enabled(self.folder_dialog.is_none(), change)
                .clicked()
            {
                self.folder_dialog = Some(pick_folder(ui.ctx().clone(), window, folder));
            }
        });
    }

    fn settings_table(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (title, width) in ["Format", "Size", "FPS", "Quality", "Codec", "Sound"]
                .into_iter()
                .zip(SETTINGS_COLUMNS)
            {
                cell(ui, width, |ui| {
                    ui.weak(title);
                });
            }
        });
        for settings in &mut self.settings {
            ui.push_id(settings.format.label(), |ui| {
                ui.horizontal(|ui| settings.show(ui, &self.source, &self.tools));
            });
        }
    }

    fn clip_table(&mut self, ui: &mut egui::Ui, clips: &[ClipRow], folder: Option<&Path>) {
        self.checked.resize(clips.len(), true);
        if let Some(name) = self.names.get(&self.recording) {
            self.existing.update(folder, name, clips.len());
        }

        let count = self.checked.iter().filter(|checked| **checked).count();
        let mut all = count == clips.len();
        let some = count > 0 && !all;
        let [clip_width, info_widths @ .., _, _, _] = CLIP_COLUMNS;
        let [.., mp4_width, webp_width, gif_width] = CLIP_COLUMNS;
        let format_widths = [mp4_width, webp_width, gif_width];
        let editable = self.saving.is_none();
        ui.horizontal(|ui| {
            cell(ui, clip_width, |ui| {
                let title = egui::RichText::new("Clip #").weak();
                let checkbox = egui::Checkbox::new(&mut all, title).indeterminate(some);
                if ui.add_enabled(editable, checkbox).changed() {
                    // 일부만 체크되어 있을 때 누르면 모두 체크한다.
                    self.checked.fill(some || all);
                }
            });
            let titles = ["Start", "End", "Length"]
                .into_iter()
                .chain(FORMATS.map(Format::label));
            for (title, width) in titles.zip(info_widths.into_iter().chain(format_widths)) {
                cell(ui, width, |ui| {
                    ui.weak(title);
                });
            }
        });

        // 창이 작으면 위아래의 설정과 버튼이 보이도록 목록을 줄여 스크롤한다.
        let height = (ui.ctx().content_rect().height() - 420.0).max(80.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .max_height(height)
            .show(ui, |ui| {
                for (index, clip) in clips.iter().enumerate() {
                    ui.horizontal(|ui| {
                        cell(ui, clip_width, |ui| {
                            let number = format!("{:02}", index + 1);
                            let checkbox = egui::Checkbox::new(&mut self.checked[index], number);
                            ui.add_enabled(editable, checkbox);
                        });
                        for (text, width) in clip.text.iter().zip(info_widths) {
                            cell(ui, width, |ui| {
                                ui.label(text);
                            });
                        }
                        for (format, width) in (0..FORMATS.len()).zip(format_widths) {
                            cell(ui, width, |ui| self.file_cell(ui, index, format));
                        }
                    });
                }
            });
    }

    /// 저장하기 전에는 파일이 어떻게 되는지, 저장을 시작한 뒤에는 얼마나 됐는지 보여준다.
    fn file_cell(&self, ui: &mut egui::Ui, clip: usize, format: usize) {
        if let Some(saving) = &self.saving {
            match saving.status(clip, format) {
                None => ui.weak("-"),
                Some(Status::Waiting) => ui.weak("Waiting"),
                Some(Status::Running(progress)) => {
                    ui.label(format!("{:.0}%", (progress * 100.0).floor()))
                }
                Some(Status::Done) => ui.colored_label(DONE_COLOR, "Done"),
                Some(Status::Failed(message)) => ui
                    .colored_label(ALERT_COLOR, "Failed")
                    .on_hover_text(message),
                Some(Status::Canceled) => ui.weak("Canceled"),
            };
            return;
        }
        match self.outcome(clip, format) {
            None => ui.weak("-"),
            Some(Outcome::Save) => ui.label("Save"),
            Some(Outcome::Replace) => ui.colored_label(ALERT_COLOR, "Replace"),
        };
    }

    /// 저장하면 이 클립의 이 형식 파일이 어떻게 되는지. 저장하지 않으면 `None`.
    fn outcome(&self, clip: usize, format: usize) -> Option<Outcome> {
        if !self.checked[clip] || !self.settings[format].active(&self.tools, &self.source) {
            None
        } else if self.existing.contains(clip, format) {
            Some(Outcome::Replace)
        } else {
            Some(Outcome::Save)
        }
    }

    /// 저장할 파일의 클립, 형식, 처리 방법.
    fn files(&self) -> Vec<(usize, usize, Outcome)> {
        (0..self.checked.len())
            .flat_map(|clip| (0..FORMATS.len()).map(move |format| (clip, format)))
            .filter_map(|(clip, format)| Some((clip, format, self.outcome(clip, format)?)))
            .collect()
    }

    /// `Cancel`을 누르면 `true`를 돌려준다.
    fn buttons(&mut self, ui: &mut egui::Ui, clips: &[ClipRow], folder: Option<&Path>) -> bool {
        let files = self.files();
        let has_name = self
            .names
            .get(&self.recording)
            .is_some_and(|name| !name.is_empty());

        let mut cancel = false;
        ui.horizontal(|ui| {
            cancel = ui.add(close_button("Cancel")).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let enabled = !files.is_empty()
                    && has_name
                    && folder.is_some()
                    && self.tools.ready().is_some();
                let label = match files.len() {
                    1 => "Save 1 file".to_owned(),
                    count => format!("Save {count} files"),
                };
                let replaces = files
                    .iter()
                    .any(|(_, _, outcome)| *outcome == Outcome::Replace);
                if self.confirm.button(
                    ui,
                    &label,
                    egui::vec2(120.0, 26.0),
                    enabled,
                    replaces,
                    false,
                ) && let Some(folder) = folder
                {
                    self.save(ui.ctx(), &files, clips, folder);
                }
                if matches!(self.tools, Tools::Missing) {
                    ui.colored_label(ALERT_COLOR, "ffmpeg not found.");
                } else if self
                    .settings
                    .iter()
                    .any(|settings| settings.slow_h264(&self.tools, &self.source))
                {
                    ui.label("H.264 is slow at this size. Try H.265.");
                }
            });
        });
        cancel
    }

    fn save(
        &mut self,
        ctx: &egui::Context,
        files: &[(usize, usize, Outcome)],
        clips: &[ClipRow],
        folder: &Path,
    ) {
        let (Some(ffmpeg), Some(name)) = (self.tools.ready(), self.names.get(&self.recording))
        else {
            return;
        };
        let (files, outputs) = files
            .iter()
            .filter_map(|(clip, format, outcome)| {
                let settings = &self.settings[*format];
                let file = name.for_clip(clip + 1, clips.len(), settings.format.extension());
                let output = settings.output(
                    &self.tools,
                    &self.source,
                    clips.get(*clip)?.span,
                    folder.join(file),
                    *outcome == Outcome::Replace,
                )?;
                Some(((*clip, *format), output))
            })
            .unzip();
        let export = Export::start(ffmpeg.clone(), self.recording.clone(), outputs, ctx.clone());
        self.saving = Some(Saving {
            statuses: export.statuses(),
            export,
            files,
        });
    }

    /// 저장을 시작한 뒤의 버튼 줄. `Close`를 누르면 `true`를 돌려준다.
    fn progress(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(saving) = &self.saving else {
            return false;
        };
        let done = saving.count(|status| *status == Status::Done);
        let mut close = false;
        ui.horizontal(|ui| {
            if saving.finished() {
                close = ui.add(close_button("Close")).clicked();
                let failed = saving.count(|status| matches!(status, Status::Failed(_)));
                let files = if done == 1 { "file" } else { "files" };
                ui.label(format!("Saved {done} {files}."));
                if failed > 0 {
                    ui.colored_label(ALERT_COLOR, format!("{failed} failed."));
                } else if done < saving.statuses.len() {
                    ui.label("Canceled.");
                }
            } else {
                if ui.add(close_button("Cancel")).clicked() {
                    saving.export.cancel();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{done} / {}", saving.statuses.len()));
                    ui.add(egui::ProgressBar::new(saving.progress()).desired_height(8.0));
                });
            }
        });
        close
    }
}

fn close_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(text).min_size(egui::vec2(96.0, 26.0))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Outcome {
    /// 새 파일로 저장한다.
    Save,
    /// 이미 있는 파일을 덮어쓴다.
    Replace,
}

impl Settings {
    fn show(&mut self, ui: &mut egui::Ui, source: &Source, tools: &Tools) {
        let [format, size, frame_rate, quality, codec, sound] = SETTINGS_COLUMNS;
        cell(ui, format, |ui| {
            // 만들 수 없는 형식은 체크를 끈 것으로 보여주고, 고른 값은 기억해 둔다.
            let mut checked = self.active(tools, source);
            let checkbox = egui::Checkbox::new(&mut checked, self.format.label());
            if ui
                .add_enabled(self.available(tools, source), checkbox)
                .on_disabled_hover_text("ffmpeg does not support this format.")
                .changed()
            {
                self.enabled = checked;
            }
        });
        ui.add_enabled_ui(self.active(tools, source), |ui| {
            cell(ui, size, |ui| {
                let sizes = self.format.sizes().iter().map(|size| Choice {
                    value: *size,
                    label: source.size_label(*size),
                    allowed: source.allows_size(*size),
                });
                let current = self.size(source);
                if let Some(size) = choice(ui, "size", current, sizes, "Upscaling not supported.") {
                    self.chosen_size = size;
                }
            });
            cell(ui, frame_rate, |ui| {
                let all = self.format.frame_rates();
                let rates = all.iter().map(|rate| Choice {
                    value: *rate,
                    label: rate.to_string(),
                    allowed: source.allows_frame_rate(all, *rate),
                });
                let current = self.frame_rate(source);
                if let Some(rate) = choice(ui, "fps", current, rates, "Higher FPS not supported.") {
                    self.chosen_frame_rate = rate;
                }
            });
            cell(ui, quality, |ui| {
                let options = QUALITIES.map(|quality| Choice::new(quality, quality_label(quality)));
                if let Some(quality) = &mut self.quality
                    && let Some(picked) = choice(ui, "quality", *quality, options, "")
                {
                    *quality = picked;
                }
            });
            cell(ui, codec, |ui| {
                let dimensions = self.dimensions(source);
                let options = CODECS
                    .into_iter()
                    .filter(|codec| tools.has_codec(*codec, dimensions))
                    .map(|codec| Choice::new(codec, codec_label(codec)));
                if let Some(current) = self.codec(tools, source)
                    && let Some(picked) = choice(ui, "codec", current, options, "")
                {
                    self.chosen_codec = Some(picked);
                }
            });
            cell(ui, sound, |ui| {
                if let Some(sound) = &mut self.sound {
                    ui.checkbox(sound, "");
                }
            });
        });
    }
}

struct Choice<T> {
    value: T,
    label: String,
    allowed: bool,
}

impl<T> Choice<T> {
    fn new(value: T, label: &str) -> Self {
        Self {
            value,
            label: label.to_owned(),
            allowed: true,
        }
    }
}

/// 칸을 채우는 드롭다운. 고를 수 없는 항목에는 `reason`을 보여준다. 새로 고른 값을 돌려준다.
fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    current: T,
    options: impl IntoIterator<Item = Choice<T>>,
    reason: &str,
) -> Option<T> {
    let options: Vec<Choice<T>> = options.into_iter().collect();
    let label = options
        .iter()
        .find(|option| option.value == current)
        .map_or("", |option| option.label.as_str());
    let mut picked = None;
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .selected_text(label)
        .show_ui(ui, |ui| {
            for option in &options {
                let button =
                    egui::Button::selectable(option.value == current, option.label.as_str());
                if ui
                    .add_enabled(option.allowed, button)
                    .on_disabled_hover_text(reason)
                    .clicked()
                {
                    picked = Some(option.value);
                }
            }
        });
    picked
}

/// 폴더 선택 창을 `start`에서 연다.
fn pick_folder(
    ctx: egui::Context,
    window: &eframe::Frame,
    start: Option<&Path>,
) -> Receiver<Option<PathBuf>> {
    let mut dialog = rfd::FileDialog::new();
    if cfg!(windows) {
        // 정하지 않으면 앱과 떨어진 화면 구석에 열리고, 앱 뒤로 숨을 수 있다.
        dialog = dialog.set_parent(window);
    }
    if let Some(start) = start.filter(|start| start.is_dir()) {
        dialog = dialog.set_directory(start);
    }
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(dialog.pick_folder());
        ctx.request_repaint();
    });
    receiver
}

/// 표의 한 칸. 내용과 관계없이 너비가 같아서 줄마다 열이 맞는다.
fn cell(ui: &mut egui::Ui, width: f32, content: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, ROW_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(egui::vec2(width, ROW_HEIGHT));
            content(ui);
        },
    );
}

/// 게임 이름과 녹화를 시작한 때. 같은 날의 다른 영상과 이름이 겹치지 않도록 시각도 넣는다.
fn default_name(recording: &Recording) -> FileName {
    let started = recording
        .started
        .map(|time| time.format(" %Y-%m-%d %H-%M").to_string())
        .unwrap_or_default();
    FileName::new(&format!("{}{started}", recording.game))
}

/// 클립과 형식마다 같은 이름의 파일이 이미 있는지.
#[derive(Default)]
struct ExistingFiles {
    checked_for: Option<(PathBuf, FileName, Instant)>,
    exists: Vec<[bool; 3]>,
}

impl ExistingFiles {
    /// 화면을 그릴 때마다 파일 시스템을 읽지 않도록, 이름이나 폴더가 바뀌었거나 시간이 지났을 때만 확인한다.
    fn update(&mut self, folder: Option<&Path>, name: &FileName, count: usize) {
        let Some(folder) = folder else {
            *self = Self::default();
            return;
        };
        if self.exists.len() == count
            && let Some((checked_folder, checked_name, at)) = &self.checked_for
            && checked_folder == folder
            && checked_name == name
            && at.elapsed() < FILE_CHECK_INTERVAL
        {
            return;
        }
        self.exists = (1..=count)
            .map(|number| {
                FORMATS.map(|format| {
                    folder
                        .join(name.for_clip(number, count, format.extension()))
                        .exists()
                })
            })
            .collect();
        self.checked_for = Some((folder.to_owned(), name.clone(), Instant::now()));
    }

    fn contains(&self, clip: usize, format: usize) -> bool {
        self.exists.get(clip).is_some_and(|exists| exists[format])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    fn source(width: u32, height: u32, frame_rate: f64) -> Source {
        Source {
            resolution: Some((width, height)),
            frame_rate: Some(frame_rate),
        }
    }

    #[test]
    fn finds_existing_files_of_every_format() {
        let folder = test_dir("existing-files");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("boss.02.mp4"), "").unwrap();
        std::fs::write(folder.join("boss.02.gif"), "").unwrap();

        let mut existing = ExistingFiles::default();
        existing.update(Some(&folder), &FileName::new("boss"), 2);
        assert_eq!(existing.exists, [[false; 3], [true, false, true]]);
        existing.update(Some(&folder), &FileName::new("other"), 2);
        assert_eq!(existing.exists, [[false; 3]; 2]);
        existing.update(None, &FileName::new("boss"), 2);
        assert!(!existing.contains(1, 0));
        std::fs::write(folder.join("boss.webp"), "").unwrap();
        existing.update(Some(&folder), &FileName::new("boss"), 1);
        assert_eq!(existing.exists, [[false, true, false]]);
    }

    #[test]
    fn sizes_do_not_exceed_the_recording() {
        let [mut mp4, webp, _] = SaveDialog::with_tools(Tools::Missing).settings;
        mp4.chosen_size = Size::Height(1440);
        assert_eq!(mp4.size(&source(3840, 2160, 60.0)), Size::Height(1440));
        assert_eq!(mp4.size(&source(1920, 1080, 60.0)), Size::Original);
        assert_eq!(mp4.size(&Source::default()), Size::Height(1440));
        assert!(source(3840, 2160, 60.0).allows_size(Size::Height(2160)));
        assert_eq!(webp.size(&source(720, 480, 60.0)), Size::Width(640));
        assert_eq!(webp.size(&source(400, 300, 60.0)), Size::Width(500));
    }

    #[test]
    fn unusable_codecs_and_formats_are_not_used() {
        let nvidia = Encoder::Nvidia(Codec::H265);
        let tools = Tools::Ready(Ffmpeg::with_encoders(&[nvidia]));
        let [mp4, webp, _] = SaveDialog::with_tools(Tools::Missing).settings;
        let source = Source::default();
        assert_eq!(mp4.codec(&tools, &source), Some(Codec::H265));
        assert!(mp4.active(&tools, &source) && !webp.active(&tools, &source));
        let none = Tools::Ready(Ffmpeg::with_encoders(&[]));
        assert_eq!(mp4.codec(&none, &source), None);
        assert!(!mp4.active(&none, &source));
    }

    #[test]
    fn keeps_recorded_frames_unless_the_rate_is_lowered() {
        let tools = Tools::Ready(Ffmpeg::with_encoders(&[Encoder::Cpu(Codec::H264)]));
        let [mut mp4, _, gif] = SaveDialog::with_tools(Tools::Missing).settings;
        let span = Span {
            recording_start: 0.0,
            start: 0.0,
            length: 1.0,
        };
        let rate = |settings: &Settings, source_rate| {
            settings
                .output(
                    &tools,
                    &source(3840, 2160, source_rate),
                    span,
                    PathBuf::new(),
                    false,
                )
                .unwrap()
                .frame_rate
        };
        assert_eq!(rate(&mp4, 61.0), None);
        assert_eq!(rate(&mp4, 120.0), Some(60));
        mp4.chosen_frame_rate = 30;
        assert_eq!(rate(&mp4, 61.0), Some(30));
        assert_eq!(rate(&gif, 61.0), Some(12));
    }

    #[test]
    fn warns_when_wide_h264_is_slow() {
        let gpu = CODECS.map(Encoder::Nvidia);
        let cpu = CODECS.map(Encoder::Cpu);
        let tools = Tools::Ready(Ffmpeg::with_encoders(&[gpu, cpu].concat()));
        let wide = source(5120, 1440, 60.0);
        let [mut mp4, _, _] = SaveDialog::with_tools(Tools::Missing).settings;
        assert!(mp4.slow_h264(&tools, &wide));
        assert!(!mp4.slow_h264(&tools, &source(3440, 1440, 60.0)));
        assert!(!mp4.slow_h264(&Tools::Ready(Ffmpeg::with_encoders(&cpu)), &wide));
        mp4.chosen_size = Size::Height(1080);
        assert!(!mp4.slow_h264(&tools, &wide));
        mp4.chosen_size = Size::Original;
        mp4.chosen_codec = Some(Codec::H265);
        assert!(!mp4.slow_h264(&tools, &wide));
        mp4.chosen_codec = Some(Codec::H264);
        mp4.enabled = false;
        assert!(!mp4.slow_h264(&tools, &wide));
    }

    #[test]
    fn dimensions_keep_the_aspect_ratio() {
        let wide = source(3440, 1440, 60.0);
        assert_eq!(wide.dimensions(Size::Original), (3440, 1440));
        assert_eq!(wide.dimensions(Size::Height(1080)), (2580, 1080));
        assert_eq!(wide.dimensions(Size::Width(800)), (800, 334));
    }

    #[test]
    fn only_mp4_is_checked_when_opened() {
        let mut dialog = SaveDialog::with_tools(Tools::Missing);
        let enabled = |dialog: &SaveDialog| dialog.settings.each_ref().map(|s| s.enabled);
        dialog.open(1, None);
        assert_eq!(enabled(&dialog), [true, false, false]);
        for settings in &mut dialog.settings {
            settings.enabled = !settings.enabled;
        }
        dialog.settings[0].chosen_frame_rate = 30;
        dialog.open(1, None);
        assert_eq!(enabled(&dialog), [true, false, false]);
        assert_eq!(dialog.settings[0].chosen_frame_rate, 30);
    }

    #[test]
    fn frame_rates_keep_every_recorded_frame() {
        let [mp4, webp, _] = SaveDialog::with_tools(Tools::Missing).settings;
        assert_eq!(mp4.frame_rate(&source(1, 1, 60.0)), 60);
        assert_eq!(mp4.frame_rate(&source(1, 1, 45.0)), 60);
        assert_eq!(mp4.frame_rate(&source(1, 1, 31.0)), 30);
        assert_eq!(webp.frame_rate(&source(1, 1, 60.0)), 24);
        assert_eq!(webp.frame_rate(&source(1, 1, 15.0)), 15);
        assert_eq!(mp4.frame_rate(&Source::default()), 60);
    }
}
