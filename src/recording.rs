//! 녹화 영상 폴더에서 재생할 수 있는 영상을 찾는다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, NaiveDateTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Steam에서 만든 클립.
    Clip,
    /// 백그라운드 녹화 영상. Steam이 오래된 부분부터 지울 수 있다.
    Background,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    /// `session.mpd` 파일의 위치.
    pub manifest: PathBuf,
    pub kind: Kind,
    pub game: String,
    pub started: Option<DateTime<Local>>,
    /// 초 단위 길이.
    pub duration: f64,
    /// 영상의 가로와 세로 픽셀 수.
    pub resolution: Option<(u32, u32)>,
    pub thumbnail: Option<PathBuf>,
    /// 한 클립이 여러 조각으로 나뉘어 있을 때 (순서, 전체 개수).
    pub part: Option<(usize, usize)>,
}

/// 폴더들에서 영상을 모아 최근 것부터 돌려준다.
///
/// 길이가 적혀 있지 않은 영상은 뺀다. Steam이 아직 기록하고 있어 앞부분이 계속 지워진다.
pub fn scan(dirs: &[PathBuf], games: &HashMap<String, String>) -> Vec<Recording> {
    let mut recordings = Vec::new();
    for dir in dirs {
        for clip in subdirs(&dir.join("clips")) {
            let sessions = sessions(&clip.join("video"));
            let count = sessions.len();
            for (index, session) in sessions.iter().enumerate() {
                let Some(mut recording) = read(session, Kind::Clip, games) else {
                    continue;
                };
                recording.thumbnail =
                    Some(clip.join("thumbnail.jpg")).filter(|path| path.is_file());
                recording.part = (count > 1).then_some((index + 1, count));
                recordings.push(recording);
            }
        }
        let background = sessions(&dir.join("video"));
        recordings.extend(
            background
                .iter()
                .filter_map(|session| read(session, Kind::Background, games)),
        );
    }
    recordings.sort_by(|a, b| {
        b.started
            .cmp(&a.started)
            .then_with(|| a.manifest.cmp(&b.manifest))
    });
    recordings
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs
}

fn sessions(dir: &Path) -> Vec<PathBuf> {
    let mut sessions = subdirs(dir);
    sessions.retain(|session| session.join("session.mpd").is_file() && has_segments(session));
    sessions
}

/// 영상이나 소리의 조각 파일이 있는지. Steam이 조각을 지우고 `session.mpd`만 남긴 폴더도 있다.
fn has_segments(session: &Path) -> bool {
    std::fs::read_dir(session).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("chunk-") && name.ends_with(".m4s")
        })
    })
}

/// 길이가 적혀 있지 않으면 `None`.
fn read(session: &Path, kind: Kind, games: &HashMap<String, String>) -> Option<Recording> {
    let manifest = session.join("session.mpd");
    let name = session
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (app_id, started) = parse_name(&name).unzip();
    let game = match app_id {
        Some(app_id) => games
            .get(app_id)
            .cloned()
            .unwrap_or_else(|| format!("App {app_id}")),
        None => name.clone(),
    };
    let text = std::fs::read_to_string(&manifest).ok()?;
    Some(Recording {
        manifest,
        kind,
        game,
        started,
        duration: attribute(&text, "mediaPresentationDuration").and_then(parse_duration)?,
        resolution: resolution(&text),
        thumbnail: None,
        part: None,
    })
}

/// `fg_2638890_20261228_071449`처럼 된 폴더 이름에서 앱 번호와 시작 시각(UTC)을 읽는다.
fn parse_name(name: &str) -> Option<(&str, DateTime<Local>)> {
    let mut fields = name.split('_').skip(1);
    let app_id = fields.next()?;
    let stamp = format!("{}{}", fields.next()?, fields.next()?);
    let started = NaiveDateTime::parse_from_str(&stamp, "%Y%m%d%H%M%S").ok()?;
    Some((app_id, started.and_utc().with_timezone(&Local)))
}

/// `session.mpd`에 처음 나오는 속성의 값.
fn attribute<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    text.match_indices(&key)
        .find_map(|(at, _)| {
            // 이름이 `width`일 때 `bandwidth`를 읽지 않도록 앞이 빈칸인지 본다.
            // Steam은 영상에 따라 속성 사이에 공백을 쓰기도 하고 줄바꿈과 탭을 쓰기도 한다.
            if !text[..at].ends_with(char::is_whitespace) {
                return None;
            }
            text[at + key.len()..].split_once('"')
        })
        .map(|(value, _)| value)
}

