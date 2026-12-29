//! 영상의 조각 파일을 가리키는 HLS 재생목록을 만든다.
//!
//! `session.mpd`를 mpv로 직접 열면 탐색을 반복할 때 멈춘다.

use std::fmt::Write as _;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::recording::parse_duration;
use crate::timeline::Timeline;

/// 영상 트랙의 초기화 파일과 조각 파일들.
pub fn video_files(manifest: &Path) -> io::Result<(PathBuf, Vec<PathBuf>)> {
    let folder = folder(manifest)?;
    let track = open_tracks(manifest)?
        .into_iter()
        .find(|track| !track.audio)
        .ok_or_else(|| invalid("no video track"))?;
    let segments = track.segments.iter().map(|name| folder.join(name));
    Ok((folder.join(&track.init), segments.collect()))
}

/// `start`부터 `end`까지의 영상과 소리가 들어 있는 조각 파일들.
///
/// 영상의 `start` 부분이 이미 지워졌으면 오류를 돌려준다.
pub fn files_between(manifest: &Path, start: f64, end: f64) -> io::Result<Vec<PathBuf>> {
    let folder = folder(manifest)?;
    let mut files = Vec::new();
    for track in open_tracks(manifest)? {
        let init = folder.join(&track.init);
        let segments: Vec<PathBuf> = track
            .segments
            .iter()
            .map(|name| folder.join(name))
            .collect();
        // `time`까지 시작한 조각의 수.
        let started_by = |time: f64| -> io::Result<usize> {
            let (mut low, mut high) = (0, segments.len());
            while low < high {
                let middle = (low + high) / 2;
                let segment = std::slice::from_ref(&segments[middle]);
                if Timeline::read(&init, segment, None)?.time(0) <= time {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            Ok(low)
        };
        let first = started_by(start)?;
        if first == 0 && !track.audio {
            return Err(io::ErrorKind::NotFound.into());
        }
        files.extend_from_slice(&segments[first.saturating_sub(1)..started_by(end)?]);
    }
    Ok(files)
}

/// 자르지 않은 영상에서도 첫 프레임과 마지막 프레임은 적힌 구간에서 이만큼 벗어난다(초).
/// 영상 100개에서 앞은 0.01초, 뒤는 0.22초까지였다.
const LOOSE_START: f64 = 0.05;
const LOOSE_END: f64 = 0.4;

/// Steam에서 자른 클립이면 고른 구간을 돌려준다.
///
/// Steam은 구간이 걸친 조각을 통째로 복사하고, 고른 구간은 `session.mpd`에 적는다.
pub fn steam_cut(manifest: &Path) -> io::Result<Option<Range<f64>>> {
    let Some(written) = written_range(&std::fs::read_to_string(manifest)?) else {
        return Ok(None);
    };
    let (init, segments) = video_files(manifest)?;
    let (Some(first), Some(last)) = (segments.first(), segments.last()) else {
        return Ok(None);
    };
    let first = Timeline::read(&init, std::slice::from_ref(first), None)?;
    let last = Timeline::read(&init, std::slice::from_ref(last), None)?;
    let stored = first.time(0)..last.time(last.last());
    Ok(is_cut(&written, &stored).then_some(written))
}

fn is_cut(written: &Range<f64>, stored: &Range<f64>) -> bool {
    // 시각이 서로 맞지 않는 파일이면 적힌 구간을 믿지 않는다.
    let overlaps = written.start < stored.end && stored.start < written.end;
    overlaps && (written.start - stored.start > LOOSE_START || stored.end - written.end > LOOSE_END)
}

/// `session.mpd`에 적힌 영상의 시작과 끝.
fn written_range(manifest: &str) -> Option<Range<f64>> {
    let document = roxmltree::Document::parse(manifest).ok()?;
    let length = document
        .root_element()
        .attribute("mediaPresentationDuration")
        .and_then(parse_duration)?;
    let period = document
        .descendants()
        .find(|node| node.has_tag_name_any_ns("Period"))?;
    // `PT0.0S`는 0초다.
    let start = period
        .attribute("start")
        .and_then(parse_duration)
        .unwrap_or(0.0);
    Some(start..start + length)
}

/// 재생목록을 두는 임시 폴더. 해제될 때 폴더를 지운다.
pub struct PlaylistDir(PathBuf);

struct Track {
    audio: bool,
    init: String,
    segments: Vec<String>,
    segment_seconds: f64,
}

impl PlaylistDir {
    /// `purpose`가 다르면 서로 다른 폴더를 쓴다.
    pub fn create(purpose: &str) -> io::Result<Self> {
        let name = format!("better-steam-clipping-plz-{}-{purpose}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// 영상의 재생목록을 쓰고 mpv나 ffmpeg이 열 파일의 위치를 돌려준다.
    pub fn write(&self, manifest: &Path) -> io::Result<PathBuf> {
        let folder = folder(manifest)?;
        let tracks = open_tracks(manifest)?;

        let mut master = String::from("#EXTM3U\n");
        let mut video = None;
        let mut has_audio = false;
        for (index, track) in tracks.iter().enumerate() {
            let name = format!("track{index}.m3u8");
            std::fs::write(self.0.join(&name), media_playlist(track, folder))?;
            if track.audio {
                let default = if has_audio { "NO" } else { "YES" };
                let _ = writeln!(
                    master,
                    "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio\",NAME=\"{index}\",DEFAULT={default},URI=\"{name}\""
                );
                has_audio = true;
            } else {
                video.get_or_insert(name);
            }
        }
        let video = video.ok_or_else(|| invalid("no video track"))?;
        let audio = if has_audio { ",AUDIO=\"audio\"" } else { "" };
        let _ = write!(
            master,
            "#EXT-X-STREAM-INF:BANDWIDTH=1000000{audio}\n{video}\n"
        );

        let path = self.0.join("recording.m3u8");
        std::fs::write(&path, master)?;
        Ok(path)
    }
}

impl Drop for PlaylistDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn folder(manifest: &Path) -> io::Result<&Path> {
    manifest
        .parent()
        .ok_or_else(|| invalid("manifest has no parent folder"))
}

fn open_tracks(manifest: &Path) -> io::Result<Vec<Track>> {
    read_tracks(&std::fs::read_to_string(manifest)?, folder(manifest)?)
        .ok_or_else(|| invalid("unsupported manifest"))
}

fn read_tracks(manifest: &str, folder: &Path) -> Option<Vec<Track>> {
    let document = roxmltree::Document::parse(manifest).ok()?;
    let mut tracks = Vec::new();
    for representation in document
        .descendants()
        .filter(|node| node.has_tag_name_any_ns("Representation"))
    {
        let set = representation.parent_element()?;
        let mime = representation
            .attribute("mimeType")
            .or_else(|| set.attribute("mimeType"))?;
        let template = representation
            .children()
            .chain(set.children())
            .find(|node| node.has_tag_name_any_ns("SegmentTemplate"))?;
        let number = |name: &str, default: u64| {
            template
                .attribute(name)
                .map_or(Some(default), |value| value.parse().ok())
        };

        let id = representation.attribute("id")?;
        let fill = |name: &str| {
            template
                .attribute(name)
                .map(|t| t.replace("$RepresentationID$", id))
        };
        let media = fill("media")?;
        let mut segments = Vec::new();
        for index in number("startNumber", 1)?.. {
            let name = fill_number(&media, index)?;
            if !folder.join(&name).is_file() {
                break;
            }
            segments.push(name);
        }
        if segments.is_empty() {
            return None;
        }
        tracks.push(Track {
            audio: mime.starts_with("audio/"),
            init: fill("initialization")?,
            segments,
            segment_seconds: number("duration", 0)? as f64 / number("timescale", 1)? as f64,
        });
    }
    Some(tracks)
}

/// 이름 규칙의 `$Number$`나 `$Number%05d$` 자리에 번호를 넣는다.
fn fill_number(template: &str, number: u64) -> Option<String> {
    let (before, rest) = template.split_once("$Number")?;
    let (format, after) = rest.split_once('$')?;
    let width = match format {
        "" => 0,
        format => format.strip_prefix("%0")?.strip_suffix('d')?.parse().ok()?,
    };
    Some(format!("{before}{number:0width$}{after}"))
}

fn media_playlist(track: &Track, folder: &Path) -> String {
    let location = |name: &str| {
        let path = folder.join(name).to_string_lossy().into_owned();
        if cfg!(windows) {
            path.replace('\\', "/")
        } else {
            path
        }
    };
    let seconds = track.segment_seconds;
    let mut text = format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{}\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MAP:URI=\"{}\"\n",
        seconds.ceil() as u64 + 1,
        location(&track.init)
    );
    for segment in &track.segments {
        let _ = write!(text, "#EXTINF:{seconds:.6},\n{}\n", location(segment));
    }
    text.push_str("#EXT-X-ENDLIST\n");
    text
}

trait TagName {
    fn has_tag_name_any_ns(&self, name: &str) -> bool;
}

impl TagName for roxmltree::Node<'_, '_> {
    fn has_tag_name_any_ns(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    const MANIFEST: &str = r#"<?xml version="1.0"?>
<MPD xmlns="urn:mpeg:dash:schema:mpd:2011"><Period>
<AdaptationSet contentType="video"><Representation id="0" mimeType="video/mp4">
<SegmentTemplate timescale="1000000" duration="3000000" initialization="init-stream$RepresentationID$.m4s" media="chunk-stream$RepresentationID$-$Number%05d$.m4s" startNumber="4"/>
</Representation></AdaptationSet>
<AdaptationSet contentType="audio"><Representation id="1" mimeType="audio/mp4">
<SegmentTemplate timescale="1000000" duration="3000000" initialization="init-stream$RepresentationID$.m4s" media="chunk-stream$RepresentationID$-$Number%05d$.m4s" startNumber="4"/>
</Representation></AdaptationSet>
</Period></MPD>"#;

    #[test]
    fn lists_existing_segments_from_the_start_number() {
        let folder = test_dir("playlist");
        for name in [
            "chunk-stream0-00003.m4s",
            "chunk-stream0-00004.m4s",
            "chunk-stream0-00005.m4s",
            "chunk-stream1-00004.m4s",
        ] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        let tracks = read_tracks(MANIFEST, &folder).unwrap();
        assert_eq!(tracks.len(), 2);
        assert!(!tracks[0].audio && tracks[1].audio);
        assert_eq!(tracks[0].init, "init-stream0.m4s");
        assert_eq!(
            tracks[0].segments,
            ["chunk-stream0-00004.m4s", "chunk-stream0-00005.m4s"]
        );
        assert_eq!(tracks[1].segments, ["chunk-stream1-00004.m4s"]);
        assert_eq!(tracks[0].segment_seconds, 3.0);

        let text = media_playlist(&tracks[0], &folder);
        assert_eq!(text.matches("#EXTINF:3.000000,").count(), 2);
        assert!(text.ends_with("#EXT-X-ENDLIST\n"));
    }

    #[test]
    fn reads_the_range_cut_in_steam() {
        let manifest = |start| {
            format!(r#"<MPD mediaPresentationDuration="PT12S"><Period start="{start}"/></MPD>"#)
        };
        assert_eq!(written_range(&manifest("PT8M33.5S")), Some(513.5..525.5));
        assert_eq!(written_range(&manifest("PT0.0S")), Some(0.0..12.0));
        assert_eq!(
            written_range(r#"<MPD type="dynamic"><Period/></MPD>"#),
            None
        );

        assert!(is_cut(&(513.7..525.7), &(513.0..528.0)));
        assert!(is_cut(&(513.0..525.7), &(513.0..528.0)));
        assert!(!is_cut(&(510.0..807.8), &(510.01..807.56)));
        assert!(!is_cut(&(0.0..12.0), &(0.0..12.22)));
        assert!(!is_cut(&(0.0..12.0), &(513.0..528.0)));
    }

    #[test]
    fn rejects_recordings_without_segments() {
        assert!(read_tracks(MANIFEST, &test_dir("playlist-empty")).is_none());
        assert!(read_tracks("not xml", Path::new("")).is_none());
    }

    #[test]
    fn fills_segment_numbers() {
        assert_eq!(fill_number("a-$Number%05d$.m4s", 7).unwrap(), "a-00007.m4s");
        assert_eq!(fill_number("a-$Number$.m4s", 7).unwrap(), "a-7.m4s");
        assert_eq!(fill_number("a.m4s", 7), None);
    }
}
