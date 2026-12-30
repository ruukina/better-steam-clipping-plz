use super::{MenuText, Text};

// The app name ends with a vowel when read in Korean ("플리즈"), so it takes "는" and "를".
pub const TEXT: Text = Text {
    refresh: "새로 고침",
    loading: "불러오는 중...",
    all_videos: "모든 영상",
    clip: "클립",
    background_recording: "백그라운드 녹화",
    unknown_date: "날짜 모름",
    unknown_game: |app_id| format!("앱 {app_id}"),
    steam_not_found: "Steam을 찾을 수 없습니다.",
    folder_not_found: "폴더를 찾을 수 없습니다.",
    no_videos: "영상이 없습니다.",

    select_video: "영상을 선택하세요.",
    cannot_play: &["재생할 수 없는 영상입니다.", "새로 고침을 눌러 보세요."],
    // The same names as in Steam.
    user_marker: "사용자 마커",
    achievement: "도전 과제",

    play: "재생 (Space)",
    pause: "일시정지 (Space)",
    back_one_second: "-1초",
    forward_one_second: "+1초",
    back_one_second_hint: "1초 뒤로 (Shift+←)",
    forward_one_second_hint: "1초 앞으로 (Shift+→)",
    previous_frame: "이전 프레임 (←)",
    next_frame: "다음 프레임 (→)",
    previous_keyframe: "이전 키프레임 (Ctrl+←)",
    next_keyframe: "다음 키프레임 (Ctrl+→)",
    play_clip: |number| match number {
        Some(number) => format!("클립 {number} 재생"),
        None => "클립 재생".to_owned(),
    },
    from_start: "처음부터 (C)",
    from_here: "여기부터 (V)",
    gpu_decoding: "GPU 디코딩",
    cpu_decoding: "CPU 디코딩",

    clips: "클립",
    save_clips: "클립 저장 (S)",
    add_clip: "클립 추가 (A)",
    too_many_clips: |max| format!("클립은 {max}개까지 만들 수 있습니다."),
    same_clip: "같은 클립이 이미 있습니다.",
    clip_length: |seconds| format!("{seconds:.1}초"),
    delete: "삭제",
    sure: "Sure?",

    save: "저장",
    name: "이름",
    enter_name: "이름을 입력하세요.",
    and_more: |count| format!(" 외 {count}개"),
    folder: "폴더",
    change_folder: "변경",
    format: "형식",
    size: "크기",
    frame_rate: "FPS",
    quality: "품질",
    codec: "코덱",
    sound: "소리",
    original_size: |height| match height {
        Some(height) => format!("원본 ({height}p)"),
        None => "원본".to_owned(),
    },
    high: "높음",
    medium: "중간",
    low: "낮음",
    clip_number: "클립 번호",
    start: "시작",
    end: "끝",
    length: "길이",
    will_save: "저장",
    will_replace: "덮어쓰기",
    waiting: "대기 중",
    done: "완료",
    failed: "실패",
    canceled: "취소됨",
    save_files: |count| format!("파일 {count}개 저장"),
    saved_files: |count| format!("파일 {count}개를 저장했습니다."),
    failed_files: |count| format!("{count}개는 실패했습니다."),
    saving_canceled: "취소했습니다.",
    cancel: "취소",
    close: "닫기",
    no_upscaling: "원본보다 크게 저장할 수 없습니다.",
    no_higher_frame_rate: "원본보다 높은 FPS로 저장할 수 없습니다.",
    slow_h264: "이 크기에서는 H.264가 느립니다. H.265를 써 보세요.",
    ffmpeg_not_found: "ffmpeg을 찾을 수 없습니다.",
    format_not_supported: "ffmpeg이 지원하지 않는 형식입니다.",
    video_files_not_found: "영상 파일을 찾을 수 없습니다.",
    file_exists: "같은 이름의 파일이 이미 있습니다.",

    help_usage: |app| format!("사용법: {app} [옵션] [녹화 영상 폴더]"),
    help_no_folder: "폴더를 적지 않으면 Steam에 설정된 폴더의 영상을 엽니다.",
    help_options: "옵션:",
    help_language_value: "<언어>",
    help_language: |languages| {
        format!("화면의 언어: {languages}\n정하지 않으면 Steam의 언어를 따릅니다.")
    },
    help_add_to_steam: "Steam 라이브러리에 이 앱을 추가합니다.",
    help_remove_from_steam: "Steam 라이브러리에서 이 앱을 뺍니다.",
    help_help: "이 도움말을 보여줍니다.",
    unknown_language: |languages| format!("--lang에 쓸 수 있는 언어: {languages}"),
    unknown_option: |option| {
        format!("없는 옵션입니다: {option}\n쓸 수 있는 옵션은 --help에서 볼 수 있습니다.")
    },

    menu: MenuText {
        help_add: "앱 목록에 이 앱을 추가합니다.",
        help_remove: "앱 목록에서 이 앱을 뺍니다.",
        comment: "Steam 게임 녹화 영상에서 클립을 잘라 저장합니다",
        added: |name| format!("앱 목록에 '{name}'를 추가했습니다."),
        updated: |name| format!("'{name}'는 이미 앱 목록에 있어서 새로 고쳤습니다."),
        removed: |name| format!("앱 목록에서 '{name}'를 뺐습니다."),
        absent: |name| format!("'{name}'는 앱 목록에 없습니다."),
        cannot_use_path: "앱 목록에서 쓸 수 없는 앱 경로입니다.",
        home_not_found: "홈 폴더를 찾을 수 없습니다.",
    },
    only_on_linux: "Linux에서만 쓸 수 있습니다.",
    press_enter: "닫으려면 Enter를 누르세요.",

    steam_added: |name| format!("Steam 라이브러리에 '{name}'를 추가했습니다."),
    steam_moved: |name| format!("'{name}'는 이미 Steam 라이브러리에 있어서 경로만 바꿨습니다."),
    steam_present: |name| format!("'{name}'는 이미 Steam 라이브러리에 있습니다."),
    steam_removed: |name| format!("Steam 라이브러리에서 '{name}'를 뺐습니다."),
    steam_absent: |name| format!("'{name}'는 Steam 라이브러리에 없습니다."),
    steam_running: "\
Steam이 켜져 있습니다. Steam을 끄고 다시 실행하세요.

Steam을 켜 둔 채로 하려면 Steam의 디버그 모드를 쓰면 됩니다.
디버그 모드에서는 이 PC의 모든 프로그램이 Steam을 조작할 수 있습니다.",
    turn_on_debug: "디버그 모드를 켤까요?",
    nothing_changed: "아무것도 바꾸지 않았습니다.",
    restart_steam: "Steam을 다시 시작한 뒤 다시 실행하세요.",
    debug_not_started: "\
Steam이 켜져 있지만 디버그 모드가 아직 시작되지 않았습니다.
Steam을 다시 시작한 뒤 다시 실행하세요.",
    debug_is_on: "\
Steam이 디버그 모드입니다. 이 PC의 모든 프로그램이 Steam을 조작할 수 있습니다.
DECKY LOADER 같은 도구는 디버그 모드가 꺼지면 동작하지 않습니다.",
    turn_off_debug: "디버그 모드를 끌까요?",
    debug_stays_on: "디버그 모드를 그대로 둡니다.",
    debug_turns_off: "Steam을 다시 시작하면 디버그 모드가 꺼집니다.",
    no_account: "이 PC에서 Steam 계정을 찾을 수 없습니다.",
    no_account_folder: "Steam에 로그인한 계정의 폴더를 찾을 수 없습니다.",
    sign_in: "Steam에 로그인한 뒤 다시 실행하세요.",
    steam_just_started: "Steam이 방금 켜졌습니다. Steam을 끄고 다시 실행하세요.",
    port_does_not_answer: |port| {
        format!(
            "{port} 포트는 열려 있지만 Steam이 답하지 않습니다.\n\
             잠시 뒤에 다시 하거나, Steam을 끄고 다시 실행하세요."
        )
    },
    connection_lost: |error| format!("Steam과 연결이 끊어졌습니다: {error}"),
    steam_failed: |error| {
        format!(
            "Steam에서 처리하지 못했습니다: {error}\n\
             Steam이 업데이트되어 동작이 바뀌었을 수 있습니다. Steam을 끄고 다시 실행하세요."
        )
    },
    unknown_error: "알 수 없는 오류",
    no_app_details: "정보를 받지 못한 앱",
    change_not_accepted: "바꾼 내용이 적용되지 않았습니다",
    app_not_removed: "앱이 빠지지 않았습니다",
    bad_answer: |error| format!("Steam의 답을 읽을 수 없습니다: {error}"),
    bad_file: |path| {
        format!(
            "{}의 내용을 읽을 수 없습니다. 아무것도 바꾸지 않았습니다.",
            path.display()
        )
    },
    steam_cannot_use_path: "Steam에서 쓸 수 없는 앱 경로입니다.",
    steam_cannot_use_own_path: "Steam이 자기 폴더의 경로를 쓸 수 없습니다.",

    cannot_find_app: |error| format!("이 앱의 경로를 찾을 수 없습니다: {error}"),
    cannot_read: |path, error| format!("읽을 수 없습니다: {}: {error}", path.display()),
    cannot_write: |path, error| format!("쓸 수 없습니다: {}: {error}", path.display()),
    cannot_write_to: |path, error| format!("쓸 수 없습니다: {}: {error}", path.display()),
    cannot_create: |path, error| format!("만들 수 없습니다: {}: {error}", path.display()),
    cannot_delete: |path, error| format!("지울 수 없습니다: {}: {error}", path.display()),
};
