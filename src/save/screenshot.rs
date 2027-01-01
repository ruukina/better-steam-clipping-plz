//! Saves the frame being shown as a PNG file, without a dialog.

use std::path::{Path, PathBuf};

use eframe::egui;

use crate::save::export::{Export, Kind, Output, Size, Span, Status};
use crate::save::ffmpeg::Ffmpeg;
use crate::translation::tr;

/// A screenshot being saved.
pub struct Screenshot {
    export: Export,
    path: PathBuf,
}

impl Screenshot {
    /// `manifest` is the `session.mpd` of the video, `frame` covers the frame to save, and `name`
    /// has no extension.
    pub fn start(
        ffmpeg: &Ffmpeg,
        manifest: PathBuf,
        frame: Span,
        folder: &Path,
        name: &str,
        ctx: &egui::Context,
    ) -> Self {
        let path = free_path(folder, name, Path::exists);
        let output = Output {
            path: path.clone(),
            replace: false,
            span: frame,
            kind: Kind::Png,
            size: Size::Original,
            frame_rate: None,
        };
        let export = Export::start(ffmpeg.clone(), manifest, vec![output], ctx.clone());
        Self { export, path }
    }

    /// The saved file, or why it could not be saved. `None` while it is being saved.
    pub fn result(&self) -> Option<Result<PathBuf, String>> {
        match self.export.statuses().into_iter().next()? {
            Status::Done => Some(Ok(self.path.clone())),
            Status::Failed(error) => Some(Err((tr().screenshot_failed)(&error))),
            Status::Waiting | Status::Running(_) | Status::Canceled => None,
        }
    }

    /// Waits until it is saved.
    pub fn finish(self) {
        self.export.wait();
    }
}

/// Adds a number if the name is taken.
fn free_path(folder: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let mut path = folder.join(format!("{name}.png"));
    let mut number = 2;
    while taken(&path) {
        path = folder.join(format!("{name} ({number}).png"));
        number += 1;
    }
    path
}

/// A position in a video as a part of a file name.
pub fn position_text(seconds: f64) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}.{:02}.{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_names_that_are_taken() {
        let folder = Path::new("folder");
        let taken = [folder.join("a.png"), folder.join("a (2).png")];
        let path = |name| free_path(folder, name, |path| taken.iter().any(|taken| taken == path));
        assert_eq!(path("a"), folder.join("a (3).png"));
        assert_eq!(path("b"), folder.join("b.png"));
    }

    #[test]
    fn position_has_no_characters_that_file_names_cannot_have() {
        assert_eq!(position_text(754.5674), "00.12.34.567");
        assert_eq!(position_text(3_600.0), "01.00.00.000");
    }
}