fn resolution(text: &str) -> Option<(u32, u32)> {
    let read = |name| attribute(text, name)?.parse().ok();
    Some((read("width")?, read("height")?))
}

/// `PT1H2M3.5S` 형식의 길이를 초로 바꾼다.
pub fn parse_duration(value: &str) -> Option<f64> {
    let mut rest = value.strip_prefix("PT")?;
    let mut seconds = 0.0;
    while !rest.is_empty() {
        let unit_at = rest.find(|c: char| c.is_ascii_alphabetic())?;
        let amount: f64 = rest[..unit_at].parse().ok()?;
        seconds += amount
            * match &rest[unit_at..=unit_at] {
                "H" => 3600.0,
                "M" => 60.0,
                "S" => 1.0,
                _ => return None,
            };
        rest = &rest[unit_at + 1..];
    }
    (seconds > 0.0).then_some(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    #[test]
    fn parses_manifest_durations() {
        assert_eq!(parse_duration("PT21.909S"), Some(21.909));
        assert_eq!(parse_duration("PT4M38.485S"), Some(278.485));
        assert_eq!(parse_duration("PT1H0M2S"), Some(3602.0));
        assert_eq!(parse_duration("PT0.0S"), None);
        assert_eq!(parse_duration("4M"), None);
    }

    #[test]
    fn reads_resolution_from_the_manifest() {
        let video = r#"<Representation id="0" bandwidth="38000000" width="3840" height="2160">"#;
        assert_eq!(resolution(video), Some((3840, 2160)));
        assert_eq!(resolution(r#"<Representation bandwidth="128000">"#), None);
    }

    #[test]
    fn reads_attributes_separated_by_spaces_or_tabs() {
        for text in [
            r#"<MPD type="static" mediaPresentationDuration="PT43.417S" x="">"#,
            "<MPD type=\"static\"\n\tmediaPresentationDuration=\"PT43.417S\"\n\tx=\"\">",
        ] {
            let duration = attribute(text, "mediaPresentationDuration");
            assert_eq!(duration, Some("PT43.417S"));
            assert_eq!(attribute(text, "Duration"), None);
        }
    }

    #[test]
    fn folder_time_is_utc() {
        let (app_id, started) = parse_name("fg_2638890_20261228_071449").unwrap();
        assert_eq!(app_id, "2638890");
        assert_eq!(started.to_utc().to_rfc3339(), "2026-12-28T07:14:49+00:00");
        assert_eq!(parse_name("something"), None);
    }

    #[test]
    fn scans_clips_and_finished_background_recordings() {
        let root = test_dir("recordings");
        let add = |path: &str, duration: &str| {
            let dir = root.join(path);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("session.mpd"),
                format!("<MPD mediaPresentationDuration=\"{duration}\">"),
            )
            .unwrap();
            std::fs::write(dir.join("chunk-stream0-00005.m4s"), "").unwrap();
        };
        add(
            "clips/clip_7_20260101_000500/video/fg_7_20260101_000100",
            "PT10S",
        );
        add(
            "clips/clip_7_20260101_000500/video/fg_7_20260101_000200",
            "PT20S",
        );
        std::fs::write(root.join("clips/clip_7_20260101_000500/thumbnail.jpg"), "").unwrap();
        add("video/bg_8_20260102_000000", "PT30S");
        add("video/bg_8_20260105_000000", "");
        std::fs::create_dir_all(root.join("video/bg_8_20260103_000000")).unwrap();
        add("video/bg_8_20260104_000000", "PT10S");
        std::fs::remove_file(root.join("video/bg_8_20260104_000000/chunk-stream0-00005.m4s"))
            .unwrap();

        let games = HashMap::from([("7".to_owned(), "Seven".to_owned())]);
        let found = scan(&[root.clone(), root.join("missing")], &games);

        let summary: Vec<_> = found
            .iter()
            .map(|r| (r.game.as_str(), r.kind, r.duration, r.part))
            .collect();
        assert_eq!(
            summary,
            [
                ("App 8", Kind::Background, 30.0, None),
                ("Seven", Kind::Clip, 20.0, Some((2, 2))),
                ("Seven", Kind::Clip, 10.0, Some((1, 2))),
            ]
        );
        assert!(found[1].thumbnail.is_some());
    }
}
