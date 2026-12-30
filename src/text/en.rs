use super::{MenuText, Text};

fn files(count: usize) -> String {
    let files = if count == 1 { "file" } else { "files" };
    format!("{count} {files}")
}

pub const TEXT: Text = Text {
    refresh: "Refresh",
    loading: "Loading...",
    all_videos: "All Videos",
    clip: "Clip",
    background_recording: "Background REC",
    unknown_date: "Unknown date",
    unknown_game: |app_id| format!("App {app_id}"),
    steam_not_found: "Steam not found.",
    folder_not_found: "Folder not found.",
    no_videos: "No videos found.",

    select_video: "Select a video.",
    cannot_play: &["Cannot play this video.", "Try Refresh."],
    // The same names as in Steam.
    user_marker: "User Marker",
    achievement: "Achievement",

    play: "Play (Space)",
    pause: "Pause (Space)",
    back_one_second: "-1s",
    forward_one_second: "+1s",
    back_one_second_hint: "Back 1 second (Shift+←)",
    forward_one_second_hint: "Forward 1 second (Shift+→)",
    previous_frame: "Previous frame (←)",
    next_frame: "Next frame (→)",
    previous_keyframe: "Previous keyframe (Ctrl+←)",
    next_keyframe: "Next keyframe (Ctrl+→)",
    play_clip: |number| match number {
        Some(number) => format!("Play Clip {number}"),
        None => "Play Clip".to_owned(),
    },
    from_start: "From Start (C)",
    from_here: "From Here (V)",
    gpu_decoding: "GPU decoding",
    cpu_decoding: "CPU decoding",

    clips: "Clips",
    save_clips: "Save Clips (S)",
    add_clip: "Add Clip (A)",
    too_many_clips: |max| format!("Up to {max} clips."),
    same_clip: "Same clip already exists.",
    clip_length: |seconds| format!("{seconds:.1}s"),
    delete: "Delete",
    sure: "Sure?",

    save: "Save",
    name: "Name",
    enter_name: "Enter a name.",
    and_more: |count| format!(" and {count} more"),
    folder: "Folder",
    change_folder: "Change",
    format: "Format",
    size: "Size",
    frame_rate: "FPS",
    quality: "Quality",
    codec: "Codec",
    sound: "Sound",
    original_size: |height| match height {
        Some(height) => format!("Original ({height}p)"),
        None => "Original".to_owned(),
    },
    high: "High",
    medium: "Medium",
    low: "Low",
    clip_number: "Clip #",
    start: "Start",
    end: "End",
    length: "Length",
    will_save: "Save",
    will_replace: "Replace",
    waiting: "Waiting",
    done: "Done",
    failed: "Failed",
    canceled: "Canceled",
    save_files: |count| format!("Save {}", files(count)),
    saved_files: |count| format!("Saved {}.", files(count)),
    failed_files: |count| format!("{count} failed."),
    saving_canceled: "Canceled.",
    cancel: "Cancel",
    close: "Close",
    no_upscaling: "Upscaling not supported.",
    no_higher_frame_rate: "Higher FPS not supported.",
    slow_h264: "H.264 is slow at this size. Try H.265.",
    ffmpeg_not_found: "ffmpeg not found.",
    format_not_supported: "ffmpeg does not support this format.",
    video_files_not_found: "Video files not found.",
    file_exists: "File already exists.",

    help_usage: |app| format!("Usage: {app} [options] [recordings folder]"),
    help_no_folder: "Without a folder, it opens the videos in the folder set in Steam.",
    help_options: "Options:",
    help_language_value: "<language>",
    help_language: |languages| {
        format!("Language of the app: {languages}\nFollows the language of Steam if not set.")
    },
    help_add_to_steam: "Add this app to the Steam library.",
    help_remove_from_steam: "Remove this app from the Steam library.",
    help_help: "Show this help.",
    unknown_language: |languages| format!("Languages for --lang: {languages}"),
    unknown_option: |option| format!("Unknown option: {option}\nSee --help for the options."),

    menu: MenuText {
        help_add: "Add this app to the app menu.",
        help_remove: "Remove this app from the app menu.",
        comment: "Cut and save clips from Steam game recordings",
        added: |name| format!("Added '{name}' to the app menu."),
        updated: |name| format!("'{name}' was already in the app menu. Updated it."),
        removed: |name| format!("Removed '{name}' from the app menu."),
        absent: |name| format!("'{name}' is not in the app menu."),
        cannot_use_path: "The app menu cannot use the path of this app.",
        home_not_found: "Cannot find your home folder.",
    },
    only_on_linux: "This works only on Linux.",
    press_enter: "Press Enter to close.",

    steam_added: |name| format!("Added '{name}' to the Steam library."),
    steam_moved: |name| format!("'{name}' was already in the Steam library. Updated its path."),
    steam_present: |name| format!("'{name}' is already in the Steam library."),
    steam_removed: |name| format!("Removed '{name}' from the Steam library."),
    steam_absent: |name| format!("'{name}' is not in the Steam library."),
    steam_running: "\
Steam is running. Exit Steam and run this again.

Or this can be done while Steam is running, in its debug mode.
In debug mode, any program on this PC can control Steam.",
    turn_on_debug: "Turn on debug mode?",
    nothing_changed: "Nothing was changed.",
    restart_steam: "Restart Steam, then run this again.",
    debug_not_started: "\
Steam is running, but its debug mode has not started yet.
Restart Steam, then run this again.",
    debug_is_on: "\
Steam is in debug mode, where any program on this PC can control Steam.
Some tools, such as DECKY LOADER, need it and stop working without it.",
    turn_off_debug: "Turn off debug mode?",
    debug_stays_on: "Debug mode stays on.",
    debug_turns_off: "Debug mode turns off when Steam restarts.",
    no_account: "No Steam account was found on this PC.",
    no_account_folder: "Cannot find the folder of the account signed in to Steam.",
    sign_in: "Sign in to Steam, then run this again.",
    steam_just_started: "Steam has just started. Exit Steam and run this again.",
    port_does_not_answer: |port| {
        format!(
            "Port {port} is open, but Steam does not answer there.\n\
             Try again in a moment, or exit Steam and run this again."
        )
    },
    connection_lost: |error| format!("Lost the connection to Steam: {error}"),
    steam_failed: |error| {
        format!(
            "Steam could not do this: {error}\n\
             A Steam update may have changed how it works. Exit Steam and run this again."
        )
    },
    unknown_error: "unknown error",
    no_app_details: "no details of",
    change_not_accepted: "the change was not accepted",
    app_not_removed: "the app was not removed",
    bad_answer: |error| format!("Cannot understand the answer from Steam: {error}"),
    bad_file: |path| format!("Cannot understand {}. Nothing was changed.", path.display()),
    steam_cannot_use_path: "Steam cannot use the path of this app.",
    steam_cannot_use_own_path: "Steam cannot use its own path.",

    cannot_find_app: |error| format!("Cannot find the path of this app: {error}"),
    cannot_read: |path, error| format!("Cannot read {}: {error}", path.display()),
    cannot_write: |path, error| format!("Cannot write {}: {error}", path.display()),
    cannot_write_to: |path, error| format!("Cannot write to {}: {error}", path.display()),
    cannot_create: |path, error| format!("Cannot create {}: {error}", path.display()),
    cannot_delete: |path, error| format!("Cannot delete {}: {error}", path.display()),
};
