//! 창을 열지 않고 터미널에서 쓰는 기능들.

use std::ffi::OsStr;

#[cfg(not(windows))]
use crate::app_menu;
use crate::steam_library;

pub type Command = fn() -> Result<(), String>;

/// 첫 번째 인자가 가리키는 기능.
pub fn command(argument: &OsStr) -> Option<Command> {
    Some(match argument.to_str()? {
        "--add-to-steam" => steam_library::add,
        "--remove-from-steam" => steam_library::remove,
        #[cfg(not(windows))]
        "--add-to-menu" => app_menu::add,
        #[cfg(not(windows))]
        "--remove-from-menu" => app_menu::remove,
        #[cfg(windows)]
        "--add-to-menu" | "--remove-from-menu" => || Err("This works only on Linux.".to_owned()),
        _ => return None,
    })
}

/// 실행하고 오류를 출력한다. 돌려주는 값은 프로그램의 종료 코드다.
pub fn run(command: Command) -> i32 {
    #[cfg(windows)]
    open_console();

    let result = command();
    if let Err(text) = &result {
        eprintln!("{text}");
    }

    #[cfg(windows)]
    {
        println!("\nPress Enter to close.");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    i32::from(result.is_err())
}

/// 창 프로그램으로 빌드하면 콘솔이 없으므로 새로 연다.
#[cfg(windows)]
fn open_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AllocConsole() -> i32;
    }
    // 이미 콘솔이 있으면 실패하고, 있던 콘솔이 그대로 쓰인다.
    unsafe { AllocConsole() };
}
