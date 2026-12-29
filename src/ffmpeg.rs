//! 저장에 쓰는 ffmpeg 프로그램을 찾고, 이 PC에서 쓸 수 있는 인코더를 알아낸다.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// 높은 것부터.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Quality {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Codec {
    H264,
    H265,
    Av1,
}

pub const CODECS: [Codec; 3] = [Codec::H264, Codec::H265, Codec::Av1];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Encoder {
    /// NVIDIA GPU로 인코딩한다.
    Nvidia(Codec),
    /// CPU로 인코딩한다.
    Cpu(Codec),
}

/// GPU 인코더를 시험하는 크기. 이 크기를 처리하지 못하는 GPU에서는 CPU를 쓴다.
const GPU_TEST_SIZE: &str = "3840x2160";
const TEST_SIZE: &str = "640x360";

/// 4K 60fps에서 H.265와 AV1의 5.1 레벨이 허용하는 비트레이트.
const MAX_4K_BITRATE: u64 = 160_000_000;
const PIXELS_4K: u64 = 3840 * 2160;

impl Encoder {
    /// 코덱과 인코더가 달라도 같은 품질이면 화질이 비슷하도록 맞춘 값을 쓴다.
    ///
    /// `pixels`는 저장할 영상의 픽셀 수다.
    pub fn args(self, quality: Quality, pixels: u64) -> Vec<String> {
        let (name, values) = match self {
            Encoder::Nvidia(Codec::H264) => ("h264_nvenc", [26, 30, 34]),
            Encoder::Nvidia(Codec::H265) => ("hevc_nvenc", [25, 30, 34]),
            Encoder::Nvidia(Codec::Av1) => ("av1_nvenc", [33, 39, 44]),
            Encoder::Cpu(Codec::H264) => ("libx264", [20, 24, 28]),
            Encoder::Cpu(Codec::H265) => ("libx265", [20, 24, 28]),
            Encoder::Cpu(Codec::Av1) => ("libsvtav1", [31, 39, 46]),
        };
        let value = values[quality as usize].to_string();
        let mut args = strings(&["-c:v", name]);
        match self {
            Encoder::Nvidia(codec) => {
                args.extend(strings(&[
                    "-preset",
                    "p4",
                    "-tune",
                    "hq",
                    "-spatial-aq",
                    "1",
                    "-rc",
                    "vbr",
                    "-cq",
                    &value,
                    "-b:v",
                    "0",
                ]));
                // 최대 비트레이트를 정하지 않으면 드라이버가 낮은 상한을 써서, 품질을 높여도
                // 화질이 좋아지지 않는다.
                if codec != Codec::H264 {
                    let max = MAX_4K_BITRATE * pixels.clamp(PIXELS_4K / 8, PIXELS_4K) / PIXELS_4K;
                    let tier = if codec == Codec::H265 { "high" } else { "1" };
                    let max = max.to_string();
                    args.extend(strings(&[
                        "-tier", tier, "-maxrate", &max, "-bufsize", &max,
                    ]));
                }
            }
            Encoder::Cpu(codec) => {
                let preset = if codec == Codec::Av1 { "8" } else { "fast" };
                args.extend(strings(&["-preset", preset, "-crf", &value]));
                if codec == Codec::H265 {
                    args.extend(strings(&["-x265-params", "log-level=error"]));
                }
            }
        }
        if self.codec() == Codec::H265 {
            // Apple 기기는 `hvc1`로 표시된 H.265만 재생한다.
            args.extend(strings(&["-tag:v", "hvc1"]));
        }
        args
    }

    /// 이 크기를 처리할 수 있는지.
    fn supports(self, (width, height): (u32, u32)) -> bool {
        let max = match self {
            Encoder::Nvidia(Codec::H264) => 4096,
            Encoder::Nvidia(_) => 8192,
            Encoder::Cpu(_) => u32::MAX,
        };
        width <= max && height <= max
    }

    pub fn codec(self) -> Codec {
        match self {
            Encoder::Nvidia(codec) | Encoder::Cpu(codec) => codec,
        }
    }
}

/// 쓸 수 있는 ffmpeg.
#[derive(Debug, Clone)]
pub struct Ffmpeg {
    program: PathBuf,
    /// 쓸 수 있는 인코더. 코덱마다 먼저 쓸 것부터 있다.
    encoders: Vec<Encoder>,
    webp: bool,
    gif: bool,
}

