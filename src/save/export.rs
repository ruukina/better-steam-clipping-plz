//! Cuts clips and saves them to files.

use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use eframe::egui;

use crate::save::ffmpeg::{Encoder, Ffmpeg, Quality, strings};
use crate::save::output_config::{SCALER, gif, png, webp};
use crate::translation::tr;
use crate::video::playlist::{self, PlaylistDir};

/// The part to cut. Times are as written in the video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    /// Time of the first frame in the files.
    pub recording_start: f64,
    /// Time of the first frame of the clip.
    pub start: f64,
    /// Length until the last frame disappears.
    pub length: f64,
}

/// The aspect ratio stays the same as the source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Size {
    Original,
    Width(u32),
    Height(u32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Mp4 {
        encoder: Encoder,
        quality: Quality,
        sound: bool,
        /// Number of pixels in the saved video.
        pixels: u64,
    },
    WebP(Quality),
    Gif,
    /// Only the first frame.
    Png,
}

/// One file to make.
#[derive(Debug, Clone)]
pub struct Output {
    pub path: PathBuf,
    /// Whether a file with the same name may be replaced.
    pub replace: bool,
    pub span: Span,
    pub kind: Kind,
    pub size: Size,
    /// With `None`, every frame of the video is saved at its original time.
    pub frame_rate: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Waiting,
    /// Progress from 0 to 1.
    Running(f32),
    Done,
    Failed(String),
    Canceled,
}

/// Saves several files one after another. Dropping it cancels the work.
pub struct Export {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

struct Shared {
    state: Mutex<State>,
    ctx: egui::Context,
}

struct State {
    statuses: Vec<Status>,
    canceled: bool,
    ffmpeg: Option<Child>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, index: usize, status: Status) {
        self.lock().statuses[index] = status;
        self.ctx.request_repaint();
    }
}

impl Export {
    pub fn start(
        ffmpeg: Ffmpeg,
        manifest: PathBuf,
        outputs: Vec<Output>,
        ctx: egui::Context,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                statuses: vec![Status::Waiting; outputs.len()],
                canceled: false,
                ffmpeg: None,
            }),
            ctx,
        });
        let worker = {
            let shared = shared.clone();
            std::thread::spawn(move || save_all(&ffmpeg, &manifest, &outputs, &shared))
        };
        Self {
            shared,
            worker: Some(worker),
        }
    }

    /// Statuses in the same order as `outputs`.
    pub fn statuses(&self) -> Vec<Status> {
        self.shared.lock().statuses.clone()
    }

    /// Waits until every file is finished.
    pub fn wait(mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    /// Deletes the unfinished file and keeps the finished ones.
    pub fn cancel(&self) {
        let mut state = self.shared.lock();
        state.canceled = true;
        if let Some(ffmpeg) = &mut state.ffmpeg {
            let _ = ffmpeg.kill();
        }
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

enum Stop {
    Canceled,
    Failed(String),
}

impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Stop::Failed(error.to_string())
    }
}

fn save_all(ffmpeg: &Ffmpeg, manifest: &Path, outputs: &[Output], shared: &Shared) {
    // Kept apart from the playlist of the video being played. Screenshots can be saved at the same
    // time as clips.
    let screenshot = outputs.iter().any(|output| output.kind == Kind::Png);
    let purpose = if screenshot { "screenshot" } else { "save" };
    let source = PlaylistDir::create(purpose).and_then(|dir| {
        let playlist = dir.write(manifest)?;
        Ok((dir, playlist))
    });
    // Steam can delete files even while saving, so find out beforehand which ones are needed.
    let needed: Vec<Vec<PathBuf>> = outputs
        .iter()
        .map(|Output { span, .. }| {
            playlist::files_between(manifest, span.start, span.start + span.length)
                .unwrap_or_default()
        })
        .collect();
    for ((index, output), needed) in outputs.iter().enumerate().zip(&needed) {
        let missing = || needed.is_empty() || !needed.iter().all(|path| path.is_file());
        let result = match &source {
            _ if shared.lock().canceled => Err(Stop::Canceled),
            _ if missing() => Err(Stop::Failed(tr().video_files_not_found.to_owned())),
            Ok((dir, playlist)) => {
                shared.set(index, Status::Running(0.0));
                save(
                    ffmpeg,
                    playlist,
                    &dir.path().join("palette.png"),
                    output,
                    |command, from, to| {
                        let result = run(command, output.span.length, shared, |done| {
                            shared.set(index, Status::Running(from + (to - from) * done));
                        });
                        match result {
                            // ffmpeg skips missing segments and still reports success.
                            Ok(()) | Err(Stop::Failed(_)) if missing() => {
                                Err(Stop::Failed(tr().video_files_not_found.to_owned()))
                            }
                            result => result,
                        }
                    },
                )
            }
            Err(error) => Err(Stop::Failed(error.to_string())),
        };
        shared.set(
            index,
            match result {
                Ok(()) => Status::Done,
                Err(Stop::Canceled) => Status::Canceled,
                Err(Stop::Failed(message)) => Status::Failed(message),
            },
        );
    }
}

