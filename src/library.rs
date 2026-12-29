//! 영상 목록을 불러오고 화면에 보여준다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;

use crate::recording::{self, Kind, Recording};
use crate::steam::{self, Account};

const THUMBNAIL_SIZE: egui::Vec2 = egui::vec2(128.0, 72.0);

enum Loaded {
    Accounts(Vec<Account>),
    Recordings(Vec<Recording>),
    /// 영상을 찾지 못한 이유.
    Nothing(&'static str),
    Thumbnail(PathBuf, egui::ColorImage),
}

/// 목록에서 사용자가 바꾼 것.
pub enum Change {
    Open(Recording),
    /// 게임이나 계정을 바꾼 목록에 열려 있는 영상이 없다.
    Close,
}

/// 목록을 어디에서 읽을지.
#[derive(Clone, PartialEq)]
enum Source {
    /// 가장 최근에 쓴 계정.
    LatestAccount,
    Account(u64),
    /// 실행할 때 지정한 폴더.
    Folder(PathBuf),
}

pub struct Library {
    source: Source,
    accounts: Vec<Account>,
    /// 불러오는 중이면 `None`.
    recordings: Option<Vec<Recording>>,
    /// 영상이 하나도 없을 때 보여줄 이유.
    nothing: &'static str,
    /// 영상이 있는 게임과 영상 수. 최근에 녹화한 게임이 먼저 온다.
    games: Vec<(String, usize)>,
    /// 이 게임의 영상만 보여준다. `None`이면 모두 보여준다.
    game: Option<String>,
    thumbnails: HashMap<PathBuf, egui::TextureHandle>,
    incoming: Receiver<Loaded>,
    selected: Option<PathBuf>,
    /// 목록을 새로 읽은 뒤 아직 알리지 않았는지.
    loaded: bool,
    /// 계정을 바꾼 뒤 새 목록이 아직 나오지 않았는지.
    account_changed: bool,
    /// 열려 있는 영상이 보이도록 목록을 스크롤해야 하는지.
    reveal: bool,
}

impl Library {
    pub fn new(ctx: &egui::Context, folder: Option<PathBuf>) -> Self {
        let mut library = Self {
            source: folder.map_or(Source::LatestAccount, Source::Folder),
            accounts: Vec::new(),
            recordings: None,
            nothing: "",
            games: Vec::new(),
            game: None,
            thumbnails: HashMap::new(),
            incoming: channel().1,
            selected: None,
            loaded: false,
            account_changed: false,
            reveal: false,
        };
        library.reload(ctx);
        library
    }

    fn reload(&mut self, ctx: &egui::Context) {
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
        match self.source {
            Source::Account(id) => self.accounts.iter().find(|account| account.id == id),
            _ => self.accounts.first(),
        }
    }

    /// 현재 계정의 Steam에 설정된, 내보낸 영상을 저장하는 폴더.
    pub fn export_dir(&self) -> Option<PathBuf> {
        self.account()?.export_dir.clone()
    }

    /// 현재 계정이 속한 Steam 설치 폴더.
    pub fn steam_dir(&self) -> Option<PathBuf> {
        Some(self.account()?.steam.clone())
    }

    /// 목록을 새로 읽었으면 한 번만 `true`를 돌려준다.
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

    /// `manifest`가 고른 게임의 목록에 있는지.
    fn lists(&self, manifest: &Path) -> bool {
        self.find(manifest).is_some_and(|recording| {
            let game = self.game.as_ref();
            game.is_none_or(|game| *game == recording.game)
        })
    }

    /// 목록을 그린다.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<Change> {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);

        let mut game_changed = false;
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() {
                self.reload(&ctx);
            }
            game_changed = self.show_games(ui);
        });
        self.show_accounts(ui, &ctx);
        ui.separator();

        let mut close = false;
        let replaced = self.recordings.is_some() && std::mem::take(&mut self.account_changed);
        if (game_changed || replaced)
            && let Some(selected) = &self.selected
        {
            self.reveal = self.lists(selected);
            close = !self.reveal;
        }
        let close = close.then_some(Change::Close);

        let Some(recordings) = &self.recordings else {
            ui.weak("Loading...");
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
            // 게임마다 스크롤한 위치를 따로 기억한다.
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

    /// 계정이 둘 이상이면 고를 수 있게 한다.
    fn show_accounts(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let current = match self.source {
            Source::Folder(_) => return,
            _ if self.accounts.len() < 2 => return,
            Source::Account(id) => id,
            Source::LatestAccount => self.accounts[0].id,
        };
        let name = self
            .accounts
            .iter()
            .find(|account| account.id == current)
            .map_or("", |account| account.name.as_str());
        let mut picked = None;
        egui::ComboBox::from_id_salt("account")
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
            self.source = Source::Account(id);
            self.account_changed = true;
            self.reload(ctx);
        }
    }

    /// 목록에 보여줄 게임을 고르는 드롭다운. 줄의 남은 폭을 채운다. 게임을 고르면 `true`를 돌려준다.
    fn show_games(&mut self, ui: &mut egui::Ui) -> bool {
        let total = self.games.iter().map(|(_, count)| count).sum();
        let label = |game: Option<&str>| match game {
            None => ("All Videos".to_owned(), total),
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
                        // 이름을 줄이지 않으므로 목록이 가장 긴 이름에 맞춰 넓어진다.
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

/// 게임 이름과 영상 수. 버튼의 폭 `width`에 다 들어가지 않으면 이름을 줄인다.
fn game_label(ui: &egui::Ui, (name, count): &(String, usize), width: f32) -> egui::Atoms<'static> {
    let font = egui::TextStyle::Button.resolve(ui.style());
    // 버튼의 상태에 맞는 색으로 그려지게 색을 정하지 않는다.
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

/// 게임마다 영상 수를 센다. 순서는 영상 목록에 처음 나오는 순서다.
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
    // 받는 쪽이 새로고침으로 바뀌면 `false`가 되어 남은 작업을 그만둔다.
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
        Source::Folder(folder) if !folder.is_dir() => "Folder not found.",
        Source::Folder(_) => "No videos found.",
        _ if accounts.is_empty() => "Steam not found.",
        _ => "No videos found.",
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
    // 고해상도 화면에서도 선명하도록 표시 크기의 두 배로 줄인다.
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
            // 비율이 16:9가 아니면 남는 곳을 비워 둔다.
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
        // 이름 바로 아래에 띄우면 마우스 포인터에 가린다.
        let mut tooltip = egui::Tooltip::for_enabled(&name).gap(16.0);
        tooltip.popup = tooltip.popup.anchor(rect).align(egui::RectAlign::RIGHT);
        tooltip.show(|ui| ui.add(egui::Label::new(&recording.game).extend()));
    }
    text.label(recording.started.map_or_else(
        || "Unknown date".to_owned(),
        |started| started.format("%Y-%m-%d %H:%M").to_string(),
    ));
    let mut details = format_length(recording.duration);
    details += match recording.kind {
        Kind::Clip => "  Clip",
        Kind::Background => "  Background REC",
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

/// 초를 `분:초`로, 한 시간이 넘으면 `시:분:초`로 쓴다.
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
    use crate::recording::{Kind, Recording};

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
