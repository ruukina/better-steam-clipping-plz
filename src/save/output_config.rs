//! Every adjustable value of the saved files, in one place: what the save dialog offers for each
//! format, what is chosen at first, and how files are encoded.
//!
//! A `QUALITY` has one value for each of high, medium and low, in this order.

use crate::save::export::Size;
use crate::save::ffmpeg::{Codec, Quality};

/// How frames are resized. One of the `flags` of ffmpeg's `scale` filter.
pub const SCALER: &str = "lanczos";

pub mod mp4 {
    use super::*;

    /// Whether it is checked each time the dialog opens.
    pub const CHECKED: bool = true;
    /// Largest first. Only even heights can be encoded.
    pub const SIZES: &[Size] = &[
        Size::Original,
        Size::Height(2160),
        Size::Height(1440),
        Size::Height(1080),
        Size::Height(720),
    ];
    pub const DEFAULT_SIZE: Size = Size::Original;
    /// Highest first.
    pub const FRAME_RATES: &[u32] = &[60, 30];
    pub const DEFAULT_FRAME_RATE: u32 = 60;
    pub const DEFAULT_QUALITY: Quality = Quality::High;
    pub const DEFAULT_CODEC: Codec = Codec::H264;
    pub const DEFAULT_SOUND: bool = true;

    // The qualities are chosen so that the same quality looks similar with any codec and encoder.
    // The scales of the encoders differ. A lower value is a better picture and a larger file.

    /// Encoding on an NVIDIA GPU.
    pub mod nvidia {
        /// `-cq`, from 1 to 51 for H.264 and H.265 and from 1 to 63 for AV1.
        pub const H264_QUALITY: [u32; 3] = [26, 30, 34];
        pub const H265_QUALITY: [u32; 3] = [25, 30, 34];
        pub const AV1_QUALITY: [u32; 3] = [33, 39, 44];
        /// From `p1`, the fastest, to `p7`, the best picture for the file size.
        pub const PRESET: &str = "p4";
        pub const TUNE: &str = "hq";
        /// Highest bitrate of H.265 and AV1 at 4K. Smaller videos get less, in proportion to the
        /// number of pixels. This is the limit of level 5.1 at 4K 60 fps.
        pub const MAX_4K_BITRATE: u64 = 160_000_000;
    }

    /// Encoding on an AMD or Intel GPU on Linux. A constant quantizer works with every driver.
    pub mod vaapi {
        /// From 0 to 51.
        pub const H264_QUALITY: [u32; 3] = [22, 26, 30];
        pub const H265_QUALITY: [u32; 3] = [23, 27, 31];
        /// From 0 to 255.
        pub const AV1_QUALITY: [u32; 3] = [65, 105, 130];
    }

    /// Encoding on the CPU.
    pub mod cpu {
        /// `-crf`, from 0 to 51 for H.264 and H.265 and from 1 to 63 for AV1.
        pub const H264_QUALITY: [u32; 3] = [20, 24, 28];
        pub const H265_QUALITY: [u32; 3] = [20, 24, 28];
        pub const AV1_QUALITY: [u32; 3] = [31, 39, 46];
        /// From `ultrafast` to `veryslow`. Slower makes smaller files.
        pub const H264_PRESET: &str = "fast";
        pub const H265_PRESET: &str = "fast";
        /// From `0`, the slowest, to `13`, the fastest.
        pub const AV1_PRESET: &str = "8";
    }
}

pub mod webp {
    use super::*;

    /// Whether it is checked each time the dialog opens.
    pub const CHECKED: bool = false;
    /// Largest first.
    pub const SIZES: &[Size] = &[
        Size::Width(1280),
        Size::Width(800),
        Size::Width(640),
        Size::Width(500),
    ];
    pub const DEFAULT_SIZE: Size = Size::Width(800);
    /// Highest first.
    pub const FRAME_RATES: &[u32] = &[30, 24, 15, 12];
    pub const DEFAULT_FRAME_RATE: u32 = 24;
    pub const DEFAULT_QUALITY: Quality = Quality::Medium;

