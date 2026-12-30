//! Adds this app to the Steam library or the app menu and removes it, and shows how it went.
//!
//! The work runs in another thread. Results that need no answer are shown as a notice, and
//! questions and failures in a dialog.

#[cfg(not(windows))]
mod app_menu;
mod controllers;
mod shortcuts;
#[cfg(windows)]
mod start_menu;
pub mod steam_library;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::translation::tr;
use crate::ui::dialog;
use crate::ui::notice::{self, Notice};

#[cfg(windows)]
use start_menu as app_menu;

/// Most work is done sooner. Showing that it is in progress would only flicker.
const WORKING_DELAY: Duration = Duration::from_millis(300);
const DIALOG_WIDTH: f32 = 440.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Add,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    SteamLibrary,
    /// The Start menu on Windows.
    AppMenu,
}

/// How adding or removing went.
pub enum Outcome {
    /// Done, or there was nothing to do.
    Done(&'static str),
    /// Done through the debug mode of Steam. Deleting this file turns it off.
    DoneInDebugMode(&'static str, PathBuf),
    /// Steam has to be exited, or its debug mode turned on.
    SteamRunning,
}

#[derive(Debug)]
pub struct Failure {
    pub message: String,
    can_retry: bool,
}

impl Failure {
    /// A failure that trying again does not solve.
    pub fn lasting(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            can_retry: false,
        }
    }
}

impl<T: Into<String>> From<T> for Failure {
    fn from(message: T) -> Self {
        Self {
            message: message.into(),
            can_retry: true,
        }
    }
}

/// What runs in the other thread.
#[derive(Clone)]
enum Job {
    Change,
    TurnOnDebugMode,
    TurnOffDebugMode(PathBuf),
}

/// What the dialog shows.
enum Question {
    SteamRunning,
    DebugModeTurnedOn,
    /// The result, and the file that keeps the debug mode on.
    TurnOffDebugMode(&'static str, PathBuf),
    Failed(Failure, Job),
}

enum Next {
    Notice(&'static str),
    Ask(Question),
}

struct Work {
    result: Receiver<Next>,
    started: Instant,
}

impl Work {
    /// Whether to show that it is in progress.
    fn visible(&self, ctx: &egui::Context) -> bool {
        let left = WORKING_DELAY.saturating_sub(self.started.elapsed());
        if !left.is_zero() {
            ctx.request_repaint_after(left);
        }
        left.is_zero()
    }
}

pub struct Registration {
    action: Action,
    place: Place,
    work: Option<Work>,
    question: Option<Question>,
}

impl Registration {
    pub fn new() -> Self {
        Self {
            action: Action::Add,
            place: Place::SteamLibrary,
            work: None,
            question: None,
        }
    }

    /// Whether something is in progress or waits for an answer.
    pub fn is_busy(&self) -> bool {
        self.work.is_some() || self.question.is_some()
    }

    /// Whether the dialog is open.
    pub fn is_asking(&self) -> bool {
        self.question.is_some()
    }

    pub fn start(&mut self, action: Action, place: Place, ctx: &egui::Context) {
        self.action = action;
        self.place = place;
        self.run(Job::Change, ctx);
    }

    fn run(&mut self, job: Job, ctx: &egui::Context) {
        let (action, place, ctx) = (self.action, self.place, ctx.clone());
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(work(job, action, place));
            ctx.request_repaint();
        });
        self.work = Some(Work {
            result,
            started: Instant::now(),
        });
    }

