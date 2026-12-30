//! Finds the ffmpeg program used for saving, and the encoders that work on this PC.

use std::ffi::OsStr;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::save::output_config::mp4::{cpu, nvidia, vaapi};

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
    /// Encodes on an AMD or Intel GPU through VA-API, only on Linux.
    Vaapi {
        codec: Codec,
        /// The number of the GPU, as in `/dev/dri/renderD128`.
        node: u32,
        /// The width and height have to be multiples of these. Otherwise, some GPUs and drivers
        /// save lines that are not part of the picture.
        step: (u32, u32),
    },
    /// Encodes on the CPU.
    Cpu(Codec),
}

/// Size used to test GPU encoders. The CPU is used if the GPU cannot handle this size.
const GPU_TEST_SIZE: &str = "3840x2160";
const TEST_SIZE: &str = "640x360";
/// Steps for the size of the saved video, and the size used to test each. The test size is not a
/// multiple of any larger step.
const SIZE_STEPS: [((u32, u32), (u32, u32)); 2] = [((2, 2), (1918, 1078)), ((8, 8), (1928, 1080))];
/// Used if none of [`SIZE_STEPS`] works. No GPU is known to need more.
const LARGEST_STEP: (u32, u32) = (64, 16);

const PIXELS_4K: u64 = 3840 * 2160;

impl Encoder {
    /// The arguments before the input.
    pub fn device_args(self) -> Vec<String> {
        match self {
            Encoder::Vaapi { node, .. } => {
                strings(&["-vaapi_device", &format!("/dev/dri/renderD{node}")])
            }
            Encoder::Nvidia(_) | Encoder::Cpu(_) => Vec::new(),
        }
    }

