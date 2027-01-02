//! Loads the video list and shows it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;

use crate::steam::{self, Account};
use crate::translation::tr;
use crate::video::recording::{self, Kind, Recording};

const THUMBNAIL_SIZE: egui::Vec2 = egui::vec2(128.0, 72.0);

enum Loaded {
    Accounts(Vec<Account>),
    Recordings(Vec<Recording>),
    /// Why no videos were found.
    Nothing(&'static str),
    Thumbnail(PathBuf, egui::ColorImage),
}

/// What the user changed in the list.
pub enum Change {
    Open(Recording),
    /// The open video is not in the list of the newly selected game, account or folder.
    Close,
}

/// Where to read the list from.
#[derive(Clone, PartialEq)]
enum Source {
    /// The account used most recently.
    LatestAccount,
    Account(u64),
    /// A folder chosen by the user.
    Folder(PathBuf),
}

pub struct Library {
    source: Source,
    /// The account to go back to from a chosen folder.
    account_source: Source,
    accounts: Vec<Account>,
    /// `None` while loading.
    recordings: Option<Vec<Recording>>,
    /// The reason to show when there are no videos.
    nothing: &'static str,
    /// Games that have videos, and how many. The most recently recorded game comes first.
    games: Vec<(String, usize)>,
    /// Show only videos of this game. `None` shows all.
    game: Option<String>,
    thumbnails: HashMap<PathBuf, egui::TextureHandle>,
    incoming: Receiver<Loaded>,
    selected: Option<PathBuf>,
    /// Whether the list was read again and this has not been reported yet.
    loaded: bool,
    /// Whether the account or folder was changed and its list has not arrived yet.
    source_changed: bool,
    /// Whether to scroll the list to the open video.
    reveal: bool,
}

impl Library {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut library = Self {
            source: Source::LatestAccount,
            account_source: Source::LatestAccount,
            accounts: Vec::new(),
            recordings: None,
            nothing: "",
            games: Vec::new(),
            game: None,
            thumbnails: HashMap::new(),
            incoming: channel().1,
            selected: None,
            loaded: false,
            source_changed: false,
            reveal: false,
        };
        library.reload(ctx);
        library
    }

    /// Reads the list again.
    pub fn reload(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = channel();
        self.incoming = receiver;
        self.recordings = None;
        let (source, ctx) = (self.source.clone(), ctx.clone());
        std::thread::spawn(move || load(source, sender, ctx));
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(loaded) = self.incoming.try_recv() {
            match loaded {
                Loaded::Accounts(accounts) => self.accounts = accounts,
                Loaded::Recordings(recordings) => {
                    self.games = count_games(&recordings);
                    if !self
                        .games
                        .iter()
                        .any(|(name, _)| Some(name) == self.game.as_ref())
                    {
                        self.game = None;
                    }
                    self.recordings = Some(recordings);
                    self.loaded = true;
                }
                Loaded::Nothing(reason) => self.nothing = reason,
                Loaded::Thumbnail(path, image) => {
                    let name = path.to_string_lossy().into_owned();
                    let texture = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
                    self.thumbnails.insert(path, texture);
                }
            }
        }
    }

    fn account(&self) -> Option<&Account> {
        match self.account_source {
            Source::Account(id) => self.accounts.iter().find(|account| account.id == id),
            _ => self.accounts.first(),
        }
    }

    /// The folder for exported videos, as set in Steam for the current account.
    pub fn export_dir(&self) -> Option<PathBuf> {
        self.account()?.export_dir.clone()
    }

    /// The Steam folder the current account belongs to.
    pub fn steam_dir(&self) -> Option<PathBuf> {
        Some(self.account()?.steam.clone())
    }

    /// Returns `true` once after the list was read again.
    pub fn take_loaded(&mut self) -> bool {
        std::mem::take(&mut self.loaded)
    }

    pub fn find(&self, manifest: &Path) -> Option<&Recording> {
        let mut recordings = self.recordings.iter().flatten();
        recordings.find(|recording| recording.manifest == manifest)
    }

    pub fn deselect(&mut self) {
        self.selected = None;
    }

    /// Whether `manifest` is in the list of the selected game.
    fn lists(&self, manifest: &Path) -> bool {
        self.find(manifest).is_some_and(|recording| {
            let game = self.game.as_ref();
            game.is_none_or(|game| *game == recording.game)
        })
    }

    /// Draws the list.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<Change> {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);

