//! The texts shown in the window.
//!
//! Each language is one file. To add a language, copy `en.rs`, translate it and add an entry to
//! [`LANGUAGES`]. A missing text does not compile.

mod en;
mod ko;

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Language {
    /// The name used in the settings of this app and of the system.
    code: &'static str,
    /// The name used in Steam's settings and files.
    steam: &'static str,
    /// The name of the language in that language.
    name: &'static str,
    text: &'static Text,
}

/// The first language is also shown to users whose language is not supported.
const LANGUAGES: &[Language] = &[
    Language {
        code: "en",
        steam: "english",
        name: "English",
        text: &en::TEXT,
    },
    Language {
        code: "ko",
        steam: "koreana",
        name: "한국어",
        text: &ko::TEXT,
    },
];

/// Index in [`LANGUAGES`].
static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// The texts of the current language.
pub fn tr() -> &'static Text {
    current().text
}

/// The name of the current language in Steam's files.
pub fn steam_language() -> &'static str {
    current().steam
}

fn current() -> &'static Language {
    &LANGUAGES[CURRENT.load(Ordering::Relaxed)]
}

/// Sets the language. `chosen` is the code of the language chosen in this app, and `steam` is the
/// language of Steam.
pub fn set_language(chosen: Option<&str>, steam: Option<&str>) {
    let language = choose(chosen, steam, sys_locale::get_locales());
    CURRENT.store(language, Ordering::Relaxed);
}

/// The codes and names of the languages.
pub fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    (LANGUAGES.iter()).map(|language| (language.code, language.name))
}

/// Follows the first one that is set: the chosen language, the language of Steam, the language of
/// the system.
///
/// An unsupported chosen language counts as not set.
fn choose(
    chosen: Option<&str>,
    steam: Option<&str>,
    system: impl IntoIterator<Item = String>,
) -> usize {
    let find = |tag: &str| LANGUAGES.iter().position(|language| language.is(tag));
    let found = if let Some(language) = chosen.and_then(find) {
        Some(language)
    } else if let Some(steam) = steam {
        LANGUAGES
            .iter()
            .position(|language| language.steam == steam)
    } else {
        system.into_iter().find_map(|tag| find(&tag))
    };
    found.unwrap_or(0)
}

impl Language {
    /// `ko` also matches `ko-KR` and `ko_KR.UTF-8`.
    fn is(&self, tag: &str) -> bool {
        tag.split_at_checked(self.code.len())
            .is_some_and(|(code, rest)| {
                code.eq_ignore_ascii_case(self.code)
                    && (rest.is_empty() || rest.starts_with(['-', '_', '.']))
            })
    }
}

/// The languages and their descriptions of the app. The app menu shows the one for the language of
/// the desktop.
#[cfg(not(windows))]
pub fn app_comments() -> impl Iterator<Item = (&'static str, &'static str)> {
    (LANGUAGES.iter()).map(|language| (language.code, language.text.app_comment))
}

/// Texts that name the Start menu of Windows or the app menu of a Linux desktop.
pub struct MenuText {
    pub name: &'static str,
    pub add_hint: &'static str,
    pub remove_hint: &'static str,
    pub add_title: &'static str,
    pub remove_title: &'static str,
    pub added: &'static str,
    pub updated: &'static str,
    pub removed: &'static str,
    pub absent: &'static str,
}

/// Texts used only in a terminal.
#[cfg_attr(windows, expect(dead_code))]
pub struct CliText {
    /// Takes the name of the program.
    pub usage: fn(&str) -> String,
    pub options: &'static str,
    pub add_to_steam: &'static str,
    pub remove_from_steam: &'static str,
    pub add_to_menu: &'static str,
    pub remove_from_menu: &'static str,
    pub help: &'static str,
    pub unknown_option: fn(&str) -> String,
    pub turn_on_debug: &'static str,
    pub nothing_changed: &'static str,
    pub turn_off_debug: &'static str,
}