    /// The filters that give the encoder the frames it takes.
    pub fn frame_filter(self) -> &'static str {
        match self {
            Encoder::Vaapi { .. } => "format=nv12,hwupload",
            Encoder::Nvidia(_) | Encoder::Cpu(_) => "format=yuv420p",
        }
    }

    /// `pixels` is the number of pixels in the saved video.
    pub fn args(self, quality: Quality, pixels: u64) -> Vec<String> {
        let (name, values) = match self {
            Encoder::Nvidia(Codec::H264) => ("h264_nvenc", nvidia::H264_QUALITY),
            Encoder::Nvidia(Codec::H265) => ("hevc_nvenc", nvidia::H265_QUALITY),
            Encoder::Nvidia(Codec::Av1) => ("av1_nvenc", nvidia::AV1_QUALITY),
            Encoder::Vaapi { codec, .. } => match codec {
                Codec::H264 => ("h264_vaapi", vaapi::H264_QUALITY),
                Codec::H265 => ("hevc_vaapi", vaapi::H265_QUALITY),
                Codec::Av1 => ("av1_vaapi", vaapi::AV1_QUALITY),
            },
            Encoder::Cpu(Codec::H264) => ("libx264", cpu::H264_QUALITY),
            Encoder::Cpu(Codec::H265) => ("libx265", cpu::H265_QUALITY),
            Encoder::Cpu(Codec::Av1) => ("libsvtav1", cpu::AV1_QUALITY),
        };
        let value = values[quality as usize].to_string();
        let mut args = strings(&["-c:v", name]);
        match self {
            Encoder::Nvidia(codec) => {
                args.extend(strings(&[
                    "-preset",
                    nvidia::PRESET,
                    "-tune",
                    nvidia::TUNE,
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
                    let pixels = pixels.clamp(PIXELS_4K / 8, PIXELS_4K);
                    let max = (nvidia::MAX_4K_BITRATE * pixels / PIXELS_4K).to_string();
                    let tier = if codec == Codec::H265 { "high" } else { "1" };
                    args.extend(strings(&[
                        "-tier", tier, "-maxrate", &max, "-bufsize", &max,
                    ]));
                }
            }
            Encoder::Vaapi { .. } => {
                args.extend(strings(&["-rc_mode", "CQP", "-global_quality", &value]));
            }
            Encoder::Cpu(codec) => {
                let preset = match codec {
                    Codec::H264 => cpu::H264_PRESET,
                    Codec::H265 => cpu::H265_PRESET,
                    Codec::Av1 => cpu::AV1_PRESET,
                };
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
        let max = match self.codec() {
            _ if !self.on_gpu() => u32::MAX,
            Codec::H264 => 4096,
            Codec::H265 | Codec::Av1 => 8192,
        };
        let aligned = match self {
            Encoder::Vaapi { step, .. } => {
                width.is_multiple_of(step.0) && height.is_multiple_of(step.1)
            }
            _ => true,
        };
        width <= max && height <= max && aligned
    }

    pub fn codec(self) -> Codec {
        match self {
            Encoder::Nvidia(codec) | Encoder::Vaapi { codec, .. } | Encoder::Cpu(codec) => codec,
        }
    }

    pub fn on_gpu(self) -> bool {
        !matches!(self, Encoder::Cpu(_))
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

        let works = |size: &str, before: &[String], filter: &str, args: &[String]| {
            command(&program)
                .args(["-v", "quiet"])
                .args(before)
                .args(["-f", "lavfi", "-i"])
                .arg(format!("color=size={size}:rate=60"))
                .args(["-frames:v", "1", "-vf", filter])
                .args(args)
                .args(["-f", "null", "-"])
                .status()
                .is_ok_and(|status| status.success())
        };
        // The size is only wrong in the saved video itself, so read it back.
        let keeps_size = |encoder: Encoder, (width, height): (u32, u32)| {
            let video = command(&program)
                .args(["-v", "quiet"])
                .args(encoder.device_args())
                .args(["-f", "lavfi", "-i"])
                .arg(format!("color=size={width}x{height}:rate=60"))
                .args(["-frames:v", "1", "-vf", encoder.frame_filter()])
                .args(encoder.args(Quality::High, PIXELS_4K))
                .args(["-f", "matroska", "-"])
                .stdout(Stdio::piped())
                .output();
            let Ok(video) = video else {
                return false;
            };
            let mut decoder = command(&program);
            decoder
                .args(["-v", "quiet", "-i", "-"])
                .args(["-pix_fmt", "yuv420p", "-f", "rawvideo", "-"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
            let picture = decoder.spawn().and_then(|mut decoder| {
                if let Some(mut stdin) = decoder.stdin.take() {
                    stdin.write_all(&video.stdout)?;
                }
                decoder.wait_with_output()
            });
            picture.is_ok_and(|picture| {
                picture.stdout.len() as u64 == u64::from(width * height * 3 / 2)
            })
        };
        let nodes = render_nodes();
        let candidates = CODECS
            .map(|codec| {
                let vaapi = nodes.iter().map(|node| Encoder::Vaapi {
                    codec,
                    node: *node,
                    step: LARGEST_STEP,
                });
                std::iter::once(Encoder::Nvidia(codec))
                    .chain(vaapi)
                    .chain([Encoder::Cpu(codec)])
                    .collect::<Vec<_>>()
            })
            .concat();
        let (works, keeps_size) = (&works, &keeps_size);
        let (encoders, webp, gif) = std::thread::scope(|scope| {
            let encoders: Vec<_> = candidates
                .into_iter()
                .map(|encoder| {
                    let size = if encoder.on_gpu() {
                        GPU_TEST_SIZE
                    } else {
                        TEST_SIZE
                    };
                    scope.spawn(move || {
                        works(
                            size,
                            &encoder.device_args(),
                            encoder.frame_filter(),
                            &encoder.args(Quality::High, PIXELS_4K),
                        )
                        .then(|| match encoder {
                            Encoder::Vaapi { codec, node, .. } => Encoder::Vaapi {
                                codec,
                                node,
                                step: (SIZE_STEPS.into_iter())
                                    .find(|(_, size)| keeps_size(encoder, *size))
                                    .map_or(LARGEST_STEP, |(step, _)| step),
                            },
                            _ => encoder,
                        })
                    })
                })
                .collect();
            let image = |format, name| works(TEST_SIZE, &[], format, &strings(&["-c:v", name]));
            let webp = scope.spawn(move || image("format=yuv420p", "libwebp"));
            let gif = scope.spawn(move || image("format=rgb8", "gif"));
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

    /// Whether the CPU is used only because of the size, for a codec the GPU supports.
    pub fn size_needs_cpu(&self, codec: Codec, size: (u32, u32)) -> bool {
        let mut gpu = (self.encoders.iter())
            .filter(|encoder| encoder.codec() == codec && encoder.on_gpu())
            .peekable();
        gpu.peek().is_some() && gpu.all(|encoder| !encoder.supports(size))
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

/// The numbers of the GPUs that can be used through VA-API. Empty on Windows.
fn render_nodes() -> Vec<u32> {
    let mut nodes: Vec<u32> = std::fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()?.strip_prefix("renderD")?.parse().ok()
        })
        .collect();
    nodes.sort_unstable();
    nodes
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
        command.creation_flags(crate::CREATE_NO_WINDOW);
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
        let limit = |divisor: u64| Some((nvidia::MAX_4K_BITRATE / divisor).to_string());
        assert_eq!(max(h265, PIXELS_4K * 4), limit(1));
        assert_eq!(max(h265, PIXELS_4K), limit(1));
        assert_eq!(max(h265, PIXELS_4K / 4), limit(4));
        assert_eq!(max(h265, 1), limit(8));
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
        assert!(ffmpeg.size_needs_cpu(Codec::H264, super_wide));
        assert!(!ffmpeg.size_needs_cpu(Codec::H264, ultrawide));
        let gpu_only = Ffmpeg::with_encoders(&gpu);
        assert_eq!(gpu_only.encoder(Codec::H264, super_wide), None);

        let vaapi = CODECS.map(|codec| Encoder::Vaapi {
            codec,
            node: 128,
            step: if codec == Codec::Av1 { (8, 8) } else { (2, 2) },
        });
        let ffmpeg = Ffmpeg::with_encoders(&[vaapi, cpu].concat());
        assert_eq!(ffmpeg.encoder(Codec::H264, ultrawide), Some(vaapi[0]));
        assert_eq!(ffmpeg.encoder(Codec::H264, super_wide), Some(cpu[0]));
        assert!(ffmpeg.size_needs_cpu(Codec::H264, super_wide));
        assert!(!ffmpeg.size_needs_cpu(Codec::H265, super_wide));
        assert_eq!(ffmpeg.encoder(Codec::H265, (1920, 1080)), Some(vaapi[1]));
        assert_eq!(ffmpeg.encoder(Codec::Av1, (1920, 1080)), Some(vaapi[2]));
        assert_eq!(ffmpeg.encoder(Codec::Av1, (2580, 1080)), Some(cpu[2]));
        assert!(ffmpeg.size_needs_cpu(Codec::Av1, (2580, 1080)));
    }
}