        let mut game_changed = false;
        ui.horizontal(|ui| {
            if ui.button(tr().refresh).clicked() {
                self.reload(&ctx);
            }
            game_changed = self.show_games(ui);
        });
        ui.separator();

        let mut close = false;
        let replaced = self.recordings.is_some() && std::mem::take(&mut self.source_changed);
        if (game_changed || replaced)
            && let Some(selected) = &self.selected
        {
            self.reveal = self.lists(selected);
            close = !self.reveal;
        }
        let close = close.then_some(Change::Close);

        let Some(recordings) = &self.recordings else {
            ui.weak(tr().loading);
            return close;
        };
        if recordings.is_empty() {
            ui.label(self.nothing);
            return close;
        }

        let mut picked = None;
        let shown = recordings.iter().filter(|recording| {
            self.game
                .as_ref()
                .is_none_or(|game| *game == recording.game)
        });
        egui::ScrollArea::vertical()
            // Remember the scroll position of each game separately.
            .id_salt(&self.game)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for recording in shown {
                    let selected = self.selected.as_ref() == Some(&recording.manifest);
                    let thumbnail = recording
                        .thumbnail
                        .as_ref()
                        .and_then(|path| self.thumbnails.get(path));
                    let row = row(ui, recording, thumbnail, selected);
                    if row.clicked() {
                        picked = Some(recording.clone());
                    }
                    if self.reveal && selected && !ui.clip_rect().contains_rect(row.rect) {
                        let align = Some(egui::Align::Center);
                        row.scroll_to_me_animation(align, egui::style::ScrollAnimation::none());
                    }
                }
            });
        self.reveal = false;
        if let Some(recording) = picked {
            self.selected = Some(recording.manifest.clone());
            Some(Change::Open(recording))
        } else {
            close
        }
    }

    /// Shows the videos in `folder` in place of those of the account.
    pub fn open_folder(&mut self, folder: PathBuf, ctx: &egui::Context) {
        self.change_source(Source::Folder(folder), ctx);
    }

    /// Shows the videos of the account.
    pub fn leave_folder(&mut self, ctx: &egui::Context) {
        self.change_source(self.account_source.clone(), ctx);
    }

    fn change_source(&mut self, source: Source, ctx: &egui::Context) {
        self.source = source;
        self.source_changed = true;
        self.reload(ctx);
    }

    /// Whether a folder chosen by the user is open.
    pub fn in_folder(&self) -> bool {
        matches!(self.source, Source::Folder(_))
    }

    /// The open folder, or the folder set in Steam.
    pub fn folder(&self) -> Option<&Path> {
        match &self.source {
            Source::Folder(folder) => Some(folder),
            _ => Some(self.account()?.recording_dirs.first()?),
        }
    }

    /// Whether there is an account to show. A chosen folder does not belong to one.
    pub fn has_accounts(&self) -> bool {
        !self.accounts.is_empty() && !self.in_folder()
    }

    /// The drop-down for choosing an account. As wide as the name, which is shortened if there is not
    /// enough room. A single account is shown, but there is nothing to choose.
    pub fn show_accounts(&mut self, ui: &mut egui::Ui) {
        if self.accounts.len() < 2 {
            ui.disable();
        }
        let Some((current, name)) = self.account().map(|account| (account.id, &account.name))
        else {
            return;
        };
        let spacing = ui.spacing();
        let used = spacing.icon_width + spacing.icon_spacing + spacing.button_padding.x * 2.0;
        let font = egui::TextStyle::Button.resolve(ui.style());
        let color = egui::Color32::PLACEHOLDER;
        let text = ui.painter().layout_no_wrap(name.clone(), font, color);
        let width = (text.size().x + used + 2.0).min(ui.available_width());

        let mut picked = None;
        egui::ComboBox::from_id_salt("account")
            .width(width)
            .truncate()
            .selected_text(name)
            .show_ui(ui, |ui| {
                for account in &self.accounts {
                    if ui
                        .selectable_label(account.id == current, &account.name)
                        .clicked()
                    {
                        picked = Some(account.id);
                    }
                }
            });
        if let Some(id) = picked.filter(|id| *id != current) {
            self.account_source = Source::Account(id);
            self.leave_folder(ui.ctx());
        }
    }

    /// The drop-down for choosing which game to list. Fills the rest of the row. Returns `true`
    /// when a game is chosen.
    fn show_games(&mut self, ui: &mut egui::Ui) -> bool {
        let total = self.games.iter().map(|(_, count)| count).sum();
        let label = |game: Option<&str>| match game {
            None => (tr().all_videos.to_owned(), total),
            Some(game) => {
                let count = self.games.iter().find(|(name, _)| name == game);
                (game.to_owned(), count.map_or(0, |(_, count)| *count))
            }
        };
        let spacing = ui.spacing();
        let width = ui.available_width();
        let icon_width = spacing.icon_width + spacing.icon_spacing;
        let current = label(self.game.as_deref());
        let text = game_label(ui, &current, width - icon_width);

        let mut picked = None;
        let enabled = self.recordings.is_some() && !self.games.is_empty();
        ui.add_enabled_ui(enabled, |ui| {
            egui::ComboBox::from_id_salt("game")
                .width(width)
                .selected_text(text)
                .show_ui(ui, |ui| {
                    let games = self.games.iter().map(|(name, _)| Some(name.as_str()));
                    for game in std::iter::once(None).chain(games) {
                        // Names are not shortened here, so the list is as wide as the longest name.
                        let text = game_label(ui, &label(game), f32::INFINITY);
                        let selected = self.game.as_deref() == game;
                        let button = egui::Button::selectable(selected, text)
                            .min_size(egui::vec2(ui.available_width(), 0.0));
                        if ui.add(button).clicked() {
                            picked = Some(game.map(str::to_owned));
                        }
                    }
                });
        });
        let changed = picked.is_some();
        if let Some(game) = picked {
            self.game = game;
        }
        changed
    }
}

