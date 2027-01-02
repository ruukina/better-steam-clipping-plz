use super::{CliText, MenuText, Text};

/// Used on Windows.
const START_MENU: MenuText = MenuText {
    name: "Start Menu",
    add_hint: "Lets you find and open this app in the Start menu.",
    remove_hint: "Removes the shortcut to this app from the Start menu.",
    add_title: "Add to Start Menu",
    remove_title: "Remove from Start Menu",
    added: "Added to the Start menu.",
    updated: "Already in the Start menu. Updated it.",
    removed: "Removed from the Start menu.",
    absent: "Not in the Start menu.",
};

/// Used on Linux.
const APP_MENU: MenuText = MenuText {
    name: "App Menu",
    add_hint: "Lets you find and open this app in the app menu of the desktop.",
    remove_hint: "Removes the shortcut to this app from the app menu.",
    add_title: "Add to App Menu",
    remove_title: "Remove from App Menu",
    added: "Added to the app menu.",
    updated: "Already in the app menu. Updated it.",
    removed: "Removed from the app menu.",
    absent: "Not in the app menu.",
};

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
    screenshot: "Screenshot (D)",
    screenshot_failed: |error| format!("Cannot save the screenshot: {error}"),
    play_clip: |number| match number {
        Some(number) => format!("Play Clip {number} (C)"),
        None => "Play Clip (C)".to_owned(),
    },
    clip_to_play: |number| match number {
        Some(number) => format!("Clip {number} (C)"),
        None => "Clip (C)".to_owned(),
    },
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

    // Menu
    open_folder: "Open Another Steam Recordings Folder...",
    leave_folder: "Back to My Steam Recordings",
    choose_folder: "Choose a Steam Recordings Folder",
    add_app: "Add This App To",
    remove_app: "Remove This App From",
    steam_library: "Steam Library",
    menu: if cfg!(windows) { START_MENU } else { APP_MENU },
    language: "Language",
    automatic: "Automatic",
    about: "About",
    steam_add_hint: "Adds this app to Steam as a non-Steam app.",
    steam_remove_hint: "Removes this app from the non-Steam apps in Steam.",

    // About
    version: |version| format!("Version {version}"),
    unofficial: "This is an unofficial app and is not affiliated with Valve.",
    made_by_claude: "This app was developed 100% by Claude.",
    license: "License",
    readme: "README.md",
    built_with: "Built with",

    // Adding and removing the app
    working: "Working...",
    try_again: "Try Again",
    app_comment: "Cut and save clips from Steam game recordings",
    menu_failed: |error| format!("Cannot change the Start menu: {error}"),
    menu_cannot_use_path: "The app menu cannot use the path of this app.",
    home_not_found: "Cannot find your home folder.",

    steam_add_title: "Add to Steam Library",
    steam_remove_title: "Remove from Steam Library",
    steam_added: "Added to the Steam library.",
    steam_moved: "Already in the Steam library. Updated the path of the app.",
    steam_present: "Already in the Steam library.",
    steam_removed: "Removed from the Steam library.",
    steam_absent: "Not in the Steam library.",
    steam_running: "\
Steam is running. Exit Steam and try again.

To do this while Steam is running, its debug mode is needed.
In debug mode, any program on this PC can control Steam.",
    turn_on_debug: "Turn On Debug Mode",
    debug_turned_on: "Debug mode is on. Restart Steam, then try again.",
    debug_not_started: "\
Steam is running, but its debug mode has not started yet.
Restart Steam, then try again.",
    connected_controllers: "\
Only controllers that are connected now were set to move the mouse.
To use another one, connect it and add the app again.",
    debug_is_on: "\
Steam is in debug mode. Turn it off if you no longer need it.
Keep it on if you use tools such as Decky Loader.",
    turn_off_debug: "Turn Off Debug Mode",
    keep_debug: "Keep It On and Close",
    debug_turns_off: "Debug mode turns off when Steam restarts.",
    no_account: "No Steam account was found on this PC.",
    no_account_folder: "Cannot find the folder of the account signed in to Steam.",
    sign_in: "Sign in to Steam, then try again.",
    steam_just_started: "Steam has just started. Exit Steam and try again.",
    port_does_not_answer: |port| {
        format!(
            "Port {port} is open, but Steam does not answer there.\n\
             Try again in a moment, or exit Steam and try again."
        )
    },
    connection_lost: |error| format!("Lost the connection to Steam: {error}"),
    steam_failed: |error| {
        format!(
            "Steam could not do this: {error}\n\
             A Steam update may have changed how it works. Exit Steam and try again."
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

    cli: CliText {
        usage: |app| {
            format!("Usage: {app} [options]\n\nWithout options, the window of the app opens.")
        },
        options: "Options:",
        add_to_steam: "Add this app to the Steam library.",
        remove_from_steam: "Remove this app from the Steam library.",
        add_to_menu: "Add this app to the app menu.",
        remove_from_menu: "Remove this app from the app menu.",
        help: "Show this help.",
        unknown_option: |option| format!("Unknown option: {option}\nSee --help for the options."),
        turn_on_debug: "Turn on debug mode?",
        nothing_changed: "Nothing was changed.",
        turn_off_debug: "Turn off debug mode?",
    },

    cannot_find_app: |error| format!("Cannot find the path of this app: {error}"),
    cannot_read: |path, error| format!("Cannot read {}: {error}", path.display()),
    cannot_write: |path, error| format!("Cannot write {}: {error}", path.display()),
    cannot_write_to: |path, error| format!("Cannot write to {}: {error}", path.display()),
    cannot_create: |path, error| format!("Cannot create {}: {error}", path.display()),
    cannot_delete: |path, error| format!("Cannot delete {}: {error}", path.display()),
};
