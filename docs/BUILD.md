# Building

How to get what the app needs, then build and run it.

Run all commands in the top folder of the source.

This guide assumes that the location where `cargo install` installs programs is in your `PATH`.

## What you need

- **Rust 1.95 or later**
- **libmpv 0.35 or later** (client API 2.x)
  - Needed to play videos.
  - It must include:
    - OpenGL rendering (render API)
    - Input: HLS playlists and fragmented MP4 (fMP4) from local files
    - Video decoding: H.264, H.265
    - Audio decoding: AAC
    - Audio output: one of PipeWire, PulseAudio or ALSA (Linux), WASAPI (Windows)
    - Hardware decoding (optional): VA-API, NVDEC (Linux), D3D11VA (Windows). Without it, videos are decoded on the CPU.
- **ffmpeg**
  - Needed to save clips and screenshots.
  - You can save only in the formats whose encoder is available.
    - MP4 (H.264): one of `libx264`, `h264_nvenc` or `h264_vaapi`
    - MP4 (H.265): one of `libx265`, `hevc_nvenc` or `hevc_vaapi`
    - MP4 (AV1): one of `libsvtav1`, `av1_nvenc` or `av1_vaapi`
    - WebP: `libwebp`
    - GIF: `gif`
    - Screenshots: `png`
  - `nvenc` is for NVIDIA GPUs, and `vaapi` is for AMD and Intel GPUs on Linux.

## Linux

1. Install libmpv and ffmpeg.
   - Arch Linux: `sudo pacman -S --needed mpv`
   - Debian, Ubuntu: `sudo apt install libmpv-dev ffmpeg`
1. Build, install and run the app.

   ```sh
   cargo install --locked --path .
   better-steam-clipping-plz
   ```

## Windows

Put the source in a folder whose path has only English letters, numbers, `-`, `_` and `.`, such as `C:\better-steam-clipping-plz`.

1. Install the GNU toolchain for Rust.

   ```powershell
   rustup toolchain install stable-x86_64-pc-windows-gnu
   ```

1. Make a `tools` folder in the top folder of the source, then download the following and extract them there. If a file under `File to check` is not in that location, rename the folders to match.

   | Download | File name | File to check |
   |---|---|---|
   | [MinGW-w64](https://github.com/brechtsanders/winlibs_mingw/releases) | Has `x86_64-posix-seh` and `msvcrt` | `tools\mingw64\bin\gcc.exe` |
   | [libmpv](https://github.com/shinchiro/mpv-winbuild-cmake/releases) | Starts with `mpv-dev-x86_64` and does not have `-v3` | `tools\mpv\libmpv-2.dll` |
   | [ffmpeg](https://github.com/GyanD/codexffmpeg/releases) | Has `essentials_build` | `tools\ffmpeg\bin\ffmpeg.exe` |

1. Build and install the app.

   ```powershell
   $env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnu"
   $env:PATH = "$PWD\tools\mingw64\bin;$PWD\tools\mpv;$env:PATH"
   $env:RUSTFLAGS = "-L native=$PWD\tools\mpv"
   cargo install --locked --path .
   ```

1. `libmpv-2.dll` and `ffmpeg.exe` must be in the same folder as the app's executable. Copy both files to the folder where the app was installed.

   ```powershell
   Copy-Item tools\mpv\libmpv-2.dll, tools\ffmpeg\bin\ffmpeg.exe "$env:USERPROFILE\.cargo\bin"
   ```

1. Run the app.

   ```powershell
   better-steam-clipping-plz
   ```
