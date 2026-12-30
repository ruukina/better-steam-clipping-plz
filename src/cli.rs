//! Adds the app to the Steam library or the app menu from a terminal, such as over SSH, without
//! opening a window.
//!
//! Not on Windows, where an app with a window cannot write to the terminal that started it.

use std::ffi::OsString;
use std::io::Write;

use crate::registration::{self, Action, Failure, Outcome, Place, steam_library};
use crate::translation::tr;

const OPTIONS: [(&str, Action, Place); 4] = [
    ("--add-to-steam", Action::Add, Place::SteamLibrary),
    ("--remove-from-steam", Action::Remove, Place::SteamLibrary),
    ("--add-to-menu", Action::Add, Place::AppMenu),
    ("--remove-from-menu", Action::Remove, Place::AppMenu),
];

#[derive(Debug, PartialEq)]
enum Request {
    Help,
    /// What to do, in the order given.
    Change(Vec<(Action, Place)>),
}

/// Does what the arguments ask for and returns the exit code of the program.
pub fn run(args: &[OsString]) -> i32 {
    let done = parse(args).and_then(|request| match request {
        Request::Help => {
            println!("{}", help());
            Ok(())
        }
        Request::Change(changes) => changes
            .into_iter()
            .try_for_each(|(action, place)| change(action, place)),
    });
    match done {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

/// With `--help`, only the help is shown.
fn parse(args: &[OsString]) -> Result<Request, String> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(Request::Help);
    }
    args.iter()
        .map(|arg| {
            OPTIONS
                .iter()
                .find(|(option, ..)| arg == option)
                .map(|(_, action, place)| (*action, *place))
                .ok_or_else(|| (tr().cli.unknown_option)(&arg.to_string_lossy()))
        })
        .collect::<Result<_, _>>()
        .map(Request::Change)
}

fn help() -> String {
    let tr = &tr().cli;
    let app = env!("CARGO_PKG_NAME");
    let mut text = format!("{}\n\n{}", (tr.usage)(app), tr.options);
    let descriptions = OPTIONS.map(|(option, action, place)| {
        let description = match (action, place) {
            (Action::Add, Place::SteamLibrary) => tr.add_to_steam,
            (Action::Remove, Place::SteamLibrary) => tr.remove_from_steam,
            (Action::Add, Place::AppMenu) => tr.add_to_menu,
            (Action::Remove, Place::AppMenu) => tr.remove_from_menu,
        };
        (option, description)
    });
    for (option, description) in descriptions.into_iter().chain([("-h, --help", tr.help)]) {
        text += &format!("\n  {option:<22}{description}");
    }
    text
}

fn change(action: Action, place: Place) -> Result<(), String> {
    let message = |failure: Failure| failure.message;
    match registration::change(action, place).map_err(message)? {
        Outcome::Done(result) => println!("{result}"),
        Outcome::DoneInDebugMode(result, file) => {
            println!("{result}\n");
            if action == Action::Add {
                println!("{}\n", tr().connected_controllers);
            }
            println!("{}\n", tr().debug_is_on);
            if confirm(tr().cli.turn_off_debug) {
                steam_library::turn_off_debug_mode(&file).map_err(message)?;
                println!("{}", tr().debug_turns_off);
            }
        }
        Outcome::SteamRunning => {
            println!("{}\n", tr().steam_running);
            if !confirm(tr().cli.turn_on_debug) {
                return Err(tr().cli.nothing_changed.to_owned());
            }
            steam_library::turn_on_debug_mode().map_err(message)?;
            // The app is not added or removed yet.
            return Err(tr().debug_turned_on.to_owned());
        }
    }
    Ok(())
}

/// Anything other than `y` or `yes` is a no, and so is no answer.
fn confirm(question: &str) -> bool {
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    if !matches!(std::io::stdin().read_line(&mut answer), Ok(1..)) {
        println!();
    }
    matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_arguments() {
        let parse = |args: &[&str]| parse(&args.iter().map(OsString::from).collect::<Vec<_>>());
        let add_to_steam = (Action::Add, Place::SteamLibrary);
        let remove_from_menu = (Action::Remove, Place::AppMenu);
        assert_eq!(
            parse(&["--add-to-steam"]),
            Ok(Request::Change(vec![add_to_steam]))
        );
        assert_eq!(
            parse(&["--add-to-steam", "--remove-from-menu"]),
            Ok(Request::Change(vec![add_to_steam, remove_from_menu]))
        );
        assert_eq!(parse(&["-h"]), Ok(Request::Help));
        assert_eq!(parse(&["--add-to-steam", "--help"]), Ok(Request::Help));
        for args in [&["--hlep"][..], &["videos"], &["--add-to-steam", "x"]] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn help_lists_every_option() {
        let help = help();
        for (option, ..) in OPTIONS {
            assert!(help.contains(option), "{option}");
        }
    }
}