/// Writes to a temporary file beside the target and renames it only when it is complete.
///
/// `run` runs a command. It is also given the part of the whole progress that the command covers.
fn save(
    ffmpeg: &Ffmpeg,
    playlist: &Path,
    palette: &Path,
    output: &Output,
    run: impl Fn(&mut std::process::Command, f32, f32) -> Result<(), Stop>,
) -> Result<(), Stop> {
    let check = || {
        if !output.replace && output.path.exists() {
            Err(Stop::Failed(tr().file_exists.to_owned()))
        } else {
            Ok(())
        }
    };
    check()?;
    if !output.path.parent().is_some_and(Path::is_dir) {
        return Err(Stop::Failed(tr().folder_not_found.to_owned()));
    }

    let mut name = output.path.clone().into_os_string();
    name.push(".part");
    let part = PathBuf::from(name);
    let convert = || {
        let mut from = 0.0;
        if output.kind == Kind::Gif {
            // Doing this in one step would keep every frame in memory, so make the palette first.
            from = 0.4;
            let mut command = ffmpeg.command();
            command.args(input_args(&output.span)).arg(playlist);
            command.args(palette_args(output)).arg(palette);
            // The palette comes out once at the end, so progress is counted on an output that is
            // thrown away.
            command.args(["-map", "[frames]", "-f", "null", "-"]);
            run(&mut command, 0.0, from)?;
        }
        let mut command = ffmpeg.command();
        if let Kind::Mp4 { encoder, .. } = output.kind {
            command.args(encoder.device_args());
        }
        command.args(input_args(&output.span)).arg(playlist);
        if output.kind == Kind::Gif {
            command.arg("-i").arg(palette);
        }
        command.args(output_args(output)).arg(&part);
        run(&mut command, from, 1.0)?;
        check()?;
        Ok(std::fs::rename(&part, &output.path)?)
    };
    let result = convert();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// Waits until the end and reports progress.
fn run(
    command: &mut std::process::Command,
    length: f64,
    shared: &Shared,
    progress: impl Fn(f32),
) -> Result<(), Stop> {
    let (stdout, mut stderr) = {
        let mut state = shared.lock();
        if state.canceled {
            return Err(Stop::Canceled);
        }
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let pipes = (child.stdout.take(), child.stderr.take());
        state.ffmpeg = Some(child);
        pipes
    };
    // Read both at the same time, so that ffmpeg does not stop because one pipe is full.
    let errors = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(stderr) = &mut stderr {
            let _ = stderr.read_to_end(&mut text);
        }
        String::from_utf8_lossy(&text).into_owned()
    });
    for line in stdout
        .map(BufReader::new)
        .into_iter()
        .flat_map(|reader| reader.lines().map_while(Result::ok))
    {
        if let Some(seconds) = progress_seconds(&line) {
            progress((seconds / length).clamp(0.0, 1.0) as f32);
        }
    }
    let errors = errors.join().unwrap_or_default();
    let mut state = shared.lock();
    let status = state.ffmpeg.take().map(|mut child| child.wait());
    if state.canceled {
        return Err(Stop::Canceled);
    }
    match status {
        Some(Ok(status)) if status.success() => Ok(()),
        _ => Err(Stop::Failed(error_message(&errors))),
    }
}

/// The first error from ffmpeg. Most later errors are caused by the first.
fn error_message(errors: &str) -> String {
    let line = errors.lines().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or("ffmpeg stopped.");
    // ffmpeg puts an internal address in front, like `[mp4 @ 0x5578d8b67440]`.
    match line.split_once("] ") {
        Some((place, message)) if place.starts_with('[') => message.to_owned(),
        _ => line.to_owned(),
    }
}

/// Reads how much has been processed from a line of `-progress`.
fn progress_seconds(line: &str) -> Option<f64> {
    let microseconds: f64 = line.strip_prefix("out_time_us=")?.trim().parse().ok()?;
    Some(microseconds / 1e6)
}

/// Tolerance in seconds when comparing frame times. Larger than rounding errors and smaller than
/// the time between frames.
const TOLERANCE: f64 = 0.0005;
/// How much earlier to start reading, to include the keyframe before the clip. There is one about
/// every 3 seconds.
const LEAD_SECONDS: f64 = 6.0;

