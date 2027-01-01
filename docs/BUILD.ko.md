# 빌드하기

앱에 필요한 것을 준비하고, 빌드해서 실행하는 방법입니다.

명령은 모두 소스의 최상위 폴더에서 실행합니다.

이 문서는 `cargo install`이 설치하는 위치가 `PATH`에 있다고 가정합니다.

## 필요한 것

- **Rust 1.96 이상**
- **libmpv 0.35 이상** (client API 2.x)
  - 영상 재생에 필요합니다.
  - 다음 기능이 들어 있어야 합니다.
    - OpenGL 렌더링 (render API)
    - 입력: 로컬 파일의 HLS 재생목록, MP4 조각 파일 (fMP4)
    - 비디오 디코딩: H.264, H.265
    - 오디오 디코딩: AAC
    - 오디오 출력: PipeWire, PulseAudio, ALSA 중 하나 (Linux), WASAPI (Windows)
    - 하드웨어 디코딩 (선택): VA-API, NVDEC (Linux), D3D11VA (Windows). 없으면 CPU로 디코딩합니다.
- **ffmpeg**
  - 클립과 스크린샷 저장에 필요합니다.
  - 다음 인코더 가운데 있는 것만 저장 형식으로 고를 수 있습니다.
    - MP4 (H.264): `libx264`, `h264_nvenc`, `h264_vaapi` 중 하나
    - MP4 (H.265): `libx265`, `hevc_nvenc`, `hevc_vaapi` 중 하나
    - MP4 (AV1): `libsvtav1`, `av1_nvenc`, `av1_vaapi` 중 하나
    - WebP: `libwebp`
    - GIF: `gif`
    - 스크린샷: `png`
  - `nvenc`는 NVIDIA GPU, `vaapi`는 Linux에서 AMD나 Intel GPU를 위한 것입니다.

## Linux

1. libmpv와 ffmpeg을 설치합니다.
   - Arch Linux: `sudo pacman -S --needed mpv`
   - Debian, Ubuntu: `sudo apt install libmpv-dev ffmpeg`
1. 빌드해서 설치하고 실행합니다.

   ```sh
   cargo install --locked --path .
   better-steam-clipping-plz
   ```

## Windows

소스는 `C:\better-steam-clipping-plz`처럼 경로에 영문, 숫자, `-`, `_`, `.`만 있는 폴더에 둡니다.

1. Rust의 GNU toolchain을 설치합니다.

   ```powershell
   rustup toolchain install stable-x86_64-pc-windows-gnu
   ```

1. 다음을 받아서 소스의 최상위 폴더에 만든 `tools` 폴더에 풉니다. `확인할 파일`이 그 위치에 있도록 폴더를 만들거나 이름을 바꿉니다.

   | 받을 것 | 파일 이름 | 확인할 파일 |
   |---|---|---|
   | [MinGW-w64](https://github.com/brechtsanders/winlibs_mingw/releases) | `winlibs-x86_64-posix-seh-gcc-*-mingw-w64msvcrt-*.7z` | `tools\mingw64\bin\gcc.exe` |
   | [libmpv](https://github.com/shinchiro/mpv-winbuild-cmake/releases) | `mpv-dev-x86_64-<날짜>-*.7z` | `tools\mpv\libmpv-2.dll` |
   | [ffmpeg](https://github.com/GyanD/codexffmpeg/releases) | `ffmpeg-*-full_build.7z` | `tools\ffmpeg\bin\ffmpeg.exe` |

1. 빌드해서 설치합니다.

   ```powershell
   $env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnu"
   $env:PATH = "$PWD\tools\mingw64\bin;$PWD\tools\mpv;$env:PATH"
   $env:RUSTFLAGS = "-L native=$PWD\tools\mpv"
   cargo install --locked --path .
   ```

1. `libmpv-2.dll`과 `ffmpeg.exe`는 앱의 실행 파일과 같은 폴더에 있어야 합니다. 앱이 설치된 폴더에 두 파일을 복사합니다.

   ```powershell
   Copy-Item tools\mpv\libmpv-2.dll, tools\ffmpeg\bin\ffmpeg.exe "$env:USERPROFILE\.cargo\bin"
   ```

1. 실행합니다.

   ```powershell
   better-steam-clipping-plz
   ```