/// A game name and its number of videos. The name is shortened if both do not fit in a button of
/// `width`.
fn game_label(ui: &egui::Ui, (name, count): &(String, usize), width: f32) -> egui::Atoms<'static> {
    let font = egui::TextStyle::Button.resolve(ui.style());
    // No color is set, so that it is drawn in the color for the state of the button.
    let color = egui::Color32::PLACEHOLDER;
    let count = if *count > 0 {
        format!("({count})")
    } else {
        String::new()
    };
    let count = ui.painter().layout_no_wrap(count, font.clone(), color);
    let spacing = ui.spacing();
    let used = count.size().x + spacing.icon_spacing + spacing.button_padding.x * 2.0 + 2.0;
    let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((width - used).max(0.0));
    let name = ui.painter().layout_job(job);
    egui::Atoms::new((
        egui::WidgetText::Galley(name),
        egui::WidgetText::Galley(count),
    ))
}

/// Counts the videos of each game, in the order the games first appear in the list.
fn count_games(recordings: &[Recording]) -> Vec<(String, usize)> {
    let mut games: Vec<(String, usize)> = Vec::new();
    for recording in recordings {
        match games.iter_mut().find(|(name, _)| *name == recording.game) {
            Some((_, count)) => *count += 1,
            None => games.push((recording.game.clone(), 1)),
        }
    }
    games
}

fn load(source: Source, sender: Sender<Loaded>, ctx: egui::Context) {
    // This becomes `false` when a refresh replaces the receiver, and the remaining work stops.
    let send = |loaded| {
        let sent = sender.send(loaded).is_ok();
        ctx.request_repaint();
        sent
    };

    let accounts = steam::accounts();
    let account = match &source {
        Source::Account(id) => accounts.iter().find(|account| account.id == *id),
        _ => accounts.first(),
    };
    let games = account
        .map(|account| steam::game_names(&account.steam))
        .unwrap_or_default();
    let nothing = match &source {
        Source::Folder(folder) if !folder.is_dir() => tr().folder_not_found,
        Source::Folder(_) => tr().no_videos,
        _ if accounts.is_empty() => tr().steam_not_found,
        _ => tr().no_videos,
    };
    let dirs = match source {
        Source::Folder(folder) => vec![folder],
        _ => account
            .map(|account| account.recording_dirs.clone())
            .unwrap_or_default(),
    };
    let recordings = recording::scan(&dirs, &games);
    let thumbnails: Vec<PathBuf> = recordings
        .iter()
        .filter_map(|recording| recording.thumbnail.clone())
        .collect();
    if !send(Loaded::Accounts(accounts))
        || !send(Loaded::Nothing(nothing))
        || !send(Loaded::Recordings(recordings))
    {
        return;
    }
    for path in thumbnails {
        if let Some(image) = read_thumbnail(&path)
            && !send(Loaded::Thumbnail(path, image))
        {
            return;
        }
    }
}

