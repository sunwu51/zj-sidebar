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
}

#[derive(Default)]
pub enum SessionMenu {
    #[default]
    Closed,
    Choose(Menu<Action>, Target, String),
    Edit(Prompt<Target>, bool),
}

pub enum Response {
    Handled,
    Attach(String),
    Renamed,
}

impl SessionMenu {
    pub fn open(&mut self, kind: Kind, id: &str, cwd: &str, title: &str, row: usize) {
        let menu = Menu::new(
            "Session",
            vec![
                Item::new("Attach", Action::Attach).key('a'),
                Item::new("Rename", Action::Rename).key('r'),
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
                    _ => {}
                }
            }
            Self::Edit(prompt, saving) => match event {
                Event::RunCommandResult(code, _, err, ctx)
                    if *saving && ctx.get("rename") == Some(&prompt.act.id) =>
                {
                    if *code == Some(0) {
                        *self = Self::Closed;
                        return Some(Response::Renamed);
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
        }
        Some(Response::Handled)
    }

    pub fn draw(&mut self, lines: &mut Vec<Line>, cols: usize, rows: usize) {
        match self {
            Self::Choose(menu, _, _) => menu.draw(lines, cols, rows),
            Self::Edit(prompt, _) => prompt.draw(lines, cols, rows),
            Self::Closed => {}
        }
    }
}