/// The arguments up to the playlist. The first frame of the clip becomes 0 seconds.
fn input_args(span: &Span) -> Vec<String> {
    let seek = (span.start - LEAD_SECONDS).max(span.recording_start);
    let mut args = strings(&[
        "-y",
        "-v",
        "error",
        "-nostats",
        "-stats_period",
        "0.2",
        "-progress",
        "pipe:1",
        "-copyts",
        "-noaccurate_seek",
        "-seek_timestamp",
        "1",
        "-itsoffset",
    ]);
    args.push(format!("{:.6}", TOLERANCE - span.start));
    args.extend(["-ss".to_owned(), format!("{seek:.6}"), "-i".to_owned()]);
    args
}

/// Filters that keep only the frames of the clip and change the FPS and size.
fn video_filter(output: &Output) -> String {
    let mut filter = format!(
        "[0:v:0]trim=start=0:end={:.6},setpts=PTS-STARTPTS",
        output.span.length
    );
    if let Some(rate) = output.frame_rate {
        filter += &format!(",fps={rate}");
    }
    let scale = match output.size {
        Size::Original => None,
        Size::Width(width) => Some(format!("{width}:-1")),
        Size::Height(height) => Some(format!("-2:{height}")),
    };
    // WebP has no color information and is always read as BT.601, so convert to keep the colors the
    // same.
    let color = match output.kind {
        Kind::WebP(_) => "out_color_matrix=bt601:out_range=tv",
        Kind::Png => "flags=lanczos+accurate_rnd+full_chroma_int",
        _ => "",
    };
    let options: Vec<String> = scale
        .map(|scale| format!("{scale}:flags={SCALER}"))
        .into_iter()
        .chain((!color.is_empty()).then(|| color.to_owned()))
        .collect();
    if !options.is_empty() {
        filter += &format!(",scale={}", options.join(":"));
    }
    match output.kind {
        Kind::Mp4 { encoder, .. } => filter += &format!(",{}", encoder.frame_filter()),
        Kind::WebP(_) => filter += ",format=yuv420p",
        // Without the sRGB mark, the file says BT.709, and some programs show it brighter than the
        // video.
        Kind::Png => filter += ",format=rgb24,setparams=color_trc=iec61966-2-1",
        Kind::Gif => {}
    }
    filter
}

/// Arguments that make the palette of a GIF. `[frames]` gives the frames used to count progress.
fn palette_args(output: &Output) -> Vec<String> {
    let filter = format!(
        "{},split[colors][frames];[colors]palettegen=max_colors={}[palette]",
        video_filter(output),
        gif::COLORS
    );
    let mut args = strings(&["-filter_complex"]);
    args.push(filter);
    args.extend(strings(&[
        "-map",
        "[palette]",
        "-frames:v",
        "1",
        "-update",
        "1",
        "-c:v",
        "png",
        "-f",
        "image2",
    ]));
    args
}