fn read_thumbnail(path: &Path) -> Option<egui::ColorImage> {
    // Shrink to twice the shown size, to stay sharp on high-resolution screens.
    let (width, height) = (THUMBNAIL_SIZE.x as u32 * 2, THUMBNAIL_SIZE.y as u32 * 2);
    let image = image::open(path).ok()?.thumbnail(width, height).to_rgb8();
    let size = [image.width() as usize, image.height() as usize];
    Some(egui::ColorImage::from_rgb(size, image.as_raw()))
}

fn row(
    ui: &mut egui::Ui,
    recording: &Recording,
    thumbnail: Option<&egui::TextureHandle>,
    selected: bool,
) -> egui::Response {
    let padding = egui::vec2(6.0, 6.0);
    let size = egui::vec2(ui.available_width(), THUMBNAIL_SIZE.y + padding.y * 2.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let visuals = ui.visuals();
    let fill = if selected {
        visuals.selection.bg_fill
    } else if response.hovered() {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 4.0, fill);

    let picture = egui::Rect::from_min_size(rect.min + padding, THUMBNAIL_SIZE);
    match thumbnail {
        Some(texture) => {
            // If it is not 16:9, leave the rest empty.
            let size = texture.resolution_vec2();
            let scale = (picture.size() / size).min_elem();
            let fitted = egui::Rect::from_center_size(picture.center(), size * scale);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter()
                .image(texture.id(), fitted, uv, egui::Color32::WHITE);
        }
        None => {
            ui.painter()
                .rect_filled(picture, 2.0, ui.visuals().extreme_bg_color);
        }
    }

    let text_rect = egui::Rect::from_min_max(
        egui::pos2(picture.right() + 10.0, picture.top()),
        rect.max - padding,
    );
    let mut text = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    text.style_mut().interaction.selectable_labels = false;
    let name = egui::Label::new(egui::RichText::new(&recording.game).strong())
        .truncate()
        .show_tooltip_when_elided(false);
    let name = text.add(name);
    let full_width = {
        let font = egui::TextStyle::Body.resolve(text.style());
        let name = recording.game.clone();
        let color = egui::Color32::PLACEHOLDER;
        text.painter().layout_no_wrap(name, font, color).size().x
    };
    if full_width > text_rect.width() {
        // Right below the name, the mouse pointer would cover it.
        let mut tooltip = egui::Tooltip::for_enabled(&name).gap(16.0);
        tooltip.popup = tooltip.popup.anchor(rect).align(egui::RectAlign::RIGHT);
        tooltip.show(|ui| ui.add(egui::Label::new(&recording.game).extend()));
    }
    text.label(recording.started.as_ref().map_or_else(
        || tr().unknown_date.to_owned(),
        |started| started.strftime("%Y-%m-%d %H:%M").to_string(),
    ));
    let mut details = format_length(recording.duration);
    details += "  ";
    details += match recording.kind {
        Kind::Clip => tr().clip,
        Kind::Background => tr().background_recording,
    };
    if let Some((index, count)) = recording.part {
        details += &format!(" {index}/{count}");
    }
    let mut details = egui::RichText::new(details);
    if !selected {
        details = details.weak();
    }
    let details = egui::Label::new(details)
        .truncate()
        .show_tooltip_when_elided(false);
    text.add(details);

    response
}

/// Writes seconds as `m:ss`, or `h:mm:ss` from one hour.
fn format_length(seconds: f64) -> String {
    let seconds = seconds.round() as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::{count_games, format_length};
    use crate::video::recording::{Kind, Recording};

    #[test]
    fn counts_games_in_list_order() {
        let recordings = ["B", "A", "B"].map(|game| Recording {
            manifest: Default::default(),
            kind: Kind::Clip,
            game: game.to_owned(),
            started: None,
            duration: 1.0,
            resolution: None,
            thumbnail: None,
            part: None,
        });
        let expected = [("B".to_owned(), 2), ("A".to_owned(), 1)];
        assert_eq!(count_games(&recordings), expected);
        assert!(count_games(&[]).is_empty());
    }

    #[test]
    fn formats_lengths() {
        assert_eq!(format_length(21.909), "0:22");
        assert_eq!(format_length(964.151), "16:04");
        assert_eq!(format_length(3725.0), "1:02:05");
    }
}
