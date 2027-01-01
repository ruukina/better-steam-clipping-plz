# Better Steam Clipping Plz

English | [한국어](README.ko.md)

*Please improve the Steam recording editor. Until then...*

![The app's window](docs/images/en.webp)

An app for cutting the moments you want out of videos recorded with Steam and saving them as files.

This app was developed 100% by Claude.

## What it does

- Finds your recordings folder "automatically" from the Steam settings and shows all of your videos.
  - If several people use Steam on the PC, shows the videos of each user separately.
- Gives you more ways to move through a video than Steam does.
- Seeks fast.
- Lets you make up to 10 clips from one video and save them all at once.
- Saves to WebP and GIF as well as MP4, with a choice of size, FPS and quality for each.
- Shows Steam user markers and Steam achievement markers.
- Supports Big Picture Mode (and Gaming Mode on SteamOS).
  - You can save clips as files there!
  - It opens in full screen!
- Can be added to your Steam library as a non-Steam app and started from there.
  - If your library also shows this app from another PC on the same account through Remote Play, the app tells them apart and only adds or removes the one on this PC.
- Saves screenshots while you look through a video. Find the moment you want more easily and save it!

## What it does not do

- It does not manage your videos, such as deleting or moving them. Please do that in Steam.
- It does not modify the original videos. Clips are always saved as separate files in the folder you choose.
- There are no plans to open or edit video files that were not recorded with Steam.

## What you need

- Windows or Linux (64-bit)
- (Linux only) glibc 2.36 or later, ffmpeg

## Where it was tested

| Operating system | GPU |
|---|---|
| Windows 11 | NVIDIA RTX 5080 |
| Arch Linux (GNOME Wayland, gamescope session) | NVIDIA RTX 5080 |
| SteamOS 3.10 (Gaming Mode) | AMD RX 9070 XT |

## Download and run

1. Download the file for your operating system from [Releases](https://github.com/ruukina/better-steam-clipping-plz/releases).
1. Extract it to a folder of your choice and run `better-steam-clipping-plz`.
   - If Windows shows `Windows protected your PC`, press `More info` → `Run anyway`.

## Build and run

You need Rust 1.96 or later, libmpv 0.35 or later, and ffmpeg.

```sh
cargo install --locked --path .
better-steam-clipping-plz
```

See the [build guide](docs/BUILD.md) for details.

## How to use

### Move through a video

- Move through a video in the many ways the app offers.
  - With the mouse and the keyboard
  - By frame, second or keyframe
- The white vertical lines on the bar are Steam markers. They show when you unlocked an achievement, or the user markers you left in Steam.

### Make and save clips

1. Select a video from the list on the left. If a video you just recorded is not there, press `Refresh`.
1. Find the moment you want to clip and press `Add Clip`.
   - A start marker (green) and an end marker (red) appear, 30 seconds apart and centered on the current position.
1. Drag the green and red markers on the bar to set the range you want.
   - You can move the last marker you selected one frame at a time with the step buttons or the arrow keys.
1. Check the clip with `From Start` and `From Here` under `Play Clip`. `From Here` plays from the position you are looking at.
1. Press `Save Clips`, then choose the name, folder, formats and clips to save.

### Save a screenshot

1. Select a video from the list on the left. If a video you just recorded is not there, press `Refresh`.
1. Find the moment you want and pause.
1. Press the camera button (D).

The screenshot is saved right away as a PNG file in the folder where clips are saved, and its path and file name appear on the screen for a moment.

### Shortcuts

| Key | Action |
|---|---|
| Space, or click the video | Play or pause |
| A | Make a clip (`Add Clip`) |
| S | Open the save window (`Save Clips`) |
| D | Save the frame being shown as a screenshot (while paused) |
| C | Play the clip from its start (`From Start`) |
| V | Play the clip from the current position (`From Here`) |
| Delete | Delete the selected clip (press twice to confirm) |
| ←, → | Move by one frame |
| Shift + ←, → | Move by one second |
| Ctrl + ←, → | Move by keyframe |

## Menu

Press `☰` at the top left to open it.

- **Open Another Steam Recordings Folder**
  - Opens a folder of Steam videos on another PC or drive.
  - The folder must have a `clips` or `video` folder made by Steam.
- **Add This App To**
  - Adds the app to your Steam library, or to the Start menu (Windows) or app menu (Linux).
  - Exit Steam before you add the app to your Steam library.
    - If it is hard to exit Steam, as on SteamOS, follow the app's instructions to turn on debug mode and add it, then turn debug mode off again.
  - The app is portable, so you can move it to another folder. Add it again after moving it to update its location.
  - (Linux only) You can also add it from the command line. See `--help`.
- **Remove This App From**
  - Do this before you delete the app.
- **Language**
  - The app supports English and Korean.
  - `Automatic` uses the language set in Steam.

## Known issues

- **(Linux only) Some sizes of AV1 are saved on the CPU on AMD GPUs**
  - This is because of a [problem](https://ffmpeg.org/pipermail/ffmpeg-trac/2024-May/069198.html) where the AV1 encoder of AMD GPUs adds a line at the edge of the picture at some sizes.
  - For example, this happens when you save a 21:9 video (3440x1440) at 1080p.
  - To save faster on the GPU, choose H.264 or H.265.

## FAQ

### I want to edit other videos too

There are no plans to add this.

### Will there be other editing features, such as joining videos?

There are no plans to add editing features other than making clips.

### I want to keep my settings

This is being considered.

### A video being recorded while I play is not in the list

A video being recorded in the background appears in the list after you exit the game.

### Where are screenshots saved?

They are saved in the folder where clips are saved. The path appears on the screen for a moment when you save one.

### Saving MP4 takes a long time

Depending on your PC, the app may save on the CPU, which takes longer. If a codec in the save window says `(GPU)`, choose that one.

### Can I use a controller?

Controllers are not supported. Support is being considered.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE) for the full text.

This is an unofficial app and is not affiliated with Valve. Steam is a trademark of Valve Corporation.
