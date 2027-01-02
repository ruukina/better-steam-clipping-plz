//! The times of all frames in a video.
//!
//! They are read from the segment files. The time between frames varies in videos of Steam, and the
//! lengths from `session.mpd` and mpv do not match the last frame.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Keyframes closer together than this count as one (seconds).
const MIN_KEYFRAME_GAP: f64 = 1.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    /// Frame times in seconds, in display order. There is at least one.
    frames: Vec<f64>,
    /// Frame numbers of the keyframes.
    keyframes: Vec<usize>,
    /// Time of the first frame in the files. In a clip cut in Steam, this is before `frames`.
    file_start: f64,
}

/// A frame read from a segment file.
struct Frame {
    time: f64,
    key: bool,
}

impl Timeline {
    #[cfg(test)]
    pub fn new(frames: Vec<f64>) -> Option<Self> {
        let frames = frames.into_iter().map(|time| Frame { time, key: false });
        Self::from_frames(frames.collect(), None)
    }

    fn from_frames(mut frames: Vec<Frame>, cut: Option<&Range<f64>>) -> Option<Self> {
        frames.sort_by(|a, b| a.time.total_cmp(&b.time));
        let file_start = frames.first()?.time;
        if let Some(cut) = cut {
            frames.retain(|frame| cut.contains(&frame.time));
        }
        frames.dedup_by(|next, kept| {
            let same = next.time == kept.time;
            kept.key |= same && next.key;
            same
        });
        let mut keyframes: Vec<usize> = Vec::new();
        for (index, frame) in frames.iter().enumerate() {
            let apart = keyframes
                .last()
                .is_none_or(|last| frame.time - frames[*last].time >= MIN_KEYFRAME_GAP);
            if frame.key && apart {
                keyframes.push(index);
            }
        }
        let frames: Vec<f64> = frames.iter().map(|frame| frame.time).collect();
        (!frames.is_empty()).then_some(Self {
            frames,
            keyframes,
            file_start,
        })
    }

    /// Reads the frame times from the MP4 initialization file and segment files. With `cut`, only
    /// that range is kept.
    pub fn read(init: &Path, segments: &[PathBuf], cut: Option<&Range<f64>>) -> io::Result<Self> {
        let track = Track::parse(&std::fs::read(init)?)
            .ok_or_else(|| invalid("unsupported initialization segment"))?;
        let next = AtomicUsize::new(0);
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
        let results: Vec<io::Result<Vec<Frame>>> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    scope.spawn(|| {
                        let mut frames = Vec::new();
                        while let Some(path) = segments.get(next.fetch_add(1, Ordering::Relaxed)) {
                            read_segment(path, &track, &mut frames)?;
                        }
                        Ok(frames)
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|worker| worker.join().unwrap())
                .collect()
        });
        let mut frames = Vec::new();
        for result in results {
            frames.extend(result?);
        }
        Self::from_frames(frames, cut).ok_or_else(|| invalid("no video frames"))
    }

    pub fn file_start(&self) -> f64 {
        self.file_start
    }

    pub fn last(&self) -> usize {
        self.frames.len() - 1
    }

    /// The time mpv uses. In some videos it does not start at 0.
    pub fn time(&self, frame: usize) -> f64 {
        self.frames[frame]
    }

    /// Time since the first frame.
    pub fn elapsed(&self, frame: usize) -> f64 {
        self.frames[frame] - self.frames[0]
    }

    /// When the frame disappears from the screen.
    pub fn end_time(&self, frame: usize) -> f64 {
        match self.frames.get(frame + 1) {
            Some(next) => *next,
            None if frame > 0 => 2.0 * self.frames[frame] - self.frames[frame - 1],
            None => self.frames[frame],
        }
    }

    /// Length from `start` to `end`, including both frames.
    pub fn length(&self, start: usize, end: usize) -> f64 {
        self.end_time(end) - self.frames[start]
    }

    /// FPS of the video. `None` if it is shorter than 1 second.
    ///
    /// The time between frames varies, so this counts frames in each second and takes the value 10%
    /// from the top, to avoid being pulled down by slow parts.
    pub fn frame_rate(&self) -> Option<f64> {
        let mut counts = vec![0_u32; self.elapsed(self.last()) as usize];
        for frame in 0..self.frames.len() {
            if let Some(count) = counts.get_mut(self.elapsed(frame) as usize) {
                *count += 1;
            }
        }
        counts.sort_unstable();
        let index = counts.len().checked_sub(1)? * 9 / 10;
        Some(f64::from(counts[index]))
    }

    /// The keyframe `count` places after `frame`. Negative numbers go back.
    ///
    /// If there are not enough keyframes, the first or last frame of the video.
    pub fn keyframe_from(&self, frame: usize, count: isize) -> usize {
        let skip = count.unsigned_abs().saturating_sub(1);
        if count < 0 {
            let before = self.keyframes.partition_point(|key| *key < frame);
            let earlier = self.keyframes[..before].iter().rev().nth(skip);
            earlier.copied().unwrap_or(0)
        } else {
            let after = self.keyframes.partition_point(|key| *key <= frame);
            let later = self.keyframes[after..].get(skip);
            later.copied().unwrap_or(self.last())
        }
    }

    /// Whether there is a keyframe at this time.
    pub fn is_keyframe_at(&self, time: f64) -> bool {
        self.keyframes
            .binary_search_by(|key| self.frames[*key].total_cmp(&time))
            .is_ok()
    }

    pub fn nearest(&self, time: f64) -> usize {
        let after = self.frames.partition_point(|frame| *frame < time);
        if after == 0 {
            0
        } else if after > self.last() || time - self.frames[after - 1] <= self.frames[after] - time
        {
            after - 1
        } else {
            after
        }
    }
}

