//! The dialog for choosing how clips are saved.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::egui::text::CCursorRange;

use crate::save::export::{Export, Kind, Output, Size, Span, Status};
use crate::save::ffmpeg::{CODECS, Codec, Encoder, Ffmpeg, Quality};
use crate::save::file_name::{self, FileName};
use crate::save::output_config::{gif, mp4, webp};
use crate::translation::tr;
use crate::ui::confirm::Confirm;
use crate::ui::dialog;
use crate::video::recording::Recording;

/// Format of a saved file. WebP and GIF are animated images that repeat without sound.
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

    /// Whether it is checked each time the dialog opens.
    fn checked(self) -> bool {
        match self {
            Format::Mp4 => mp4::CHECKED,
            Format::WebP => webp::CHECKED,
            Format::Gif => gif::CHECKED,
        }
    }

    /// Largest first.
    fn sizes(self) -> &'static [Size] {
        match self {
            Format::Mp4 => mp4::SIZES,
            Format::WebP => webp::SIZES,
            Format::Gif => gif::SIZES,
        }
    }

    /// Highest first.
    fn frame_rates(self) -> &'static [u32] {
        match self {
            Format::Mp4 => mp4::FRAME_RATES,
            Format::WebP => webp::FRAME_RATES,
            Format::Gif => gif::FRAME_RATES,
        }
    }
}

const QUALITIES: [Quality; 3] = [Quality::High, Quality::Medium, Quality::Low];

fn quality_label(quality: Quality) -> &'static str {
    match quality {
        Quality::High => tr().high,
        Quality::Medium => tr().medium,
        Quality::Low => tr().low,
    }
}

fn codec_name(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "H.264",
        Codec::H265 => "H.265",
        Codec::Av1 => "AV1",
    }
}

/// What is known about the open video. Unknown values are `None`.
#[derive(Debug, Clone, Copy, Default)]
struct Source {
    /// Width and height in pixels.
    resolution: Option<(u32, u32)>,
    frame_rate: Option<f64>,
}

impl Source {
    /// Whether this size is not larger than the source.
    fn allows_size(&self, size: Size) -> bool {
        self.resolution
            .is_none_or(|(source_width, source_height)| match size {
                Size::Original => true,
                Size::Width(width) => width <= source_width,
                Size::Height(height) => height <= source_height,
            })
    }

    /// A rate is needlessly high if the next lower one can already hold every frame of the source.
    ///
    /// `rates` is sorted from the highest.
    fn allows_frame_rate(&self, rates: &[u32], rate: u32) -> bool {
        let lower = rates.iter().find(|other| **other < rate);
        match (self.frame_rate, lower) {
            (Some(source), Some(lower)) => f64::from(*lower) * 1.05 < source,
            _ => true,
        }
    }

    /// Width and height in pixels of a video saved at this size.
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
            (Size::Original, resolution) => {
                (tr().original_size)(resolution.map(|(_, height)| height))
            }
            (Size::Height(2160), _) => "2160p (4K)".to_owned(),
            (Size::Height(height), _) => format!("{height}p"),
            (Size::Width(width), _) => width.to_string(),
        }
    }
}

/// Settings of one format. Settings the format does not have are `None`.
struct Settings {
    format: Format,
    enabled: bool,
    /// The size chosen by the user. The size in use is [`Settings::size`].
    chosen_size: Size,
    /// The FPS chosen by the user. The FPS in use is [`Settings::frame_rate`].
    chosen_frame_rate: u32,
    quality: Option<Quality>,
    /// The codec chosen by the user. The codec in use is [`Settings::codec`].
    chosen_codec: Option<Codec>,
    sound: Option<bool>,
}

impl Settings {
    fn new(format: Format) -> Self {
        let enabled = format.checked();
        match format {
            Format::Mp4 => Self {
                format,
                enabled,
                chosen_size: mp4::DEFAULT_SIZE,
                chosen_frame_rate: mp4::DEFAULT_FRAME_RATE,
                quality: Some(mp4::DEFAULT_QUALITY),
                chosen_codec: Some(mp4::DEFAULT_CODEC),
                sound: Some(mp4::DEFAULT_SOUND),
            },
            Format::WebP => Self {
                format,
                enabled,
                chosen_size: webp::DEFAULT_SIZE,
                chosen_frame_rate: webp::DEFAULT_FRAME_RATE,
                quality: Some(webp::DEFAULT_QUALITY),
                chosen_codec: None,
                sound: None,
            },
            Format::Gif => Self {
                format,
                enabled,
                chosen_size: gif::DEFAULT_SIZE,
                chosen_frame_rate: gif::DEFAULT_FRAME_RATE,
                quality: None,
                chosen_codec: None,
                sound: None,
            },
        }
    }

