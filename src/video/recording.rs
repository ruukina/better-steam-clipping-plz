//! Finds the videos that can be played in the recordings folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::translation::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A clip made in Steam.
    Clip,
    /// A background recording. Steam may delete its oldest parts.
    Background,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    /// Path of the `session.mpd` file.
    pub manifest: PathBuf,
    pub kind: Kind,
    pub game: String,
    /// In the time zone of this computer.
    pub started: Option<ZonedDateTime>,
    /// Length in seconds.
    pub duration: f64,
    /// Width and height of the video in pixels.
    pub resolution: Option<(u32, u32)>,
    pub thumbnail: Option<PathBuf>,
    /// (position, total) if one clip is split into several parts.
    pub part: Option<(usize, usize)>,
}

/// Collects the videos in the folders and returns them, newest first.
///
/// Leaves out videos without a written length. Steam is still recording them, and their beginning
/// keeps being deleted.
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

/// Whether there are segment files of video or sound. In some folders, Steam deleted the segments
/// and left only `session.mpd`.
fn has_segments(session: &Path) -> bool {
    std::fs::read_dir(session).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("chunk-") && name.ends_with(".m4s")
        })
    })
}

/// `None` if no length is written.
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
            .unwrap_or_else(|| (tr().unknown_game)(app_id)),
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

/// Reads the app ID and the start time (UTC) from a folder name like `fg_2638890_20261228_071449`.
fn parse_name(name: &str) -> Option<(&str, ZonedDateTime)> {
    let mut fields = name.split('_').skip(1);
    let app_id = fields.next()?;
    let stamp = format!("{}{}", fields.next()?, fields.next()?);
    let started = DateTime::strptime("%Y%m%d%H%M%S", &stamp).ok()?;
    let started = started.to_zoned_datetime(TimeZone::UTC).ok()?;
    Some((app_id, started.with_time_zone(TimeZone::system())))
}

/// Value of the first such attribute in `session.mpd`.
fn attribute<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    text.match_indices(&key)
        .find_map(|(at, _)| {
            // Check for a space in front, so that `width` does not match `bandwidth`. Depending on
            // the video, Steam puts spaces or line breaks and tabs between attributes.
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

/// Converts a length like `PT1H2M3.5S` to seconds.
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
        assert_eq!(started.timestamp().to_string(), "2026-12-28T07:14:49Z");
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