struct Track {
    timescale: f64,
    /// Length of the beginning that the edit list says to skip.
    media_start: i64,
    default_duration: u32,
    default_flags: u32,
}

/// The flag for a frame that cannot be decoded on its own.
const NOT_KEYFRAME: u32 = 0x10000;

impl Track {
    fn parse(init: &[u8]) -> Option<Self> {
        let moov = child(init, b"moov")?;
        let trak = child(moov, b"trak")?;
        let mdhd = child(child(trak, b"mdia")?, b"mdhd")?;
        let timescale = be32(mdhd, if mdhd.first()? == &1 { 20 } else { 12 })?;
        let media_start = child(trak, b"edts")
            .and_then(|edts| child(edts, b"elst"))
            .and_then(|elst| {
                if elst.first()? == &1 {
                    be64(elst, 16).map(|start| start as i64)
                } else {
                    be32(elst, 12).map(|start| i64::from(start as i32))
                }
            })
            .unwrap_or(0)
            .max(0);
        let trex = child(moov, b"mvex").and_then(|mvex| child(mvex, b"trex"));
        let default = |at| trex.and_then(|trex| be32(trex, at)).unwrap_or(0);
        (timescale > 0).then_some(Self {
            timescale: f64::from(timescale),
            media_start,
            default_duration: default(12),
            default_flags: default(20),
        })
    }
}

/// Reads only the frame information (`moof`) from a segment file and skips the video data.
fn read_segment(path: &Path, track: &Track, frames: &mut Vec<Frame>) -> io::Result<()> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0; 4096];
    let mut position = 0;
    loop {
        file.seek(SeekFrom::Start(position))?;
        let filled = fill(&mut file, &mut buffer)?;
        let mut offset = 0;
        while let Some((kind, header, size)) = box_header(&buffer[offset.min(filled)..filled]) {
            if kind == *b"moof" {
                let Some(moof) = buffer[..filled].get(offset + header..offset + size) else {
                    if offset == 0 && filled == buffer.len() {
                        buffer.resize(size, 0);
                    }
                    break;
                };
                read_fragment(moof, track, frames)
                    .ok_or_else(|| invalid("unsupported video fragment"))?;
            }
            offset += size;
        }
        if offset == 0 && filled < buffer.len() {
            // The end of the file, or the last segment, which was cut off while being written.
            return Ok(());
        }
        position += offset as u64;
    }
}