fn output_args(output: &Output) -> Vec<String> {
    let mut filter = video_filter(output);
    if output.kind == Kind::Gif {
        filter += &format!("[frames];[frames][1:v]paletteuse=dither={}", gif::DITHER);
    }
    filter += "[video]";
    let mut args = strings(&["-filter_complex", &filter, "-map", "[video]"]);
    match output.kind {
        Kind::Mp4 {
            encoder,
            quality,
            sound,
            pixels,
        } => {
            if sound {
                args.extend(strings(&["-map", "0:a:0?", "-c:a", "copy"]));
            }
            args.extend(encoder.args(quality, pixels));
            if output.frame_rate.is_none() {
                args.extend(strings(&[
                    "-fps_mode",
                    "passthrough",
                    "-enc_time_base",
                    "1:90000",
                ]));
            }
            args.extend(strings(&[
                "-video_track_timescale",
                "90000",
                "-movflags",
                "+faststart",
                "-f",
                "mp4",
            ]));
        }
        Kind::WebP(quality) => {
            args.extend(strings(&[
                "-c:v",
                "libwebp",
                "-preset",
                webp::PRESET,
                "-compression_level",
                &webp::COMPRESSION_LEVEL.to_string(),
                "-q:v",
                &webp::QUALITY[quality as usize].to_string(),
                "-loop",
                "0",
                "-f",
                "webp",
            ]));
        }
        Kind::Gif => args.extend(strings(&["-c:v", "gif", "-loop", "0", "-f", "gif"])),
        Kind::Png => args.extend(strings(&[
            "-frames:v",
            "1",
            "-update",
            "1",
            "-c:v",
            "png",
            "-compression_level",
            &png::COMPRESSION_LEVEL.to_string(),
            "-pred",
            png::PREDICTION,
            "-f",
            "image2",
        ])),
    }
    // Copied sound is also cut at the start and end of the clip.
    args.extend(strings(&["-ss", "0", "-t"]));
    args.push(format!("{:.6}", output.span.length));
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::ffmpeg::Codec;
    use crate::test_dir;

    fn output(kind: Kind) -> Output {
        Output {
            path: PathBuf::new(),
            replace: false,
            span: Span {
                recording_start: 0.0,
                start: 10.0,
                length: 2.5,
            },
            kind,
            size: Size::Original,
            frame_rate: None,
        }
    }

    fn mp4(sound: bool) -> Kind {
        Kind::Mp4 {
            encoder: Encoder::Cpu(Codec::H264),
            quality: Quality::High,
            sound,
            pixels: 1,
        }
    }

    #[test]
    fn trims_before_changing_frame_rate_and_size() {
        let mut output = output(mp4(true));
        assert_eq!(
            video_filter(&output),
            "[0:v:0]trim=start=0:end=2.500000,setpts=PTS-STARTPTS,format=yuv420p"
        );
        output.frame_rate = Some(30);
        output.size = Size::Height(720);
        assert_eq!(
            video_filter(&output),
            "[0:v:0]trim=start=0:end=2.500000,setpts=PTS-STARTPTS,fps=30,scale=-2:720:flags=SCALER,format=yuv420p"
                .replace("SCALER", SCALER)
        );
    }

    #[test]
    fn keeps_or_drops_sound() {
        let has_sound = |kind| output_args(&output(kind)).contains(&"0:a:0?".to_owned());
        assert!(has_sound(mp4(true)));
        assert!(!has_sound(mp4(false)));
        assert!(!has_sound(Kind::WebP(Quality::High)));
        assert!(!has_sound(Kind::Gif));
    }

    #[test]
    fn does_not_seek_before_the_recording() {
        let seek = |start| {
            let args = input_args(&Span {
                recording_start: 5.0,
                start,
                length: 1.0,
            });
            args[args.iter().position(|arg| arg == "-ss").unwrap() + 1].clone()
        };
        assert_eq!(seek(7.0), "5.000000");
        assert_eq!(seek(20.0), "14.000000");
    }

    #[test]
    fn reads_progress() {
        assert_eq!(progress_seconds("out_time_us=1500000"), Some(1.5));
        assert_eq!(progress_seconds("out_time_us=N/A"), None);
        assert_eq!(progress_seconds("frame=10"), None);
    }

    #[test]
    fn shows_the_first_error_without_its_place() {
        let errors = "\n[mp4 @ 0x55] Error: No space left on device\nConversion failed!\n";
        assert_eq!(error_message(errors), "Error: No space left on device");
        assert_eq!(error_message("plain [a] text"), "plain [a] text");
        assert_eq!(error_message(""), "ffmpeg stopped.");
    }

    fn save_with(output: &Output, run: impl Fn(&Path) -> Result<(), Stop>) -> Result<(), Stop> {
        let ffmpeg = Ffmpeg::with_encoders(&[]);
        save(
            &ffmpeg,
            Path::new("playlist"),
            Path::new("palette"),
            output,
            |command, _, _| run(Path::new(command.get_args().last().unwrap())),
        )
    }

    #[test]
    fn replaces_a_file_only_after_the_new_one_is_complete() {
        let folder = test_dir("export-replace");
        let mut output = output(mp4(true));
        output.path = folder.join("boss 01.mp4");
        output.replace = true;
        std::fs::write(&output.path, "old").unwrap();
        let read = || std::fs::read_to_string(&output.path).unwrap();
        let files = || std::fs::read_dir(&folder).unwrap().count();

        for stop in [|| Stop::Canceled, || Stop::Failed(String::new())] {
            let result = save_with(&output, |part| {
                std::fs::write(part, "half").unwrap();
                Err(stop())
            });
            assert!(result.is_err());
            assert_eq!((read().as_str(), files()), ("old", 1));
        }

        let result = save_with(&output, |part| {
            assert_eq!(read(), "old");
            std::fs::write(part, "new").unwrap();
            Ok(())
        });
        assert!(result.is_ok());
        assert_eq!((read().as_str(), files()), ("new", 1));
    }

    #[test]
    fn keeps_a_file_that_appeared_without_confirmation() {
        let folder = test_dir("export-keep");
        let mut output = output(mp4(true));
        output.path = folder.join("boss 01.mp4");
        let result = save_with(&output, |part| {
            std::fs::write(part, "new").unwrap();
            std::fs::write(&output.path, "other").unwrap();
            Ok(())
        });
        assert!(matches!(result, Err(Stop::Failed(_))));
        assert_eq!(std::fs::read_to_string(&output.path).unwrap(), "other");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }
}
