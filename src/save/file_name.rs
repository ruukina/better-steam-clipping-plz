//! Names of saved files. With two or more clips, a number is added.

use std::any::TypeId;
use std::ops::Range;

use eframe::egui::TextBuffer;
use eframe::egui::text::CharIndex;

/// Most file systems allow file names of up to 255 bytes. This leaves room for the number and the
/// extension.
const MAX_BYTES: usize = 200;

/// Holds only characters that work on both Linux and Windows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileName(String);

impl FileName {
    pub fn new(text: &str) -> Self {
        let mut name = Self::default();
        name.insert_text(text, CharIndex(0));
        name
    }

    pub fn is_empty(&self) -> bool {
        self.trimmed().is_empty()
    }

    /// The part used in the file name, without spaces at both ends.
    pub fn trimmed(&self) -> &str {
        self.0.trim()
    }

    /// File name of clip `number` out of `count`.
    pub fn for_clip(&self, number: usize, count: usize, extension: &str) -> String {
        format!("{}{}", self.trimmed(), ending(number, count, extension))
    }
}

/// What follows the chosen name in the file name of clip `number` out of `count`.
///
/// The name ends with a time, and after a space the number would look like a part of it.
pub fn ending(number: usize, count: usize, extension: &str) -> String {
    if count == 1 {
        format!(".{extension}")
    } else {
        format!(".{number:02}.{extension}")
    }
}

fn is_allowed(c: char) -> bool {
    !c.is_control() && !r#"<>:"/\|?*"#.contains(c)
}

impl TextBuffer for FileName {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        &self.0
    }

    fn insert_text(&mut self, text: &str, char_index: CharIndex) -> usize {
        let mut room = MAX_BYTES.saturating_sub(self.0.len());
        let allowed: String = text
            .chars()
            .filter(|c| is_allowed(*c))
            .take_while(|c| {
                let fits = c.len_utf8() <= room;
                room = room.saturating_sub(c.len_utf8());
                fits
            })
            .collect();
        self.0.insert_text(&allowed, char_index)
    }

    fn delete_char_range(&mut self, char_range: Range<CharIndex>) {
        self.0.delete_char_range(char_range);
    }

    fn type_id(&self) -> TypeId {
        TypeId::of::<Self>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_characters_allowed_in_file_names() {
        let name = FileName::new("Onimusha: Way of the Sword\n 보스전? <1/2>");
        assert_eq!(name.as_str(), "Onimusha Way of the Sword 보스전 12");
        assert_eq!(
            name.for_clip(3, 3, "mp4"),
            "Onimusha Way of the Sword 보스전 12.03.mp4"
        );
        assert_eq!(FileName::new(" a ").for_clip(10, 10, "gif"), "a.10.gif");
        assert!(FileName::new(" ?? ").is_empty());
    }

    #[test]
    fn only_clip_has_no_number() {
        let name = FileName::new(" a ");
        assert_eq!(name.for_clip(1, 1, "mp4"), "a.mp4");
        assert_eq!(name.for_clip(1, 2, "mp4"), "a.01.mp4");
    }

    #[test]
    fn reports_how_many_characters_were_inserted() {
        let mut name = FileName::new("ab");
        assert_eq!(name.insert_text("1:2", CharIndex(1)), 2);
        assert_eq!(name.as_str(), "a12b");
    }

    #[test]
    fn stays_within_the_file_name_limit() {
        let name = FileName::new(&"가".repeat(300));
        assert_eq!(name.as_str().chars().count(), MAX_BYTES / 3);
        assert!(name.for_clip(10, 10, "webp").len() < 255);
    }
}
