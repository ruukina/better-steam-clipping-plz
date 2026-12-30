//! Reads the user markers and achievements that Steam recorded during a game.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::translation::{self, tr};
use crate::video::timeline::Timeline;

#[derive(Debug, Clone, PartialEq)]
pub struct SteamMarker {
    pub frame: usize,
    pub kind: Kind,
    /// The title of a user marker or the name of an achievement.
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    User,
    Achievement,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::User => tr().user_marker,
            Kind::Achievement => tr().achievement,
        }
    }
}

/// Returns the markers in the video in order of time. `steam` is the Steam folder.
pub fn read(manifest: &Path, timeline: &Timeline, steam: Option<&Path>) -> Vec<SteamMarker> {
    let Some((app_id, entries)) = entries(manifest) else {
        return Vec::new();
    };
    let achievements = steam
        .filter(|_| entries.iter().any(|entry| entry.kind == Kind::Achievement))
        .and_then(|steam| {
            let file = format!("appcache/stats/UserGameStatsSchema_{app_id}.bin");
            let schema = std::fs::read(steam.join(file)).ok()?;
            Some(achievement_names(&schema, translation::steam_language()))
        })
        .unwrap_or_default();

    let shown = timeline.time(0)..=timeline.end_time(timeline.last());
    let mut markers: Vec<SteamMarker> = entries
        .into_iter()
        // Clips cut in Steam also list every marker of the original video.
        .filter(|entry| shown.contains(&entry.time))
        .map(|entry| SteamMarker {
            frame: timeline.nearest(entry.time),
            kind: entry.kind,
            name: match entry.kind {
                Kind::User => Some(entry.name).filter(|name| !name.is_empty()),
                Kind::Achievement => achievements.get(&entry.name).cloned(),
            },
        })
        .collect();
    markers.sort_by_key(|marker| marker.frame);
    markers
}

#[derive(Debug, PartialEq)]
struct Entry {
    kind: Kind,
    /// Seconds on the same basis as the times in the video.
    time: f64,
    /// The title of a user marker or the internal name of an achievement.
    name: String,
}

/// App ID and entries of the timeline that contains the video.
fn entries(manifest: &Path) -> Option<(u64, Vec<Entry>)> {
    let session = manifest.parent()?;
    let folder = session.parent()?.parent()?;
    // The information about a clip is in the clip folder, and about a background recording in the
    // recordings folder.
    let info = std::fs::read(folder.join("clip.pb"))
        .or_else(|_| std::fs::read(folder.join("gamerecording.pb")))
        .ok()?;
    let source = find_timeline(&info, session.file_name()?.to_str()?)?;
    let file = folder.join(format!("timelines/{}.json", source.name));
    let timeline = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    Some((source.app_id, read_entries(&timeline, source.offset)))
}

#[derive(Debug, PartialEq)]
struct Source {
    name: String,
    app_id: u64,
    /// Milliseconds from the start of the timeline to 0 seconds in the video.
    offset: u64,
}

/// Finds the timeline of the video `session` in `clip.pb` or `gamerecording.pb`.
fn find_timeline(info: &[u8], session: &str) -> Option<Source> {
    fields(info)
        .filter_map(|field| field.message(1))
        .find_map(|timeline| {
            let segment =
                fields(timeline)
                    .filter_map(|field| field.message(5))
                    .find(|segment| {
                        fields(segment).any(|field| field.message(1) == Some(session.as_bytes()))
                    })?;
            let name = fields(timeline).find_map(|field| field.message(1))?;
            Some(Source {
                name: std::str::from_utf8(name).ok()?.to_owned(),
                app_id: fields(timeline).find_map(|field| field.number(2))?,
                offset: fields(segment).find_map(|field| field.number(10))?,
            })
        })
}

fn read_entries(timeline: &Value, offset: u64) -> Vec<Entry> {
    // Steam writes numbers as strings.
    let number = |value: &Value| value.as_f64().or_else(|| value.as_str()?.parse().ok());
    let entries = timeline["entries"].as_array().into_iter().flatten();
    entries
        .filter_map(|entry| {
            let (kind, name) = match entry["type"].as_str()? {
                "usermarker" => (Kind::User, &entry["title"]),
                "achievement" => (Kind::Achievement, &entry["achievement_name"]),
                _ => return None,
            };
            Some(Entry {
                kind,
                time: (number(&entry["time"])? - offset as f64) / 1000.0,
                name: name.as_str().unwrap_or_default().trim().to_owned(),
            })
        })
        .collect()
}