/// All texts of one language. Some are functions because word order and plurals differ between
/// languages.
pub struct Text {
    // Video list
    pub refresh: &'static str,
    pub loading: &'static str,
    pub all_videos: &'static str,
    pub clip: &'static str,
    pub background_recording: &'static str,
    pub unknown_date: &'static str,
    /// A game whose name is unknown. Takes the app ID.
    pub unknown_game: fn(&str) -> String,
    pub steam_not_found: &'static str,
    pub folder_not_found: &'static str,
    pub no_videos: &'static str,

    // Video
    pub select_video: &'static str,
    /// Shown on separate lines. Does not guess the reason. The files may have been deleted, or the
    /// drive may be disconnected.
    pub cannot_play: &'static [&'static str],
    pub user_marker: &'static str,
    pub achievement: &'static str,

    // Editing controls
    pub play: &'static str,
    pub pause: &'static str,
    pub back_one_second: &'static str,
    pub forward_one_second: &'static str,
    pub back_one_second_hint: &'static str,
    pub forward_one_second_hint: &'static str,
    pub previous_frame: &'static str,
    pub next_frame: &'static str,
    pub previous_keyframe: &'static str,
    pub next_keyframe: &'static str,
    pub screenshot: &'static str,
    pub screenshot_failed: fn(&str) -> String,
    /// Takes the number of the selected clip.
    pub play_clip: fn(Option<usize>) -> String,
    /// Shown on the button, below a play icon.
    pub clip_to_play: fn(Option<usize>) -> String,
    pub gpu_decoding: &'static str,
    pub cpu_decoding: &'static str,

    // Clip list
    pub clips: &'static str,
    pub save_clips: &'static str,
    pub add_clip: &'static str,
    pub too_many_clips: fn(usize) -> String,
    pub same_clip: &'static str,
    /// Length of a clip. Takes seconds.
    pub clip_length: fn(f64) -> String,
    pub delete: &'static str,
    /// The button that asks for a second press.
    pub sure: &'static str,

    // Save dialog
    pub save: &'static str,
    pub name: &'static str,
    pub enter_name: &'static str,
    /// Follows the name of the first file with the number of other files.
    pub and_more: fn(usize) -> String,
    pub folder: &'static str,
    pub change_folder: &'static str,
    pub format: &'static str,
    pub size: &'static str,
    pub frame_rate: &'static str,
    pub quality: &'static str,
    pub codec: &'static str,
    pub sound: &'static str,
    /// Takes the height of the source in pixels.
    pub original_size: fn(Option<u32>) -> String,
    pub high: &'static str,
    pub medium: &'static str,
    pub low: &'static str,
    pub clip_number: &'static str,
    pub start: &'static str,
    pub end: &'static str,
    pub length: &'static str,
    pub will_save: &'static str,
    pub will_replace: &'static str,
    pub waiting: &'static str,
    pub done: &'static str,
    pub failed: &'static str,
    pub canceled: &'static str,
    pub save_files: fn(usize) -> String,
    pub saved_files: fn(usize) -> String,
    pub failed_files: fn(usize) -> String,
    pub saving_canceled: &'static str,
    pub cancel: &'static str,
    pub close: &'static str,
    pub no_upscaling: &'static str,
    pub no_higher_frame_rate: &'static str,
    pub slow_h264: &'static str,
    pub ffmpeg_not_found: &'static str,
    pub format_not_supported: &'static str,
    pub video_files_not_found: &'static str,
    pub file_exists: &'static str,

    // Menu
    pub open_folder: &'static str,
    pub leave_folder: &'static str,
    /// Title of the folder dialog.
    pub choose_folder: &'static str,
    /// Followed by the places to add the app to.
    pub add_app: &'static str,
    pub remove_app: &'static str,
    pub steam_library: &'static str,
    pub menu: MenuText,
    pub language: &'static str,
    pub automatic: &'static str,
    pub about: &'static str,
    pub steam_add_hint: &'static str,
    pub steam_remove_hint: &'static str,

    // About
    pub version: fn(&str) -> String,
    pub unofficial: &'static str,
    pub made_by_claude: &'static str,
    pub license: &'static str,
    /// The README file in this language.
    pub readme: &'static str,
    pub built_with: &'static str,

    // Adding and removing the app
    pub working: &'static str,
    pub try_again: &'static str,
    /// Description of the app in the app menu.
    pub app_comment: &'static str,
    #[cfg_attr(not(windows), expect(dead_code))]
    pub menu_failed: fn(&str) -> String,
    #[cfg_attr(windows, expect(dead_code))]
    pub menu_cannot_use_path: &'static str,
    #[cfg_attr(windows, expect(dead_code))]
    pub home_not_found: &'static str,

    // Steam library
    pub steam_add_title: &'static str,
    pub steam_remove_title: &'static str,
    pub steam_added: &'static str,
    pub steam_moved: &'static str,
    pub steam_present: &'static str,
    pub steam_removed: &'static str,
    pub steam_absent: &'static str,
    pub steam_running: &'static str,
    pub turn_on_debug: &'static str,
    pub debug_turned_on: &'static str,
    pub debug_not_started: &'static str,
    /// Shown after adding the app to a running Steam.
    pub connected_controllers: &'static str,
    pub debug_is_on: &'static str,
    pub turn_off_debug: &'static str,
    pub keep_debug: &'static str,
    pub debug_turns_off: &'static str,
    pub no_account: &'static str,
    pub no_account_folder: &'static str,
    pub sign_in: &'static str,
    pub steam_just_started: &'static str,
    pub port_does_not_answer: fn(u16) -> String,
    pub connection_lost: fn(&str) -> String,
    pub steam_failed: fn(&str) -> String,
    pub unknown_error: &'static str,
    /// Followed by an app ID.
    pub no_app_details: &'static str,
    pub change_not_accepted: &'static str,
    pub app_not_removed: &'static str,
    pub bad_answer: fn(&str) -> String,
    pub bad_file: fn(&Path) -> String,
    pub steam_cannot_use_path: &'static str,
    pub steam_cannot_use_own_path: &'static str,

    #[cfg_attr(windows, expect(dead_code))]
    pub cli: CliText,

    // Files. These also take the reason given by the system.
    pub cannot_find_app: fn(&std::io::Error) -> String,
    pub cannot_read: fn(&Path, &std::io::Error) -> String,
    pub cannot_write: fn(&Path, &std::io::Error) -> String,
    pub cannot_write_to: fn(&Path, &std::io::Error) -> String,
    pub cannot_create: fn(&Path, &std::io::Error) -> String,
    pub cannot_delete: fn(&Path, &std::io::Error) -> String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(own: Option<&str>, steam: Option<&str>, system: &[&str]) -> &'static str {
        let system = system.iter().map(|tag| (*tag).to_owned());
        LANGUAGES[choose(own, steam, system)].code
    }

    #[test]
    fn chosen_language_comes_before_steam_and_steam_before_system() {
        assert_eq!(chosen(Some("en"), Some("koreana"), &["ko-KR"]), "en");
        assert_eq!(chosen(Some("ko"), Some("english"), &["en-US"]), "ko");
        assert_eq!(chosen(None, Some("koreana"), &["en-US"]), "ko");
        assert_eq!(chosen(None, None, &["ko-KR"]), "ko");
        assert_eq!(chosen(None, None, &[]), "en");
    }

    #[test]
    fn unsupported_languages_become_english() {
        assert_eq!(chosen(Some("ja"), Some("koreana"), &["en-US"]), "ko");
        assert_eq!(chosen(None, Some("japanese"), &["ko-KR"]), "en");
        assert_eq!(chosen(None, None, &["ja-JP"]), "en");
        // The system can list several preferred languages in order.
        assert_eq!(chosen(None, None, &["ja-JP", "ko-KR", "en-US"]), "ko");
    }

    #[test]
    fn matches_language_tags() {
        for tag in ["ko", "KO", "ko-KR", "ko_KR.UTF-8"] {
            assert!(LANGUAGES[1].is(tag), "{tag}");
        }
        for tag in ["", "k", "kok", "한국어"] {
            assert!(!LANGUAGES[1].is(tag), "{tag}");
        }
    }
}