fn read_fragment(moof: &[u8], track: &Track, frames: &mut Vec<Frame>) -> Option<()> {
    for (kind, traf) in boxes(moof) {
        if kind != *b"traf" {
            continue;
        }
        let tfhd = child(traf, b"tfhd")?;
        let flags = be32(tfhd, 0)?;
        let mut at = 8;
        for (flag, size) in [(0x1, 8), (0x2, 4)] {
            if flags & flag != 0 {
                at += size;
            }
        }
        let mut default = |flag, fallback| {
            if flags & flag == 0 {
                return Some(fallback);
            }
            at += 4;
            be32(tfhd, at - 4)
        };
        let default_duration = default(0x8, track.default_duration)?;
        default(0x10, 0)?;
        let default_flags = default(0x20, track.default_flags)?;

        let tfdt = child(traf, b"tfdt")?;
        let mut decode_time = if tfdt.first()? == &1 {
            be64(tfdt, 4)? as i64
        } else {
            i64::from(be32(tfdt, 4)?)
        };

        for (kind, trun) in boxes(traf) {
            if kind != *b"trun" {
                continue;
            }
            let flags = be32(trun, 0)?;
            let count = be32(trun, 4)?;
            let mut at = 8;
            if flags & 0x1 != 0 {
                at += 4;
            }
            let mut first_flags = None;
            if flags & 0x4 != 0 {
                first_flags = Some(be32(trun, at)?);
                at += 4;
            }
            for _ in 0..count {
                let mut field = |flag| {
                    if flags & flag == 0 {
                        return Some(None);
                    }
                    at += 4;
                    be32(trun, at - 4).map(Some)
                };
                let duration = field(0x100)?.unwrap_or(default_duration);
                field(0x200)?;
                let own_flags = field(0x400)?;
                let sample_flags = first_flags.take().or(own_flags).unwrap_or(default_flags);
                // This can be negative. Even in version 0, real values do not go beyond this range.
                let offset = field(0x800)?.unwrap_or(0) as i32;
                let shown = decode_time + i64::from(offset) - track.media_start;
                frames.push(Frame {
                    time: shown as f64 / track.timescale,
                    key: sample_flags & NOT_KEYFRAME == 0,
                });
                decode_time += i64::from(duration);
            }
        }
    }
    Some(())
}

fn fill(file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..])? {
            0 => break,
            count => filled += count,
        }
    }
    Ok(filled)
}

/// Type, header size and total size of a box.
fn box_header(data: &[u8]) -> Option<([u8; 4], usize, usize)> {
    let kind = data.get(4..8)?.try_into().ok()?;
    let (header, size) = match be32(data, 0)? {
        1 => (16, be64(data, 8)? as usize),
        size => (8, size as usize),
    };
    (size >= header).then_some((kind, header, size))
}

fn boxes(mut data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let (kind, header, size) = box_header(data)?;
        let content = data.get(header..size)?;
        data = &data[size..];
        Some((kind, content))
    })
}