    pub fn show(&mut self, ctx: &egui::Context, notice: &mut Notice) {
        match self.work.as_ref().map(|work| work.result.try_recv()) {
            Some(Ok(next)) => {
                self.work = None;
                // The menu was already drawn as busy in this pass.
                ctx.request_repaint();
                self.question = match next {
                    Next::Notice(message) => {
                        notice.set(message.to_owned());
                        None
                    }
                    Next::Ask(question) => Some(question),
                };
            }
            Some(Err(TryRecvError::Disconnected)) => self.work = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }

        let working = self.work.as_ref().is_some_and(|work| work.visible(ctx));
        let Some(question) = &self.question else {
            if working {
                notice::draw(ctx, tr().working);
            }
            return;
        };
        let title = match (self.place, self.action) {
            (Place::SteamLibrary, Action::Add) => tr().steam_add_title,
            (Place::SteamLibrary, Action::Remove) => tr().steam_remove_title,
            (Place::AppMenu, Action::Add) => tr().menu.add_title,
            (Place::AppMenu, Action::Remove) => tr().menu.remove_title,
        };
        let idle = self.work.is_none();
        let modal = dialog::modal(ctx, "registration", |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.heading(title);
            ui.add_space(10.0);
            question.show_message(ui, self.action);
            ui.add_space(14.0);
            ui.add_enabled_ui(idle, |ui| question.show_buttons(ui, working))
                .inner
        });
        match modal.inner {
            Some(Answer::Run(job)) => self.run(job, ctx),
            Some(Answer::Close) => self.question = None,
            None if idle && modal.should_close() => self.question = None,
            None => {}
        }
    }
}

enum Answer {
    Run(Job),
    Close,
}

impl Question {
    fn show_message(&self, ui: &mut egui::Ui, action: Action) {
        match self {
            Question::SteamRunning => {
                ui.label(tr().steam_running);
            }
            Question::DebugModeTurnedOn => {
                ui.label(tr().debug_turned_on);
            }
            Question::TurnOffDebugMode(result, _) => {
                ui.strong(*result);
                ui.add_space(8.0);
                if action == Action::Add {
                    ui.label(tr().connected_controllers);
                    ui.add_space(8.0);
                }
                ui.label(tr().debug_is_on);
            }
            Question::Failed(failure, _) => {
                ui.label(&failure.message);
            }
        }
    }

    /// The buttons, and `Working` next to them.
    fn show_buttons(&self, ui: &mut egui::Ui, working: bool) -> Option<Answer> {
        let left = match self {
            Question::SteamRunning => Some((tr().turn_on_debug, Job::TurnOnDebugMode)),
            Question::TurnOffDebugMode(_, file) => {
                Some((tr().turn_off_debug, Job::TurnOffDebugMode(file.clone())))
            }
            Question::DebugModeTurnedOn | Question::Failed(..) => None,
        };
        let retry = match self {
            Question::SteamRunning | Question::DebugModeTurnedOn => Some(Job::Change),
            Question::Failed(failure, job) if failure.can_retry => Some(job.clone()),
            Question::Failed(..) | Question::TurnOffDebugMode(..) => None,
        };
        let close = match self {
            Question::TurnOffDebugMode(..) => tr().keep_debug,
            _ => tr().close,
        };

        let mut answer = None;
        ui.horizontal(|ui| {
            ui.set_min_height(dialog::BUTTON_HEIGHT);
            if let Some((label, job)) = left
                && ui.add(dialog::button(label)).clicked()
            {
                answer = Some(Answer::Run(job));
            }
            if working {
                ui.label(tr().working);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(job) = retry
                    && ui.add(dialog::button(tr().try_again)).clicked()
                {
                    answer = Some(Answer::Run(job));
                }
                if ui.add(dialog::button(close)).clicked() {
                    answer = Some(Answer::Close);
                }
            });
        });
        answer
    }
}

pub fn change(action: Action, place: Place) -> Result<Outcome, Failure> {
    match place {
        Place::SteamLibrary => steam_library::change(action),
        Place::AppMenu => app_menu::change(action).map(Outcome::Done),
    }
}

fn work(job: Job, action: Action, place: Place) -> Next {
    let result = match &job {
        Job::Change => change(action, place).map(|outcome| match outcome {
            Outcome::Done(message) => Next::Notice(message),
            Outcome::DoneInDebugMode(message, file) => {
                Next::Ask(Question::TurnOffDebugMode(message, file))
            }
            Outcome::SteamRunning => Next::Ask(Question::SteamRunning),
        }),
        Job::TurnOnDebugMode => {
            steam_library::turn_on_debug_mode().map(|()| Next::Ask(Question::DebugModeTurnedOn))
        }
        Job::TurnOffDebugMode(file) => {
            steam_library::turn_off_debug_mode(file).map(|()| Next::Notice(tr().debug_turns_off))
        }
    };
    result.unwrap_or_else(|failure| Next::Ask(Question::Failed(failure, job)))
}