    /// If the chosen size is larger than the source, the largest size that is not.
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

    /// If the chosen codec does not work on this PC, the first one that does.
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

    /// Whether this PC can make this format.
    fn available(&self, tools: &Tools, source: &Source) -> bool {
        match self.format {
            Format::Mp4 => self.codec(tools, source).is_some(),
            Format::WebP => tools.ready().is_none_or(Ffmpeg::has_webp),
            Format::Gif => tools.ready().is_none_or(Ffmpeg::has_gif),
        }
    }

    /// Whether it is checked and this PC can make it.
    fn active(&self, tools: &Tools, source: &Source) -> bool {
        self.enabled && self.available(tools, source)
    }

    /// Whether it will be saved on the CPU although H.265 could be saved on the GPU.
    fn slow_h264(&self, tools: &Tools, source: &Source) -> bool {
        let dimensions = self.dimensions(source);
        self.active(tools, source)
            && self.codec(tools, source) == Some(Codec::H264)
            && tools.ready().is_some_and(|ffmpeg| {
                ffmpeg.size_needs_cpu(Codec::H264, dimensions)
                    && (ffmpeg.encoder(Codec::H265, dimensions)).is_some_and(Encoder::on_gpu)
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
        // An MP4 that does not need fewer frames for the chosen FPS keeps all frames of the video.
        // The time between frames varies, so a fixed rate would drop some and repeat others.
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

/// The ffmpeg used for saving.
pub enum Tools {
    /// The app has just started and is finding out which encoders work.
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

    /// The name of a codec and where it is encoded, once that is known.
    fn codec_label(&self, codec: Codec, dimensions: (u32, u32)) -> String {
        let name = codec_name(codec);
        let encoder = (self.ready()).and_then(|ffmpeg| ffmpeg.encoder(codec, dimensions));
        match encoder {
            Some(encoder) if encoder.on_gpu() => format!("{name} (GPU)"),
            Some(_) => format!("{name} (CPU)"),
            None => name.to_owned(),
        }
    }

    /// Until this is known, everything is treated as available.
    fn has_codec(&self, codec: Codec, dimensions: (u32, u32)) -> bool {
        self.ready()
            .is_none_or(|ffmpeg| ffmpeg.encoder(codec, dimensions).is_some())
    }
}

/// Saving in progress or finished.
struct Saving {
    export: Export,
    /// Clip and format of each file, in the same order as [`Export::statuses`].
    files: Vec<(usize, usize)>,
    /// The statuses for this pass.
    statuses: Vec<Status>,
}

impl Saving {
    fn finished(&self) -> bool {
        !self
            .statuses
            .iter()
            .any(|status| matches!(status, Status::Waiting | Status::Running(_)))
    }

    /// Overall progress.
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

/// One row of the clip table.
pub struct ClipRow {
    /// Start, end and length.
    pub text: [String; 3],
    pub span: Span,
}

const ROW_HEIGHT: f32 = 24.0;
/// For replacing and failing.
const ALERT_COLOR: egui::Color32 = egui::Color32::from_rgb(235, 100, 100);
const DONE_COLOR: egui::Color32 = egui::Color32::from_rgb(110, 200, 120);

/// Widths of the dialog and its cells. Longer texts make them wider.
struct Widths {
    window: f32,
    /// `Name` and `Folder`.
    label: f32,
    /// The field for the name.
    field: f32,
    change_folder: f32,
    /// Format, size, FPS, quality, codec and sound.
    settings: [f32; 6],
    /// Clip, start, end, length and the three formats.
    clips: [f32; 7],
}

impl Widths {
    fn new(ui: &egui::Ui) -> Self {
        let font = egui::TextStyle::Body.resolve(ui.style());
        // The largest of `least` and the width of each text plus `extra`.
        let fit = |least: f32, extra: f32, texts: &[&str]| {
            let widths = texts.iter().map(|text| {
                let color = egui::Color32::PLACEHOLDER;
                let text = (ui.painter()).layout_no_wrap((*text).to_owned(), font.clone(), color);
                (text.size().x + extra).ceil()
            });
            widths.fold(least, f32::max)
        };
        let spacing = ui.spacing();
        let gap = spacing.item_spacing.x;
        let button = spacing.button_padding.x * 2.0;
        // The box of a checkbox or the arrow of a drop-down.
        let icon = spacing.icon_width + spacing.icon_spacing;
        let tr = tr();

        let settings = [
            fit(80.0, 0.0, &[tr.format]),
            fit(
                fit(150.0, 0.0, &[tr.size]),
                icon + button,
                &[&(tr.original_size)(Some(2160))],
            ),
            fit(70.0, 0.0, &[tr.frame_rate]),
            fit(
                fit(100.0, 0.0, &[tr.quality]),
                icon + button,
                &[tr.high, tr.medium, tr.low],
            ),
            fit(140.0, 0.0, &[tr.codec]),
            fit(50.0, 0.0, &[tr.sound]),
        ];
        let status = [
            tr.will_save,
            tr.will_replace,
            tr.waiting,
            tr.done,
            tr.failed,
            tr.canceled,
        ];
        let file = fit(70.0, 0.0, &status);
        let clips = [
            fit(80.0, icon, &[tr.clip_number]),
            fit(100.0, 0.0, &[tr.start]),
            fit(100.0, 0.0, &[tr.end]),
            fit(80.0, 0.0, &[tr.length]),
            file,
            file,
            file,
        ];
        let buttons = fit(dialog::BUTTON_WIDTH, button, &[tr.cancel])
            + fit(SAVE_WIDTH, button, &[&(tr.save_files)(30)])
            + fit(0.0, 0.0, &[tr.slow_h264, tr.ffmpeg_not_found]);

        let row = |columns: &[f32]| columns.iter().sum::<f32>() + gap * (columns.len() - 1) as f32;
        let window = [row(&settings), row(&clips), buttons + gap * 2.0]
            .into_iter()
            .fold(650.0, f32::max);
        let label = fit(50.0, 0.0, &[tr.name, tr.folder]);
        Self {
            window,
            label,
            field: window - label - gap,
            change_folder: fit(80.0, button, &[tr.change_folder]),
            settings,
            clips,
        }
    }
}

/// Least width of the save button.
const SAVE_WIDTH: f32 = 120.0;

/// How often to check again for files with the same name.
const FILE_CHECK_INTERVAL: Duration = Duration::from_secs(1);

pub struct SaveDialog {
    open: bool,
    /// `session.mpd` of the open video.
    recording: PathBuf,
    source: Source,
    /// File names of the videos opened in this run.
    names: HashMap<PathBuf, FileName>,
    /// The name suggested for the open video.
    default_name: FileName,
    /// Whether the name field had keyboard focus before the mouse was pressed.
    name_focused: bool,
    /// Whether to save each clip.
    checked: Vec<bool>,
    existing: ExistingFiles,
    settings: [Settings; 3],
    /// The folder chosen by the user. Until then, the folder set in Steam is used.
    folder: Option<PathBuf>,
    /// Used if no folder is set in Steam.
    system_folder: Option<PathBuf>,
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
            default_name: FileName::default(),
            name_focused: false,
            checked: Vec::new(),
            existing: ExistingFiles::default(),
            settings: FORMATS.map(Settings::new),
            folder: None,
            system_folder: None,
            folder_dialog: None,
            confirm: Confirm::default(),
            tools,
            saving: None,
        }
    }

    /// Cancels saving when the app closes.
    pub fn shutdown(&mut self) {
        self.saving = None;
    }

    pub fn set_recording(&mut self, recording: &Recording) {
        self.recording = recording.manifest.clone();
        self.source = Source {
            resolution: recording.resolution,
            frame_rate: None,
        };
        self.default_name = default_name(recording);
        self.names
            .entry(recording.manifest.clone())
            .or_insert_with(|| self.default_name.clone());
    }

    /// The name suggested for files saved from the open video.
    pub fn default_name(&self) -> &str {
        self.default_name.trimmed()
    }

    /// The folder where files are saved.
    pub fn folder(&self, steam_folder: Option<PathBuf>) -> Option<PathBuf> {
        (self.folder.clone())
            .or(steam_folder)
            .or_else(system_folder)
    }

    pub fn tools(&mut self) -> &Tools {
        self.tools.poll();
        &self.tools
    }

    pub fn open(&mut self, clip_count: usize, frame_rate: Option<f64>) {
        self.open = true;
        for settings in &mut self.settings {
            settings.enabled = settings.format.checked();
        }
        self.source.frame_rate = frame_rate;
        self.checked = vec![true; clip_count];
        self.existing = ExistingFiles::default();
        self.name_focused = false;
        self.system_folder = system_folder();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        window: &eframe::Frame,
        clips: &[ClipRow],
        steam_folder: Option<PathBuf>,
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

        let folder = (self.folder.clone())
            .or(steam_folder)
            .or_else(|| self.system_folder.clone());
        let modal = dialog::modal(ctx, "save", |ui| {
            let widths = Widths::new(ui);
            ui.set_width(widths.window);
            ui.heading(tr().save);
            ui.add_space(8.0);
            ui.add_enabled_ui(self.saving.is_none(), |ui| {
                self.name_row(ui, &widths);
                self.folder_row(ui, &widths, window, folder.as_deref());
                ui.add_space(10.0);
                self.settings_table(ui, &widths);
            });
            ui.separator();
            self.clip_table(ui, &widths, clips, folder.as_deref());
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

    fn name_row(&mut self, ui: &mut egui::Ui, widths: &Widths) {
        let name = self.names.entry(self.recording.clone()).or_default();
        ui.horizontal(|ui| {
            cell(ui, widths.label, |ui| {
                ui.label(tr().name);
            });
            let mut output = egui::TextEdit::singleline(name)
                .desired_width(widths.field)
                .hint_text(tr().enter_name)
                .show(ui);
            // The first click selects everything, so that a new name can be typed right away.
            // Another click places the cursor, and a drag selects only that part.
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
            cell(ui, widths.label, |_| {});
            self.file_names(ui, widths);
        });
    }

    /// The name of the first file and how many more there are. With no files to save, it only takes
    /// up the space.
    fn file_names(&self, ui: &mut egui::Ui, widths: &Widths) {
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
            ending += &(tr().and_more)(files.len() - 1);
        }

        // If the name is long, shorten only the name and show all of the ending.
        let font = egui::TextStyle::Body.resolve(ui.style());
        let color = ui.visuals().weak_text_color();
        let painter = ui.painter();
        let ending = painter.layout_no_wrap(ending, font.clone(), color);
        let name = name.trimmed().to_owned();
        let mut job = egui::text::LayoutJob::simple_singleline(name, font, color);
        let room = (widths.field - ending.size().x).max(0.0);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let name = painter.layout_job(job);
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add(egui::Label::new(name).show_tooltip_when_elided(false));
        ui.label(ending);
    }

    fn folder_row(
        &mut self,
        ui: &mut egui::Ui,
        widths: &Widths,
        window: &eframe::Frame,
        folder: Option<&Path>,
    ) {
        ui.horizontal(|ui| {
            cell(ui, widths.label, |ui| {
                ui.label(tr().folder);
            });
            let text = folder.map_or_else(String::new, |folder| folder.display().to_string());
            let button_width = widths.change_folder;
            cell(
                ui,
                widths.field - button_width - ui.spacing().item_spacing.x,
                |ui| {
                    ui.add(egui::Label::new(&text).truncate())
                        .on_hover_text(&text);
                },
            );
            let change =
                egui::Button::new(tr().change_folder).min_size(egui::vec2(button_width, 0.0));
            if ui
                .add_enabled(self.folder_dialog.is_none(), change)
                .clicked()
            {
                self.folder_dialog =
                    Some(dialog::pick_folder(ui.ctx().clone(), window, None, folder));
            }
        });
    }

    fn settings_table(&mut self, ui: &mut egui::Ui, widths: &Widths) {
        ui.horizontal(|ui| {
            let tr = tr();
            let titles = [
                tr.format,
                tr.size,
                tr.frame_rate,
                tr.quality,
                tr.codec,
                tr.sound,
            ];
            for (title, width) in titles.into_iter().zip(widths.settings) {
                cell(ui, width, |ui| {
                    ui.weak(title);
                });
            }
        });
        for settings in &mut self.settings {
            ui.push_id(settings.format.label(), |ui| {
                ui.horizontal(|ui| settings.show(ui, widths, &self.source, &self.tools));
            });
        }
    }

    fn clip_table(
        &mut self,
        ui: &mut egui::Ui,
        widths: &Widths,
        clips: &[ClipRow],
        folder: Option<&Path>,
    ) {
        self.checked.resize(clips.len(), true);
        if let Some(name) = self.names.get(&self.recording) {
            self.existing.update(folder, name, clips.len());
        }

        let count = self.checked.iter().filter(|checked| **checked).count();
        let mut all = count == clips.len();
        let some = count > 0 && !all;
        let [clip_width, info_widths @ .., _, _, _] = widths.clips;
        let [.., mp4_width, webp_width, gif_width] = widths.clips;
        let format_widths = [mp4_width, webp_width, gif_width];
        let editable = self.saving.is_none();
        ui.horizontal(|ui| {
            cell(ui, clip_width, |ui| {
                let title = egui::RichText::new(tr().clip_number).weak();
                let checkbox = egui::Checkbox::new(&mut all, title).indeterminate(some);
                if ui.add_enabled(editable, checkbox).changed() {
                    // Clicking while only some are checked checks all.
                    self.checked.fill(some || all);
                }
            });
            let titles = [tr().start, tr().end, tr().length]
                .into_iter()
                .chain(FORMATS.map(Format::label));
            for (title, width) in titles.zip(info_widths.into_iter().chain(format_widths)) {
                cell(ui, width, |ui| {
                    ui.weak(title);
                });
            }
        });

        // In a small window, make the list shorter and scroll it, so that the settings and buttons
        // around it stay visible.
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

    /// Shows what will happen to the file before saving, and the progress after saving has started.
    fn file_cell(&self, ui: &mut egui::Ui, clip: usize, format: usize) {
        if let Some(saving) = &self.saving {
            match saving.status(clip, format) {
                None => ui.weak("-"),
                Some(Status::Waiting) => ui.weak(tr().waiting),
                Some(Status::Running(progress)) => {
                    ui.label(format!("{:.0}%", (progress * 100.0).floor()))
                }
                Some(Status::Done) => ui.colored_label(DONE_COLOR, tr().done),
                Some(Status::Failed(message)) => ui
                    .colored_label(ALERT_COLOR, tr().failed)
                    .on_hover_text(message),
                Some(Status::Canceled) => ui.weak(tr().canceled),
            };
            return;
        }
        match self.outcome(clip, format) {
            None => ui.weak("-"),
            Some(Outcome::Save) => ui.label(tr().will_save),
            Some(Outcome::Replace) => ui.colored_label(ALERT_COLOR, tr().will_replace),
        };
    }

    /// What saving does to the file of this clip and format. `None` if it is not saved.
    fn outcome(&self, clip: usize, format: usize) -> Option<Outcome> {
        if !self.checked[clip] || !self.settings[format].active(&self.tools, &self.source) {
            None
        } else if self.existing.contains(clip, format) {
            Some(Outcome::Replace)
        } else {
            Some(Outcome::Save)
        }
    }

    /// Clip, format and outcome of each file to save.
    fn files(&self) -> Vec<(usize, usize, Outcome)> {
        (0..self.checked.len())
            .flat_map(|clip| (0..FORMATS.len()).map(move |format| (clip, format)))
            .filter_map(|(clip, format)| Some((clip, format, self.outcome(clip, format)?)))
            .collect()
    }

    /// Returns `true` when `Cancel` is pressed.
    fn buttons(&mut self, ui: &mut egui::Ui, clips: &[ClipRow], folder: Option<&Path>) -> bool {
        let files = self.files();
        let has_name = self
            .names
            .get(&self.recording)
            .is_some_and(|name| !name.is_empty());

        let mut cancel = false;
        ui.horizontal(|ui| {
            cancel = ui.add(dialog::button(tr().cancel)).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let enabled = !files.is_empty()
                    && has_name
                    && folder.is_some()
                    && self.tools.ready().is_some();
                let label = (tr().save_files)(files.len());
                let replaces = files
                    .iter()
                    .any(|(_, _, outcome)| *outcome == Outcome::Replace);
                if self.confirm.button(
                    ui,
                    &label,
                    egui::vec2(SAVE_WIDTH, 26.0),
                    enabled,
                    replaces,
                    false,
                ) && let Some(folder) = folder
                {
                    self.save(ui.ctx(), &files, clips, folder);
                }
                if matches!(self.tools, Tools::Missing) {
                    ui.colored_label(ALERT_COLOR, tr().ffmpeg_not_found);
                } else if self
                    .settings
                    .iter()
                    .any(|settings| settings.slow_h264(&self.tools, &self.source))
                {
                    ui.label(tr().slow_h264);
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

    /// The row of buttons after saving has started. Returns `true` when `Close` is pressed.
    fn progress(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(saving) = &self.saving else {
            return false;
        };
        let done = saving.count(|status| *status == Status::Done);
        let mut close = false;
        ui.horizontal(|ui| {
            if saving.finished() {
                close = ui.add(dialog::button(tr().close)).clicked();
                let failed = saving.count(|status| matches!(status, Status::Failed(_)));
                ui.label((tr().saved_files)(done));
                if failed > 0 {
                    ui.colored_label(ALERT_COLOR, (tr().failed_files)(failed));
                } else if done < saving.statuses.len() {
                    ui.label(tr().saving_canceled);
                }
            } else {
                if ui.add(dialog::button(tr().cancel)).clicked() {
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

#[derive(Debug, Clone, Copy, PartialEq)]
enum Outcome {
    /// Saves a new file.
    Save,
    /// Replaces an existing file.
    Replace,
}

impl Settings {
    fn show(&mut self, ui: &mut egui::Ui, widths: &Widths, source: &Source, tools: &Tools) {
        let [format, size, frame_rate, quality, codec, sound] = widths.settings;
        cell(ui, format, |ui| {
            // A format that cannot be made is shown unchecked, and the user's choice is remembered.
            let mut checked = self.active(tools, source);
            let checkbox = egui::Checkbox::new(&mut checked, self.format.label());
            if ui
                .add_enabled(self.available(tools, source), checkbox)
                .on_disabled_hover_text(tr().format_not_supported)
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
                if let Some(size) = choice(ui, "size", current, sizes, tr().no_upscaling) {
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
                if let Some(rate) = choice(ui, "fps", current, rates, tr().no_higher_frame_rate) {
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
                    .map(|codec| Choice::new(codec, &tools.codec_label(codec, dimensions)));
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

/// A drop-down that fills its cell. Options that cannot be chosen show `reason`. Returns the newly
/// chosen value.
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

/// One cell of a table. The width does not depend on the content, so columns line up across rows.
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

/// The folder for videos of the system, or the home folder.
fn system_folder() -> Option<PathBuf> {
    dirs::video_dir()
        .filter(|folder| folder.is_dir())
        .or_else(dirs::home_dir)
}

/// The game name and when the recording started. The time keeps names apart from other videos of
/// the same day.
fn default_name(recording: &Recording) -> FileName {
    let started = recording
        .started
        .as_ref()
        .map(|time| time.strftime(" %Y-%m-%d %H-%M").to_string())
        .unwrap_or_default();
    FileName::new(&format!("{}{started}", recording.game))
}

/// Whether there is already a file with the same name for each clip and format.
#[derive(Default)]
struct ExistingFiles {
    checked_for: Option<(PathBuf, FileName, Instant)>,
    exists: Vec<[bool; 3]>,
}

impl ExistingFiles {
    /// Checks only when the name or folder changed or some time has passed, so that the file system
    /// is not read on every pass.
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
        let [mut mp4, mut webp, _] = FORMATS.map(Settings::new);
        mp4.chosen_size = Size::Height(1440);
        assert_eq!(mp4.size(&source(3840, 2160, 60.0)), Size::Height(1440));
        assert_eq!(mp4.size(&source(1920, 1080, 60.0)), Size::Original);
        assert_eq!(mp4.size(&Source::default()), Size::Height(1440));
        assert!(source(3840, 2160, 60.0).allows_size(Size::Height(2160)));
        let [
            largest @ Size::Width(_),
            next @ Size::Width(width),
            ..,
            smallest,
        ] = webp::SIZES
        else {
            panic!("WebP needs more sizes");
        };
        webp.chosen_size = *largest;
        assert_eq!(webp.size(&source(*width, 480, 60.0)), *next);
        assert_eq!(webp.size(&source(1, 1, 60.0)), *smallest);
    }

    #[test]
    fn unusable_codecs_and_formats_are_not_used() {
        let nvidia = Encoder::Nvidia(Codec::H265);
        let tools = Tools::Ready(Ffmpeg::with_encoders(&[nvidia]));
        let [mut mp4, mut webp, _] = FORMATS.map(Settings::new);
        (mp4.enabled, webp.enabled) = (true, false);
        mp4.chosen_codec = Some(Codec::H264);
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
        let [mut mp4, _, gif] = FORMATS.map(Settings::new);
        mp4.chosen_frame_rate = 60;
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
        assert_eq!(rate(&gif, 61.0), Some(gif::DEFAULT_FRAME_RATE));
    }

    #[test]
    fn warns_when_wide_h264_is_slow() {
        let gpu = CODECS.map(Encoder::Nvidia);
        let cpu = CODECS.map(Encoder::Cpu);
        let tools = Tools::Ready(Ffmpeg::with_encoders(&[gpu, cpu].concat()));
        let wide = source(5120, 1440, 60.0);
        let mut mp4 = Settings::new(Format::Mp4);
        mp4.enabled = true;
        mp4.chosen_size = Size::Original;
        mp4.chosen_codec = Some(Codec::H264);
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
    fn codec_labels_show_where_it_is_encoded() {
        let gpu = CODECS.map(Encoder::Nvidia);
        let cpu = CODECS.map(Encoder::Cpu);
        let both = Tools::Ready(Ffmpeg::with_encoders(&[gpu, cpu].concat()));
        assert_eq!(both.codec_label(Codec::H264, (3840, 2160)), "H.264 (GPU)");
        assert_eq!(both.codec_label(Codec::H264, (5120, 1440)), "H.264 (CPU)");
        assert_eq!(both.codec_label(Codec::H265, (5120, 1440)), "H.265 (GPU)");
        let cpu = Tools::Ready(Ffmpeg::with_encoders(&cpu));
        assert_eq!(cpu.codec_label(Codec::Av1, (3840, 2160)), "AV1 (CPU)");
        assert_eq!(Tools::Missing.codec_label(Codec::Av1, (3840, 2160)), "AV1");
    }

    #[test]
    fn dimensions_keep_the_aspect_ratio() {
        let wide = source(3440, 1440, 60.0);
        assert_eq!(wide.dimensions(Size::Original), (3440, 1440));
        assert_eq!(wide.dimensions(Size::Height(1080)), (2580, 1080));
        assert_eq!(wide.dimensions(Size::Width(800)), (800, 334));
    }

    #[test]
    fn opening_resets_only_which_formats_are_checked() {
        let mut dialog = SaveDialog::with_tools(Tools::Missing);
        let enabled = |dialog: &SaveDialog| dialog.settings.each_ref().map(|s| s.enabled);
        dialog.open(1, None);
        assert_eq!(enabled(&dialog), FORMATS.map(Format::checked));
        for settings in &mut dialog.settings {
            settings.enabled = !settings.enabled;
        }
        dialog.settings[0].chosen_frame_rate = 30;
        dialog.open(1, None);
        assert_eq!(enabled(&dialog), FORMATS.map(Format::checked));
        assert_eq!(dialog.settings[0].chosen_frame_rate, 30);
    }

    #[test]
    fn frame_rates_keep_every_recorded_frame() {
        let [mut mp4, mut webp, _] = FORMATS.map(Settings::new);
        (mp4.chosen_frame_rate, webp.chosen_frame_rate) = (60, 24);
        assert_eq!(mp4.frame_rate(&source(1, 1, 60.0)), 60);
        assert_eq!(mp4.frame_rate(&source(1, 1, 45.0)), 60);
        assert_eq!(mp4.frame_rate(&source(1, 1, 31.0)), 30);
        assert_eq!(webp.frame_rate(&source(1, 1, 60.0)), 24);
        assert_eq!(webp.frame_rate(&source(1, 1, 15.0)), 15);
        assert_eq!(mp4.frame_rate(&Source::default()), 60);
    }
}
