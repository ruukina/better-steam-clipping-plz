use super::{CliText, MenuText, Text};

/// Used on Windows.
const START_MENU: MenuText = MenuText {
    name: "시작 메뉴",
    add_hint: "시작 메뉴에서 이 앱을 찾아 열 수 있게 합니다.",
    remove_hint: "시작 메뉴에서 이 앱의 바로 가기를 지웁니다.",
    add_title: "시작 메뉴에 등록",
    remove_title: "시작 메뉴에서 등록 해제",
    added: "시작 메뉴에 등록했습니다.",
    updated: "이미 시작 메뉴에 있어서 새로 고쳤습니다.",
    removed: "시작 메뉴에서 등록을 해제했습니다.",
    absent: "시작 메뉴에 등록되어 있지 않습니다.",
};

/// Used on Linux.
const APP_MENU: MenuText = MenuText {
    name: "앱 메뉴",
    add_hint: "데스크톱의 앱 메뉴에서 이 앱을 찾아 열 수 있게 합니다.",
    remove_hint: "앱 메뉴에서 이 앱의 바로 가기를 지웁니다.",
    add_title: "앱 메뉴에 등록",
    remove_title: "앱 메뉴에서 등록 해제",
    added: "앱 메뉴에 등록했습니다.",
    updated: "이미 앱 메뉴에 있어서 새로 고쳤습니다.",
    removed: "앱 메뉴에서 등록을 해제했습니다.",
    absent: "앱 메뉴에 등록되어 있지 않습니다.",
};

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
    screenshot: "스크린샷 (D)",
    screenshot_failed: |error| format!("스크린샷을 저장할 수 없습니다: {error}"),
    play_clip: |number| match number {
        Some(number) => format!("클립 {number} 재생 (C)"),
        None => "클립 재생 (C)".to_owned(),
    },
    clip_to_play: |number| match number {
        Some(number) => format!("클립 {number} (C)"),
        None => "클립 (C)".to_owned(),
    },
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

    // Menu
    open_folder: "다른 Steam 녹화 영상 폴더 열기...",
    leave_folder: "내 Steam 녹화 영상으로 돌아가기",
    choose_folder: "Steam 녹화 영상 폴더 선택",
    add_app: "이 앱 등록",
    remove_app: "이 앱 등록 해제",
    steam_library: "Steam 라이브러리",
    menu: if cfg!(windows) { START_MENU } else { APP_MENU },
    language: "언어",
    automatic: "자동",
    about: "정보",
    steam_add_hint: "이 앱을 Steam 외부 앱으로 추가합니다.",
    steam_remove_hint: "이 앱을 Steam 외부 앱에서 제거합니다.",

    // About
    version: |version| format!("버전 {version}"),
    unofficial: "Valve와 관계없는 비공식 앱입니다.",
    made_by_claude: "이 앱은 100% Claude가 개발했습니다.",
    license: "라이선스",
    readme: "README.ko.md",
    built_with: "사용한 것",

    // Adding and removing the app
    working: "처리중",
    try_again: "다시 시도",
    app_comment: "Steam 게임 녹화 영상에서 클립을 잘라 저장합니다",
    menu_failed: |error| format!("시작 메뉴를 바꿀 수 없습니다: {error}"),
    menu_cannot_use_path: "앱 메뉴에서 쓸 수 없는 앱 경로입니다.",
    home_not_found: "홈 폴더를 찾을 수 없습니다.",

    steam_add_title: "Steam 라이브러리에 등록",
    steam_remove_title: "Steam 라이브러리에서 등록 해제",
    steam_added: "Steam 라이브러리에 등록했습니다.",
    steam_moved: "이미 Steam 라이브러리에 있어서 앱의 경로만 바꿨습니다.",
    steam_present: "이미 Steam 라이브러리에 있습니다.",
    steam_removed: "Steam 라이브러리에서 등록을 해제했습니다.",
    steam_absent: "Steam 라이브러리에 등록되어 있지 않습니다.",
    steam_running: "\
Steam이 켜져 있습니다. Steam을 끄고 다시 시도하세요.