/// One field of a Protocol Buffers message.
struct Field<'a> {
    id: u64,
    value: FieldValue<'a>,
}

enum FieldValue<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    /// Fixed-length values, which are not used.
    Fixed,
}

impl<'a> Field<'a> {
    fn message(&self, id: u64) -> Option<&'a [u8]> {
        match self.value {
            FieldValue::Bytes(bytes) if self.id == id => Some(bytes),
            _ => None,
        }
    }

    fn number(&self, id: u64) -> Option<u64> {
        match self.value {
            FieldValue::Number(number) if self.id == id => Some(number),
            _ => None,
        }
    }
}

/// Reads the fields of a message in order. Stops at the first invalid one.
fn fields(mut data: &[u8]) -> impl Iterator<Item = Field<'_>> {
    std::iter::from_fn(move || {
        let key = varint(&mut data)?;
        let value = match key & 7 {
            0 => FieldValue::Number(varint(&mut data)?),
            1 => data.split_off(..8).map(|_| FieldValue::Fixed)?,
            2 => {
                let length = usize::try_from(varint(&mut data)?).ok()?;
                FieldValue::Bytes(data.split_off(..length)?)
            }
            5 => data.split_off(..4).map(|_| FieldValue::Fixed)?,
            _ => return None,
        };
        Some(Field {
            id: key >> 3,
            value,
        })
    })
}

fn varint(data: &mut &[u8]) -> Option<u64> {
    let mut number = 0;
    for shift in (0..64).step_by(7) {
        let byte = *data.split_off_first()?;
        number |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(number);
        }
    }
    None
}

/// Reads the names in `language` for each internal name from the achievement file of a game.
///
/// Uses the English name if there is none in that language.
fn achievement_names(mut data: &[u8], language: &str) -> HashMap<String, String> {
    let mut names = HashMap::new();
    if let Some(root) = Node::read_children(&mut data, 0) {
        collect_names(&root, language, &mut names);
    }
    names
}

fn collect_names(nodes: &[(String, Node)], language: &str, names: &mut HashMap<String, String>) {
    if let Some(Node::Text(id)) = find(nodes, "name")
        && let Some(Node::Children(display)) = find(nodes, "display")
        && let Some(name) = find(display, "name")
    {
        let name = match name {
            Node::Children(languages) => [language, "english"]
                .into_iter()
                .filter_map(|language| find(languages, language))
                .find(|name| matches!(name, Node::Text(name) if !name.is_empty())),
            name => Some(name),
        };
        if let Some(Node::Text(name)) = name
            && !name.is_empty()
        {
            names.insert(id.clone(), name.clone());
        }
    }
    for (_, node) in nodes {
        if let Node::Children(children) = node {
            collect_names(children, language, names);
        }
    }
}

fn find<'a>(nodes: &'a [(String, Node)], key: &str) -> Option<&'a Node> {
    let mut nodes = nodes.iter();
    nodes.find(|(name, _)| name == key).map(|(_, node)| node)
}

/// A value of the binary KeyValues used by Steam.
enum Node {
    Children(Vec<(String, Node)>),
    Text(String),
    /// Numbers, which are not used.
    Number,
}

/// A limit that keeps a broken file from overflowing the stack. Real files have 7 levels.
const MAX_DEPTH: usize = 32;

impl Node {
    fn read_children(data: &mut &[u8], depth: usize) -> Option<Vec<(String, Self)>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut children = Vec::new();
        loop {
            let kind = match data.split_off_first() {
                None | Some(8) => return Some(children),
                Some(kind) => *kind,
            };
            let key = text(data)?;
            let node = match kind {
                0 => Self::Children(Self::read_children(data, depth + 1)?),
                1 => Self::Text(text(data)?),
                2 | 3 | 4 | 6 => data.split_off(..4).map(|_| Self::Number)?,
                7 | 10 => data.split_off(..8).map(|_| Self::Number)?,
                _ => return None,
            };
            children.push((key, node));
        }
    }
}