fn child<'a>(data: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .find(|(kind, _)| kind == name)
        .map(|(_, content)| content)
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn be64(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir;

    fn boxed(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let mut out = (content.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend(kind);
        out.extend(content);
        out
    }

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    /// A segment with one frame.
    fn fragment(decode_time: u32, duration: u32, offset: u32, flags: u32) -> Vec<u8> {
        let traf = [
            boxed(b"tfhd", &words(&[0x8, 1, duration])),
            boxed(b"tfdt", &words(&[0, decode_time])),
            boxed(b"trun", &words(&[0x805, 1, 0, flags, offset])),
        ]
        .concat();
        let mut out = boxed(b"moof", &boxed(b"traf", &traf));
        out.extend(boxed(b"mdat", &[0; 5000]));
        out
    }

    #[test]
    fn frame_rate_ignores_slow_parts() {
        let frames = |rate: usize, from: usize, to: usize| {
            (from * rate..to * rate).map(move |i| i as f64 / rate as f64)
        };
        let mixed = Timeline::new(frames(30, 0, 60).chain(frames(60, 60, 101)).collect()).unwrap();
        assert_eq!(mixed.frame_rate(), Some(60.0));
        let slow = Timeline::new(frames(30, 0, 20).collect()).unwrap();
        assert_eq!(slow.frame_rate(), Some(30.0));
        assert_eq!(Timeline::new(vec![0.0, 0.5]).unwrap().frame_rate(), None);
    }

    #[test]
    fn reads_frames_in_display_order() {
        let dir = test_dir("timeline");
        let trak = [
            boxed(b"edts", &boxed(b"elst", &words(&[0, 1, 0, 20, 0x10000]))),
            boxed(b"mdia", &boxed(b"mdhd", &words(&[0, 0, 0, 1000, 0, 0]))),
        ]
        .concat();
        std::fs::write(dir.join("init"), boxed(b"moov", &boxed(b"trak", &trak))).unwrap();
        let first = [
            fragment(0, 10, 20, 0),
            fragment(10, 10, 40, NOT_KEYFRAME),
            fragment(20, 10, 15, NOT_KEYFRAME),
        ]
        .concat();
        // The last segment was cut off while being written.
        let mut second = fragment(1030, 10, 45, 0);
        second.extend(&fragment(1040, 10, 45, 0)[..60]);
        std::fs::write(dir.join("1"), first).unwrap();
        std::fs::write(dir.join("2"), second).unwrap();

        let timeline =
            Timeline::read(&dir.join("init"), &[dir.join("1"), dir.join("2")], None).unwrap();
        assert_eq!(timeline.frames, [0.0, 0.015, 0.03, 1.055]);
        assert_eq!(timeline.keyframes, [0, 3]);

        let segments = [dir.join("1"), dir.join("2")];
        let cut = Timeline::read(&dir.join("init"), &segments, Some(&(0.01..1.0))).unwrap();
        assert_eq!(cut.frames, [0.015, 0.03]);
        assert!(cut.keyframes.is_empty());
        assert_eq!((cut.time(0), cut.file_start()), (0.015, 0.0));
    }

    #[test]
    fn steps_between_keyframes() {
        let keys = [2, 30, 31, 60];
        let frames = (0..80).map(|i| Frame {
            time: f64::from(i) / 10.0,
            key: keys.contains(&i),
        });
        // Number 31, right next to it, is skipped.
        let timeline = Timeline::from_frames(frames.collect(), None).unwrap();
        assert_eq!(timeline.keyframe_from(2, 1), 30);
        assert_eq!(timeline.keyframe_from(30, 1), 60);
        assert_eq!(timeline.keyframe_from(5, 2), 60);
        assert_eq!(timeline.keyframe_from(60, 1), 79);
        assert_eq!(timeline.keyframe_from(79, -1), 60);
        assert_eq!(timeline.keyframe_from(31, -1), 30);
        assert_eq!(timeline.keyframe_from(30, -1), 2);
        assert_eq!(timeline.keyframe_from(60, -3), 0);
        assert_eq!(timeline.keyframe_from(0, -1), 0);
        assert!(timeline.is_keyframe_at(timeline.time(30)));
        assert!(!timeline.is_keyframe_at(timeline.time(29)));
    }

    #[test]
    fn finds_nearest_frames_and_lengths() {
        let timeline = Timeline::new(vec![5.0, 5.1, 5.3]).unwrap();
        assert_eq!(timeline.nearest(0.0), 0);
        assert_eq!(timeline.nearest(5.04), 0);
        assert_eq!(timeline.nearest(5.06), 1);
        assert_eq!(timeline.nearest(5.21), 2);
        assert_eq!(timeline.nearest(9.0), 2);
        assert!((timeline.elapsed(2) - 0.3).abs() < 1e-9);
        assert!((timeline.length(0, 1) - 0.3).abs() < 1e-9);
        assert!((timeline.length(2, 2) - 0.2).abs() < 1e-9);
        assert!(Timeline::new(Vec::new()).is_none());
    }
}
