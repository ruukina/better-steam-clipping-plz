//! 클립을 잘라 파일로 저장한다.

use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use eframe::egui;

use crate::ffmpeg::{Encoder, Ffmpeg, Quality, strings};
use crate::playlist::{self, PlaylistDir};

/// 자를 구간. 시각은 영상에 적힌 그대로다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    /// 파일에 들어 있는 첫 프레임이 나오는 시각.
    pub recording_start: f64,
    /// 클립의 첫 프레임이 나오는 시각.
    pub start: f64,
    /// 마지막 프레임이 사라질 때까지의 길이.
    pub length: f64,
}

/// 가로세로 비율은 원본과 같다.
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
        /// 저장할 영상의 픽셀 수.
        pixels: u64,
    },
    WebP(Quality),
    Gif,
}

/// 만들 파일 하나.
#[derive(Debug, Clone)]
pub struct Output {
    pub path: PathBuf,
    /// 같은 이름의 파일이 있으면 바꿔도 되는지.
    pub replace: bool,
    pub span: Span,
    pub kind: Kind,
    pub size: Size,
    /// `None`이면 영상의 모든 프레임을 원래 시각 그대로 저장한다.
    pub frame_rate: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Waiting,
    /// 0부터 1까지의 진행률.
    Running(f32),
    Done,
    Failed(String),
    Canceled,
}

/// 여러 파일을 차례로 저장하는 작업. 해제하면 취소한다.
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

    /// `outputs`와 같은 순서의 상태.
    pub fn statuses(&self) -> Vec<Status> {
        self.shared.lock().statuses.clone()
    }

    /// 만들던 파일은 지우고, 이미 완성한 파일은 남긴다.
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

/// 저장할 구간의 영상 파일이 없어졌을 때 보여주는 이유.
const FILES_MISSING: &str = "Video files not found.";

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
    // 재생 중인 영상의 재생목록과 겹치지 않도록 따로 만든다.
    let source = PlaylistDir::create("save").and_then(|dir| {
        let playlist = dir.write(manifest)?;
        Ok((dir, playlist))
    });
    // Steam이 저장하는 동안에도 파일을 지울 수 있으므로, 필요한 파일을 미리 알아 둔다.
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
            _ if missing() => Err(Stop::Failed(FILES_MISSING.to_owned())),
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
                            // ffmpeg은 없어진 조각을 건너뛰고 성공했다고 알린다.
                            Ok(()) | Err(Stop::Failed(_)) if missing() => {
                                Err(Stop::Failed(FILES_MISSING.to_owned()))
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

/// 옆에 임시 파일로 만들고, 완성된 뒤에만 원래 이름으로 바꾼다.
///
/// `run`은 명령을 실행하고, 진행률이 파일 전체에서 차지하는 구간을 함께 받는다.
fn save(
    ffmpeg: &Ffmpeg,
    playlist: &Path,
    palette: &Path,
    output: &Output,
    run: impl Fn(&mut std::process::Command, f32, f32) -> Result<(), Stop>,
) -> Result<(), Stop> {
    let check = || {
        if !output.replace && output.path.exists() {
            Err(Stop::Failed("File already exists.".to_owned()))
        } else {
            Ok(())
        }
    };
    check()?;
    if !output.path.parent().is_some_and(Path::is_dir) {
        return Err(Stop::Failed("Folder not found.".to_owned()));
    }

    let mut name = output.path.clone().into_os_string();
    name.push(".part");
    let part = PathBuf::from(name);
    let convert = || {
        let mut from = 0.0;
        if output.kind == Kind::Gif {
            // 한 번에 만들면 모든 프레임을 메모리에 쌓아 두므로, 색상표를 먼저 만든다.
            from = 0.4;
            let mut command = ffmpeg.command();
            command.args(input_args(&output.span)).arg(playlist);
            command.args(palette_args(output)).arg(palette);
            // 색상표는 끝에 한 번 나오므로, 진행률은 버리는 출력으로 센다.
            command.args(["-map", "[frames]", "-f", "null", "-"]);
            run(&mut command, 0.0, from)?;
        }
        let mut command = ffmpeg.command();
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

/// 끝날 때까지 기다리면서 진행률을 알린다.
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
    // 한쪽 파이프가 가득 차서 ffmpeg이 멈추지 않도록 동시에 읽는다.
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

/// ffmpeg이 처음 알린 오류. 뒤의 오류는 대부분 처음 오류 때문에 생긴다.
fn error_message(errors: &str) -> String {
    let line = errors.lines().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or("ffmpeg stopped.");
    // 앞에는 `[mp4 @ 0x5578d8b67440]`처럼 ffmpeg 내부의 위치가 붙는다.
    match line.split_once("] ") {
        Some((place, message)) if place.starts_with('[') => message.to_owned(),
        _ => line.to_owned(),
    }
}

/// `-progress`가 알려주는 줄에서 지금까지 처리한 길이를 읽는다.
fn progress_seconds(line: &str) -> Option<f64> {
    let microseconds: f64 = line.strip_prefix("out_time_us=")?.trim().parse().ok()?;
    Some(microseconds / 1e6)
}

/// 프레임 시각을 비교할 때의 여유(초). 시각을 반올림한 오차보다 크고 프레임 간격보다 작다.
const TOLERANCE: f64 = 0.0005;
/// 클립 앞의 키프레임부터 읽도록 앞당기는 시간. 키프레임은 약 3초마다 있다.
const LEAD_SECONDS: f64 = 6.0;

/// 재생목록 바로 앞까지의 인자. 클립의 첫 프레임이 0초가 되게 한다.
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

/// 클립의 프레임만 남기고 FPS와 크기를 바꾸는 필터.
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
    // WebP는 색 정보를 담지 않고 항상 BT.601로 해석되므로, 색이 달라지지 않게 변환한다.
    let color = match output.kind {
        Kind::WebP(_) => "out_color_matrix=bt601:out_range=tv",
        _ => "",
    };
    let options: Vec<String> = scale
        .map(|scale| format!("{scale}:flags=lanczos"))
        .into_iter()
        .chain((!color.is_empty()).then(|| color.to_owned()))
        .collect();
    if !options.is_empty() {
        filter += &format!(",scale={}", options.join(":"));
    }
    if output.kind != Kind::Gif {
        filter += ",format=yuv420p";
    }
    filter
}

/// GIF의 색상표를 만드는 인자. `[frames]`에는 진행률을 세는 데 쓸 프레임이 나온다.
fn palette_args(output: &Output) -> Vec<String> {
    let filter = format!(
        "{},split[colors][frames];[colors]palettegen[palette]",
        video_filter(output)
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
        filter += "[frames];[frames][1:v]paletteuse";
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
            let quality = ["85", "70", "50"][quality as usize];
            args.extend(strings(&[
                "-c:v",
                "libwebp",
                "-preset",
                "picture",
                "-compression_level",
                "3",
                "-q:v",
                quality,
                "-loop",
                "0",
                "-f",
                "webp",
            ]));
        }
        Kind::Gif => args.extend(strings(&["-c:v", "gif", "-loop", "0", "-f", "gif"])),
    }
    // 복사하는 소리도 클립의 처음과 끝에서 자른다.
    args.extend(strings(&["-ss", "0", "-t"]));
    args.push(format!("{:.6}", output.span.length));
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg::Codec;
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
            "[0:v:0]trim=start=0:end=2.500000,setpts=PTS-STARTPTS,fps=30,scale=-2:720:flags=lanczos,format=yuv420p"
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