/// A string that ends with 0.
fn text(data: &mut &[u8]) -> Option<String> {
    let end = data.iter().position(|byte| *byte == 0)?;
    let bytes = data.split_off(..=end)?;
    Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    /// A field no longer than 127 bytes.
    fn bytes(id: u8, content: &[u8]) -> Vec<u8> {
        [&[id << 3 | 2, content.len() as u8], content].concat()
    }

    /// Information about the video `session`, which started at 5.299 seconds in the timeline
    /// `name`.
    fn info(name: &str, session: &str) -> Vec<u8> {
        // 5299 in field 10.
        let segment = [bytes(1, session.as_bytes()), vec![80, 0xb3, 0x29]].concat();
        let timeline = [bytes(1, name.as_bytes()), vec![16, 42], bytes(5, &segment)].concat();
        bytes(1, &timeline)
    }

    const TIMELINE: &str = r#"{ "starttime": "0", "entries": [
        { "time": "12814", "type": "usermarker", "title": "" },
        { "time": "8000", "type": "achievement", "achievement_name": "ACH_1" },
        { "time": "9000", "type": "screenshot" },
        { "time": "22497", "type": "usermarker", "title": " Boss " },
        { "time": "5000", "type": "usermarker", "title": "before" },
        { "time": "99000", "type": "usermarker", "title": "after" }
    ] }"#;

    fn schema() -> Vec<u8> {
        let nested =
            |key: &str, content: &[u8]| [b"\0", key.as_bytes(), b"\0", content, b"\x08"].concat();
        let text = |key: &str, value: &str| format!("\x01{key}\0{value}\0").into_bytes();
        let languages = [
            text("koreana", "승리"),
            text("english", "Victory"),
            text("french", ""),
        ]
        .concat();
        let achievement = [
            text("name", "ACH_1"),
            nested("display", &nested("name", &languages)),
            b"\x02bit\0\x08\0\0\0".to_vec(),
        ]
        .concat();
        nested("42", &nested("bits", &nested("0", &achievement)))
    }

    #[test]
    fn reads_markers_inside_the_recording() {
        let root = test_dir("steam-markers");
        let write = |path: &str, content: &[u8]| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        };
        write("clips/a/clip.pb", &info("timeline_1", "fg_42_1_2"));
        write("clips/a/timelines/timeline_1.json", TIMELINE.as_bytes());
        write("gamerecording.pb", &info("timeline_1", "bg_42_1_2"));
        write("timelines/timeline_1.json", TIMELINE.as_bytes());
        write("appcache/stats/UserGameStatsSchema_42.bin", &schema());

        let frames = |from: usize, to: usize| {
            Timeline::new((from..=to).map(|i| i as f64 / 10.0).collect()).unwrap()
        };
        let read = |path: &str, timeline: &Timeline, steam| -> Vec<(usize, Kind, Option<String>)> {
            let markers = read(&root.join(path), timeline, steam);
            let markers = markers.into_iter();
            markers
                .map(|marker| (marker.frame, marker.kind, marker.name))
                .collect()
        };
        let clip = "clips/a/video/fg_42_1_2/session.mpd";
        let all = [
            (27, Kind::Achievement, Some("Victory".to_owned())),
            (75, Kind::User, None),
            (172, Kind::User, Some("Boss".to_owned())),
        ];
        assert_eq!(read(clip, &frames(0, 300), Some(&root)), all);
        let background = "video/bg_42_1_2/session.mpd";
        assert_eq!(read(background, &frames(0, 300), Some(&root)), all);
        assert_eq!(
            read(clip, &frames(0, 50), None),
            [(27, Kind::Achievement, None)]
        );
        // A clip cut in Steam from 5.2 seconds.
        assert_eq!(
            read(clip, &frames(52, 105), Some(&root)),
            [(23, Kind::User, None)]
        );
        assert!(read("video/bg_42_9_9/session.mpd", &frames(0, 300), None).is_empty());
    }

    #[test]
    fn reads_achievement_names_in_the_language_or_english() {
        let name = |language| achievement_names(&schema(), language).remove("ACH_1");
        assert_eq!(name("koreana").as_deref(), Some("승리"));
        assert_eq!(name("english").as_deref(), Some("Victory"));
        assert_eq!(name("french").as_deref(), Some("Victory"));
        assert_eq!(name("german").as_deref(), Some("Victory"));
    }

    #[test]
    fn ignores_broken_files() {
        assert!(find_timeline(&[10, 200, 1], "fg").is_none());
        assert!(find_timeline(&[0xff; 20], "fg").is_none());
        assert!(achievement_names(&[0; 200], "english").is_empty());
        let schema = schema();
        for end in 0..schema.len() {
            achievement_names(&schema[..end], "english");
        }
    }
}
