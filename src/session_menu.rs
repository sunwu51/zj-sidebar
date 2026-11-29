use std::collections::BTreeMap;

use zellij_tile::prelude::*;

use crate::sessions::Kind;
use crate::ui::Line;
use crate::widgets::{Item, Menu, Outcome, Prompt, PromptOutcome};

pub struct Target {
    kind: Kind,
    id: String,
    cwd: String,
}

#[derive(Clone)]
pub enum Action {
    Attach,
    Rename,
    Archive,
}

#[derive(Default)]
pub enum SessionMenu {
    #[default]
    Closed,
    Choose(Menu<Action>, Target, String),
    Edit(Prompt<Target>, bool),
    Archive(Menu<bool>, Target, bool),
}

pub enum Response {
    Handled,
    Attach(String),
    Updated,
}

impl SessionMenu {
    pub fn open(&mut self, kind: Kind, id: &str, cwd: &str, title: &str, row: usize) {
        let menu = Menu::new(
            "Session",
            vec![
                Item::new("Attach", Action::Attach).key('a'),
                Item::new("Rename", Action::Rename).key('r'),
                Item::new(
                    if kind == Kind::Codex {
                        "Archive"
                    } else {
                        "Hide from sidebar"
                    },
                    Action::Archive,
                )
                .key('h'),
            ],
        )
        .below_row(row);
        *self = Self::Choose(
            menu,
            Target {
                kind,
                id: id.into(),
                cwd: cwd.into(),
            },
            title.into(),
        );
    }

    pub fn input(&mut self, event: &Event, helper: &str, codex: &str) -> Option<Response> {
        match self {
            Self::Closed => return None,
            Self::Choose(menu, _, _) => {
                let outcome = match event {
                    Event::Key(key) => menu.key(key),
                    Event::Mouse(Mouse::LeftClick(y, x)) => menu.click(*y as usize, *x),
                    Event::Mouse(Mouse::Hover(y, x)) => {
                        menu.hover(*y as usize, *x);
                        Outcome::Handled
                    }
                    Event::Mouse(_) => Outcome::Handled,
                    _ => return None,
                };
                if let Outcome::Handled = outcome {
                    return Some(Response::Handled);
                }
                let Self::Choose(_, target, title) = std::mem::take(self) else {
                    unreachable!()
                };
                match outcome {
                    Outcome::Pick(Action::Attach) => return Some(Response::Attach(target.id)),
                    Outcome::Pick(Action::Rename) => {
                        *self = Self::Edit(
                            Prompt::new("Rename session", "Name (Ctrl+U clears)", title, target),
                            false,
                        );
                    }
                    Outcome::Pick(Action::Archive) => {
                        let codex = target.kind == Kind::Codex;
                        let mut menu = Menu::new(
                            if codex { "Archive session" } else { "Hide session" },
                            vec![Item::new("Cancel", false), Item::new(if codex { "Archive" } else { "Hide" }, true)],
                        ).message(title).message(if codex {
                            "Archive this session and its child sessions in Codex? Use codex unarchive to restore."
                        } else {
                            "Hide from both sidebar session lists? The Claude conversation is kept."
                        });
                        menu.centered = true;
                        *self = Self::Archive(menu, target, false);
                    }
                    _ => {}
                }
            }
            Self::Edit(prompt, saving) => match event {
                Event::RunCommandResult(code, _, err, ctx)
                    if *saving && ctx.get("rename") == Some(&prompt.act.id) =>
                {
                    if *code == Some(0) {
                        *self = Self::Closed;
                        return Some(Response::Updated);
                    }
                    *saving = false;
                    prompt.label = "Name (Ctrl+U clears)".into();
                    let error = String::from_utf8_lossy(err);
                    prompt.error = Some(
                        error
                            .lines()
                            .find(|s| !s.is_empty())
                            .unwrap_or("Rename failed")
                            .into(),
                    );
                }
                Event::Key(key) if !*saving => match prompt.key(key) {
                    PromptOutcome::Cancel => *self = Self::Closed,
                    PromptOutcome::Submit(name) if name.is_empty() => {
                        prompt.error = Some("Enter a name".into())
                    }
                    PromptOutcome::Submit(name) => {
                        let t = &prompt.act;
                        let kind = match t.kind {
                            Kind::Claude => "claude",
                            Kind::Codex => "codex",
                        };
                        // Keep Unicode intact across Zellij's Windows command argument handling.
                        let encoded: String =
                            name.bytes().map(|byte| format!("{byte:02x}")).collect();
                        run_command(
                            &[
                                helper,
                                "rename-encoded",
                                kind,
                                &t.id,
                                &t.cwd,
                                &encoded,
                                codex,
                            ],
                            BTreeMap::from([("rename".into(), t.id.clone())]),
                        );
                        *saving = true;
                        prompt.label = "Saving…".into();
                    }
                    PromptOutcome::Handled => {}
                },
                Event::PastedText(text) if !*saving => prompt.paste(text),
                Event::Mouse(_) | Event::Key(_) | Event::PastedText(_) => {}
                _ => return None,
            },
            Self::Archive(menu, target, saving) => {
                if let Event::RunCommandResult(code, _, err, ctx) = event {
                    if *saving && ctx.get("archive") == Some(&target.id) {
                        if *code == Some(0) {
                            *self = Self::Closed;
                            return Some(Response::Updated);
                        }
                        *saving = false;
                        menu.message
                            .push(String::from_utf8_lossy(err).trim().to_string());
                    } else {
                        return None;
                    }
                } else {
                    let outcome = match event {
                        Event::Key(key) if !*saving => menu.key(key),
                        Event::Mouse(Mouse::LeftClick(y, x)) if !*saving => {
                            menu.click(*y as usize, *x)
                        }
                        Event::Key(_) | Event::Mouse(_) | Event::PastedText(_) => Outcome::Handled,
                        _ => return None,
                    };
                    match outcome {
                        Outcome::Pick(true) => {
                            let kind = if target.kind == Kind::Codex {
                                "codex"
                            } else {
                                "claude"
                            };
                            run_command(
                                &[helper, "archive", kind, &target.id, &target.cwd, codex],
                                BTreeMap::from([("archive".into(), target.id.clone())]),
                            );
                            *saving = true;
                        }
                        Outcome::Close | Outcome::Back | Outcome::Pick(false) => {
                            *self = Self::Closed
                        }
                        Outcome::Handled => {}
                    }
                }
            }
        }
        Some(Response::Handled)
    }

    pub fn draw(&mut self, lines: &mut Vec<Line>, cols: usize, rows: usize) {
        match self {
            Self::Choose(menu, _, _) => menu.draw(lines, cols, rows),
            Self::Edit(prompt, _) => prompt.draw(lines, cols, rows),
            Self::Archive(menu, _, _) => menu.draw(lines, cols, rows),
            Self::Closed => {}
        }
    }
}
