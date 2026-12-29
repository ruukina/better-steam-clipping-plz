//! Features used in a terminal, without opening a window.

use std::ffi::OsString;

#[cfg(not(windows))]
use crate::app_menu;
use crate::steam_library;
use crate::text::{self, tr};

pub type Command = Box<dyn FnOnce() -> Result<(), String>>;

/// What the arguments ask for.
pub enum Request {
    /// Open the window. With a folder, show the videos in it.
    Open(Option<OsString>),
    /// Run a feature in the terminal.
    Run(Command),
}

/// `language` is the value taken out by [`take_language`], and `args` is the rest.
pub fn parse(language: Option<&str>, args: Vec<OsString>) -> Request {
    if wants_help(&args) {
        return run_later(help);
    }
    if language.is_some_and(|language| !text::supports(language)) {
        return fail((tr().unknown_language)(&text::languages()));
    }
    let Some(first) = args.into_iter().next() else {
        return Request::Open(None);
    };
    match first.to_str() {
        Some("--add-to-steam") => run_later(steam_library::add),
        Some("--remove-from-steam") => run_later(steam_library::remove),
        #[cfg(not(windows))]
        Some("--add-to-menu") => run_later(app_menu::add),
        #[cfg(not(windows))]
        Some("--remove-from-menu") => run_later(app_menu::remove),
        #[cfg(windows)]
        Some("--add-to-menu" | "--remove-from-menu") => fail(tr().only_on_linux.to_owned()),
        Some(option) if option.starts_with('-') => fail((tr().unknown_option)(option)),
        _ => Request::Open(Some(first)),
    }
}

fn run_later(command: fn() -> Result<(), String>) -> Request {
    Request::Run(Box::new(command))
}

fn fail(message: String) -> Request {
    Request::Run(Box::new(|| Err(message)))
}

/// Whether to show the help. With other options, only the help is shown.
pub fn wants_help(args: &[OsString]) -> bool {
    args.iter().any(|arg| arg == "--help" || arg == "-h")
}

/// Takes `--lang` and its value out of the arguments and returns the value. It is empty if there is
/// no value.
pub fn take_language(args: &mut Vec<OsString>) -> Option<String> {
    let at = args.iter().position(|arg| arg == "--lang")?;
    let value = args.drain(at..args.len().min(at + 2)).nth(1);
    Some(value.map_or_else(String::new, |value| value.to_string_lossy().into_owned()))
}

fn help() -> Result<(), String> {
    println!("{}", help_text());
    Ok(())
}

fn help_text() -> String {
    let tr = tr();
    let language = (tr.help_language)(&text::languages());
    let options = [
        (format!("--lang {}", tr.help_language_value), &*language),
        ("--add-to-steam".to_owned(), tr.help_add_to_steam),
        ("--remove-from-steam".to_owned(), tr.help_remove_from_steam),
        #[cfg(not(windows))]
        ("--add-to-menu".to_owned(), tr.menu.help_add),
        #[cfg(not(windows))]
        ("--remove-from-menu".to_owned(), tr.menu.help_remove),
        ("-h, --help".to_owned(), tr.help_help),
    ];
    let column = options.iter().map(|(option, _)| columns(option)).max();
    let column = column.unwrap_or(0) + 3;

    let mut text = format!(
        "{}\n\n{}\n\n{}",
        (tr.help_usage)(env!("CARGO_PKG_NAME")),
        tr.help_no_folder,
        tr.help_options
    );
    for (option, description) in options {
        let space = " ".repeat(column - columns(&option));
        let description = description.replace('\n', &format!("\n  {}", " ".repeat(column)));
        text += &format!("\n  {option}{space}{description}");
    }
    text
}

/// Number of columns in a terminal. Korean letters take two.
fn columns(text: &str) -> usize {
    (text.chars())
        .map(|letter| if letter.is_ascii() { 1 } else { 2 })
        .sum()
}

/// Runs the command and prints its error. Returns the exit code of the program.
pub fn run(command: Command) -> i32 {
    #[cfg(windows)]
    open_console();

    let result = command();
    if let Err(text) = &result {
        eprintln!("{text}");
    }

    #[cfg(windows)]
    {
        println!("\n{}", tr().press_enter);
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    i32::from(result.is_err())
}

/// A program built for windows has no console, so open one.
#[cfg(windows)]
fn open_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AllocConsole() -> i32;
    }
    // Fails if there is a console already, and that one is used.
    unsafe { AllocConsole() };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_language_out_of_arguments() {
        let take = |args: &[&str]| {
            let mut args: Vec<OsString> = args.iter().map(OsString::from).collect();
            let language = take_language(&mut args);
            (language, args)
        };
        let rest = |args: &[&str]| args.iter().map(OsString::from).collect::<Vec<_>>();
        let ko = Some("ko".to_owned());
        assert_eq!(take(&["--lang", "ko"]), (ko.clone(), rest(&[])));
        assert_eq!(take(&["--lang", "ko", "a"]), (ko.clone(), rest(&["a"])));
        assert_eq!(take(&["a", "--lang", "ko"]), (ko, rest(&["a"])));
        assert_eq!(take(&["a", "--lang"]), (Some(String::new()), rest(&["a"])));
        assert_eq!(take(&["a"]), (None, rest(&["a"])));
    }

    #[test]
    fn tells_options_from_folders() {
        let opens = |args: &[&str]| {
            let mut args = args.iter().map(OsString::from).collect();
            let language = take_language(&mut args);
            match parse(language.as_deref(), args) {
                Request::Open(folder) => Some(folder),
                Request::Run(_) => None,
            }
        };
        assert_eq!(opens(&[]), Some(None));
        assert_eq!(opens(&["videos"]), Some(Some("videos".into())));
        assert_eq!(opens(&["--lang", "en", "a"]), Some(Some("a".into())));
        for args in [
            &["--help"][..],
            &["-h"],
            &["--add-to-steam", "--help"],
            &["--lang"],
            &["--lang", "jp"],
            &["--hlep"],
        ] {
            assert_eq!(opens(args), None, "{args:?}");
        }
    }
}
