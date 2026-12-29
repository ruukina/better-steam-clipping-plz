//! 저장할 파일의 이름. 클립이 둘 이상이면 뒤에 번호가 붙는다.

use std::any::TypeId;
use std::ops::Range;

use eframe::egui::TextBuffer;
use eframe::egui::text::CharIndex;

/// 파일 이름은 대부분의 파일 시스템에서 255바이트까지 쓸 수 있다. 번호와 확장자 자리를 남긴다.
const MAX_BYTES: usize = 200;

/// Linux와 Windows 어느 쪽에서도 쓸 수 있는 글자만 담는다.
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

    /// 앞뒤의 빈칸을 뺀, 파일 이름에 실제로 쓰는 부분.
    pub fn trimmed(&self) -> &str {
        self.0.trim()
    }

    /// 클립 `count`개 가운데 `number`번 클립의 파일 이름.
    pub fn for_clip(&self, number: usize, count: usize, extension: &str) -> String {
        format!("{}{}", self.trimmed(), ending(number, count, extension))
    }
}

/// 클립 `count`개 가운데 `number`번 클립의 파일 이름에서 직접 정한 이름 뒤에 붙는 부분.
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