    /// From 0 to 100. A higher value is a better picture and a larger file.
    pub const QUALITY: [u32; 3] = [85, 70, 50];
    /// One of `default`, `picture`, `photo`, `drawing`, `icon` and `text`.
    pub const PRESET: &str = "picture";
    /// From 0, the fastest, to 6, the smallest file.
    pub const COMPRESSION_LEVEL: u32 = 3;
}

pub mod gif {
    use super::*;

    /// Whether it is checked each time the dialog opens.
    pub const CHECKED: bool = false;
    /// Largest first.
    pub const SIZES: &[Size] = &[
        Size::Width(800),
        Size::Width(640),
        Size::Width(500),
        Size::Width(320),
    ];
    pub const DEFAULT_SIZE: Size = Size::Width(500);
    /// Highest first. A GIF counts time in 1/100 seconds.
    pub const FRAME_RATES: &[u32] = &[20, 15, 12, 10];
    pub const DEFAULT_FRAME_RATE: u32 = 12;

    /// Number of colors in the whole file, up to 256. Fewer colors make a smaller file.
    pub const COLORS: u32 = 256;
    /// How missing colors are imitated: `sierra2_4a`, `floyd_steinberg`, `bayer`, `none` and so on.
    /// `none` makes a smaller file with visible bands of color.
    pub const DITHER: &str = "sierra2_4a";
}

/// Screenshots.
pub mod png {
    /// From `1`, the fastest, to `9`, the smallest files. The picture is always the same. `1` takes
    /// a fifth of the time of ffmpeg's default and makes files about 18% larger.
    pub const COMPRESSION_LEVEL: u32 = 1;
    pub const PREDICTION: &str = "mixed";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_sorted_and_contain_the_default() {
        let check = |sizes: &[Size], size, rates: &[u32], rate| {
            let length = |size: &Size| match size {
                Size::Original => u32::MAX,
                Size::Width(length) | Size::Height(length) => *length,
            };
            assert!(sizes.is_sorted_by(|a, b| length(a) > length(b)));
            assert!(rates.is_sorted_by(|a, b| a > b));
            assert!(sizes.contains(&size) && rates.contains(&rate));
        };
        check(
            mp4::SIZES,
            mp4::DEFAULT_SIZE,
            mp4::FRAME_RATES,
            mp4::DEFAULT_FRAME_RATE,
        );
        check(
            webp::SIZES,
            webp::DEFAULT_SIZE,
            webp::FRAME_RATES,
            webp::DEFAULT_FRAME_RATE,
        );
        check(
            gif::SIZES,
            gif::DEFAULT_SIZE,
            gif::FRAME_RATES,
            gif::DEFAULT_FRAME_RATE,
        );
    }

    #[test]
    fn mp4_sizes_can_be_encoded() {
        let even = |size: &Size| match size {
            Size::Original => true,
            Size::Height(height) => height % 2 == 0,
            Size::Width(_) => false,
        };
        assert!(mp4::SIZES.iter().all(even));
    }

    #[test]
    fn qualities_go_from_high_to_low() {
        for values in [
            mp4::nvidia::H264_QUALITY,
            mp4::nvidia::H265_QUALITY,
            mp4::nvidia::AV1_QUALITY,
            mp4::vaapi::H264_QUALITY,
            mp4::vaapi::H265_QUALITY,
            mp4::vaapi::AV1_QUALITY,
            mp4::cpu::H264_QUALITY,
            mp4::cpu::H265_QUALITY,
            mp4::cpu::AV1_QUALITY,
        ] {
            assert!(values.is_sorted_by(|a, b| a < b));
        }
        assert!(webp::QUALITY.is_sorted_by(|a, b| a > b));
    }
}