impl Ffmpeg {
    /// ffmpeg을 찾아 인코더를 하나씩 실제로 실행해 본다. 1초쯤 걸릴 수 있다.
    ///
    /// 앱과 같은 폴더에 있는 것을 먼저 쓴다. 어디에도 없으면 `None`.
    pub fn find() -> Option<Self> {
        let name = if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        };
        let program = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join(name)))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| name.into());
        command(&program).arg("-version").output().ok()?;

        let works = |size: &str, args: &[String]| {
            command(&program)
                .args(["-v", "quiet", "-f", "lavfi", "-i"])
                .arg(format!("color=size={size}:rate=60"))
                .args(["-frames:v", "1", "-pix_fmt", "yuv420p"])
                .args(args)
                .args(["-f", "null", "-"])
                .status()
                .is_ok_and(|status| status.success())
        };
        let candidates = CODECS
            .map(|codec| {
                [
                    (Encoder::Nvidia(codec), GPU_TEST_SIZE),
                    (Encoder::Cpu(codec), TEST_SIZE),
                ]
            })
            .concat();
        let works = &works;
        let (encoders, webp, gif) = std::thread::scope(|scope| {
            let encoders: Vec<_> = candidates
                .into_iter()
                .map(|(encoder, size)| {
                    scope.spawn(move || {
                        works(size, &encoder.args(Quality::High, PIXELS_4K)).then_some(encoder)
                    })
                })
                .collect();
            let webp = scope.spawn(|| works(TEST_SIZE, &strings(&["-c:v", "libwebp"])));
            let gif =
                scope.spawn(|| works(TEST_SIZE, &strings(&["-pix_fmt", "rgb8", "-c:v", "gif"])));
            (
                encoders
                    .into_iter()
                    .filter_map(|thread| thread.join().unwrap())
                    .collect(),
                webp.join().unwrap(),
                gif.join().unwrap(),
            )
        });
        Some(Self {
            program,
            encoders,
            webp,
            gif,
        })
    }

    pub fn command(&self) -> Command {
        command(&self.program)
    }

    /// 가로와 세로가 `size`인 영상을 이 코덱으로 저장할 때 쓸 인코더.
    pub fn encoder(&self, codec: Codec, size: (u32, u32)) -> Option<Encoder> {
        self.encoders
            .iter()
            .copied()
            .find(|encoder| encoder.codec() == codec && encoder.supports(size))
    }

    /// GPU로 저장할 수 있는 코덱인데 영상이 너무 커서 CPU를 쓰는지.
    pub fn too_large_for_gpu(&self, codec: Codec, size: (u32, u32)) -> bool {
        let gpu = Encoder::Nvidia(codec);
        self.encoders.contains(&gpu) && !gpu.supports(size)
    }

    pub fn has_webp(&self) -> bool {
        self.webp
    }

    pub fn has_gif(&self) -> bool {
        self.gif
    }

    #[cfg(test)]
    pub fn with_encoders(encoders: &[Encoder]) -> Self {
        Self {
            program: PathBuf::new(),
            encoders: encoders.to_vec(),
            webp: true,
            gif: true,
        }
    }
}

fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // SVT-AV1은 오류가 아닌 안내도 stderr에 쓴다.
        .env("SVT_LOG", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_the_bitrate_by_output_size() {
        let max = |encoder: Encoder, pixels| {
            let args = encoder.args(Quality::High, pixels);
            let at = args.iter().position(|arg| arg == "-maxrate")?;
            Some(args[at + 1].clone())
        };
        let h265 = Encoder::Nvidia(Codec::H265);
        assert_eq!(max(h265, PIXELS_4K).unwrap(), "160000000");
        assert_eq!(max(h265, PIXELS_4K / 4).unwrap(), "40000000");
        assert_eq!(max(h265, 1).unwrap(), "20000000");
        assert_eq!(max(Encoder::Nvidia(Codec::H264), PIXELS_4K), None);
    }

    #[test]
    fn wide_h264_uses_the_cpu() {
        let gpu = CODECS.map(Encoder::Nvidia);
        let cpu = CODECS.map(Encoder::Cpu);
        let ffmpeg = Ffmpeg::with_encoders(&[gpu, cpu].concat());
        let (ultrawide, super_wide) = ((3440, 1440), (5120, 1440));
        assert_eq!(ffmpeg.encoder(Codec::H264, ultrawide), Some(gpu[0]));
        assert_eq!(ffmpeg.encoder(Codec::H264, super_wide), Some(cpu[0]));
        assert_eq!(ffmpeg.encoder(Codec::H265, super_wide), Some(gpu[1]));
        assert!(ffmpeg.too_large_for_gpu(Codec::H264, super_wide));
        assert!(!ffmpeg.too_large_for_gpu(Codec::H264, ultrawide));
        let gpu_only = Ffmpeg::with_encoders(&gpu);
        assert_eq!(gpu_only.encoder(Codec::H264, super_wide), None);
    }

    #[test]
    fn lower_quality_uses_a_higher_value() {
        for codec in CODECS {
            for encoder in [Encoder::Nvidia(codec), Encoder::Cpu(codec)] {
                let value = |quality| {
                    let args = encoder.args(quality, PIXELS_4K);
                    let at = args.iter().position(|arg| arg == "-cq" || arg == "-crf");
                    args[at.unwrap() + 1].parse::<u32>().unwrap()
                };
                assert!(value(Quality::High) < value(Quality::Medium));
                assert!(value(Quality::Medium) < value(Quality::Low));
            }
        }
    }
}