Steam을 켜 둔 채로 하려면 Steam의 디버그 모드가 필요합니다.
디버그 모드에서는 이 PC의 모든 프로그램이 Steam을 조작할 수 있습니다.",
    turn_on_debug: "디버그 모드 켜기",
    debug_turned_on: "디버그 모드를 켰습니다. Steam을 다시 시작한 뒤 다시 시도하세요.",
    debug_not_started: "\
Steam이 켜져 있지만 디버그 모드가 아직 시작되지 않았습니다.
Steam을 다시 시작한 뒤 다시 시도하세요.",
    connected_controllers: "\
컨트롤러로 마우스를 움직이는 설정은 지금 연결된 컨트롤러에만 적용됩니다.
다른 컨트롤러도 쓰려면 연결한 뒤 다시 등록하세요.",
    debug_is_on: "\
Steam의 디버그 모드가 켜져 있습니다. 더 필요하지 않으면 끄세요.
Decky Loader 같은 도구를 쓰고 있다면 그대로 두세요.",
    turn_off_debug: "디버그 모드 끄기",
    keep_debug: "그대로 두고 닫기",
    debug_turns_off: "Steam을 다시 시작하면 디버그 모드가 꺼집니다.",
    no_account: "이 PC에서 Steam 계정을 찾을 수 없습니다.",
    no_account_folder: "Steam에 로그인한 계정의 폴더를 찾을 수 없습니다.",
    sign_in: "Steam에 로그인한 뒤 다시 시도하세요.",
    steam_just_started: "Steam이 방금 켜졌습니다. Steam을 끄고 다시 시도하세요.",
    port_does_not_answer: |port| {
        format!(
            "{port} 포트는 열려 있지만 Steam이 답하지 않습니다.\n\
             잠시 뒤에 다시 하거나, Steam을 끄고 다시 시도하세요."
        )
    },
    connection_lost: |error| format!("Steam과 연결이 끊어졌습니다: {error}"),
    steam_failed: |error| {
        format!(
            "Steam에서 처리하지 못했습니다: {error}\n\
             Steam이 업데이트되어 동작이 바뀌었을 수 있습니다. Steam을 끄고 다시 시도하세요."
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

    cli: CliText {
        usage: |app| format!("사용법: {app} [옵션]\n\n옵션이 없으면 앱의 창을 엽니다."),
        options: "옵션:",
        add_to_steam: "이 앱을 Steam 라이브러리에 등록합니다.",
        remove_from_steam: "Steam 라이브러리에서 이 앱의 등록을 해제합니다.",
        add_to_menu: "이 앱을 앱 메뉴에 등록합니다.",
        remove_from_menu: "앱 메뉴에서 이 앱의 등록을 해제합니다.",
        help: "이 도움말을 보여줍니다.",
        unknown_option: |option| {
            format!("알 수 없는 옵션입니다: {option}\n쓸 수 있는 옵션은 --help로 볼 수 있습니다.")
        },
        turn_on_debug: "디버그 모드를 켤까요?",
        nothing_changed: "아무것도 바꾸지 않았습니다.",
        turn_off_debug: "디버그 모드를 끌까요?",
    },

    cannot_find_app: |error| format!("이 앱의 경로를 찾을 수 없습니다: {error}"),
    cannot_read: |path, error| format!("읽을 수 없습니다: {}: {error}", path.display()),
    cannot_write: |path, error| format!("쓸 수 없습니다: {}: {error}", path.display()),
    cannot_write_to: |path, error| format!("쓸 수 없습니다: {}: {error}", path.display()),
    cannot_create: |path, error| format!("만들 수 없습니다: {}: {error}", path.display()),
    cannot_delete: |path, error| format!("지울 수 없습니다: {}: {error}", path.display()),
};
