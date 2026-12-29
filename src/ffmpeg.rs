//! Finds the ffmpeg program used for saving, and the encoders that work on this PC.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Highest first.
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
    /// Encodes on an NVIDIA GPU.
    Nvidia(Codec),
    /// Encodes on the CPU.
    Cpu(Codec),
}

/// Size used to test GPU encoders. The CPU is used if the GPU cannot handle this size.
const GPU_TEST_SIZE: &str = "3840x2160";
const TEST_SIZE: &str = "640x360";

/// The bitrate allowed by level 5.1 of H.265 and AV1 at 4K 60 fps.
const MAX_4K_BITRATE: u64 = 160_000_000;
const PIXELS_4K: u64 = 3840 * 2160;

impl Encoder {
    /// The values are chosen so that the same quality looks similar with any codec and encoder.
    ///
    /// `pixels` is the number of pixels in the saved video.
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
                // Without a maximum bitrate, the driver uses a low limit, and raising the quality
                // does not make the picture better.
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
            // Apple devices only play H.265 marked as `hvc1`.
            args.extend(strings(&["-tag:v", "hvc1"]));
        }
        args
    }

    /// Whether it can handle this size.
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

/// An ffmpeg that can be used.
#[derive(Debug, Clone)]
pub struct Ffmpeg {
    program: PathBuf,
    /// The encoders that work. For each codec, the preferred one comes first.
    encoders: Vec<Encoder>,
    webp: bool,
    gif: bool,
}

impl Ffmpeg {
    /// Finds ffmpeg and tries each encoder. This can take about a second.
    ///
    /// The one in the same folder as the app comes first. `None` if there is none anywhere.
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

    /// The encoder for saving a video of `size` (width and height) with this codec.
    pub fn encoder(&self, codec: Codec, size: (u32, u32)) -> Option<Encoder> {
        self.encoders
            .iter()
            .copied()
            .find(|encoder| encoder.codec() == codec && encoder.supports(size))
    }

    /// Whether the video is too large for the GPU, so that the CPU is used for a codec the GPU
    /// supports.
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
        // SVT-AV1 also writes messages that are not errors to stderr.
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
