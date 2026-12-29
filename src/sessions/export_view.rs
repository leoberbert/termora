// SPDX-License-Identifier: GPL-3.0-only

//! What goes into a backup, for the user to choose before it is written.

use super::{Catalog, backup::PASSPHRASE_MIN};
use crate::{
    access::{Kind, access},
    connections::credentials,
    design, fl,
};
use cosmic::{Element, iced::Length, widget};
use secstr::SecUtf8;

pub const FIELD_ID: &str = "sessions-export-passphrase";

#[derive(Clone, Debug)]
pub enum ExportMessage {
    /// Whether the saved passwords go too.
    Passwords(bool),
    /// How many entries the Passwords menu has.
    Named(usize),
    Passphrase(SecUtf8),
    Repeat(SecUtf8),
    ShowPassphrase,
}

#[derive(Clone, Debug)]
pub struct Export {
    sessions: usize,
    folders: usize,
    /// Sessions with a saved password.
    saved: usize,
    /// Entries of the Passwords menu.
    named: usize,
    passwords: bool,
    passphrase: SecUtf8,
    repeat: SecUtf8,
    visible: bool,
}

/// A backup that was written.
#[derive(Clone, Debug)]
pub struct Exported {
    pub path: std::path::PathBuf,
    /// Passwords in it.
    pub passwords: usize,
    /// Sessions whose password the keyring no longer has.
    pub missing: Vec<String>,
}

impl Export {
    pub fn new(catalog: &Catalog) -> Self {
        let saved = catalog.sessions.iter().filter(|s| s.credential).count();
        Self {
            sessions: catalog.sessions.len(),
            folders: catalog.folders.len(),
            saved,
            named: 0,
            passwords: credentials::AVAILABLE && saved > 0,
            passphrase: SecUtf8::from(""),
            repeat: SecUtf8::from(""),
            visible: false,
        }
    }

    pub fn update(&mut self, message: ExportMessage) {
        match message {
            ExportMessage::Passwords(on) => self.passwords = on,
            ExportMessage::Named(count) => {
                self.named = count;
                // With session passwords, the choice was already on screen.
                if self.saved == 0 && count > 0 {
                    self.passwords = true;
                }
            }
            ExportMessage::Passphrase(text) => self.passphrase = text,
            ExportMessage::Repeat(text) => self.repeat = text,
            ExportMessage::ShowPassphrase => self.visible = !self.visible,
        }
    }

    /// What closes the passwords; `None` when they stay out.
    pub fn passphrase(&self) -> Option<&SecUtf8> {
        self.passwords.then_some(&self.passphrase)
    }

    fn problem(&self) -> Option<String> {
        if !self.passwords {
            None
        } else if self.passphrase.unsecure().chars().count() < PASSPHRASE_MIN {
            Some(fl!("data-export-short", count = PASSPHRASE_MIN))
        } else if self.passphrase != self.repeat {
            Some(fl!("data-export-mismatch"))
        } else {
            None
        }
    }

    pub fn ready(&self) -> bool {
        (self.sessions > 0 || self.passwords) && self.problem().is_none()
    }

    pub fn view(&self) -> Element<'_, ExportMessage> {
        if self.sessions == 0 && self.named == 0 {
            return widget::text::body(fl!("data-export-empty")).into();
        }
        let caption = |text: String, color| {
            widget::text::caption(text).class(cosmic::theme::Text::Color(color))
        };
        let mut column = widget::column::with_capacity(7).spacing(12);
        if self.sessions > 0 {
            column = column
                .push(widget::text::body(fl!(
                    "data-export-contents",
                    count = self.sessions
                )))
                .push(widget::text::body(fl!(
                    "data-export-folders",
                    count = self.folders
                )));
        }
        if self.saved + self.named > 0 && credentials::AVAILABLE {
            let label = match (self.saved, self.named) {
                (saved, 0) => fl!("data-export-passwords", count = saved),
                (0, named) => fl!("data-export-passwords-menu", count = named),
                (saved, named) => {
                    fl!("data-export-passwords-both", sessions = saved, menu = named)
                }
            };
            column = column.push(access(
                widget::checkbox(self.passwords)
                    .label(label)
                    .on_toggle(ExportMessage::Passwords),
                Kind::Click,
            ));
        }
        if self.passwords {
            let input = |label, value: &'_ SecUtf8, message: fn(SecUtf8) -> ExportMessage, id| {
                let mut input = widget::secure_input(
                    "",
                    value.unsecure().to_string(),
                    Some(ExportMessage::ShowPassphrase),
                    !self.visible,
                )
                .on_input(move |text| message(text.into()));
                if let Some(id) = id {
                    input = input.id(widget::Id::new(id));
                }
                widget::column::with_capacity(2)
                    .push(widget::text::caption(label))
                    .push(input)
                    .spacing(4)
                    .width(Length::Fill)
            };
            column = column.push(
                widget::row::with_capacity(2)
                    .push(input(
                        fl!("data-export-passphrase"),
                        &self.passphrase,
                        ExportMessage::Passphrase,
                        Some(FIELD_ID),
                    ))
                    .push(input(
                        fl!("data-export-repeat"),
                        &self.repeat,
                        ExportMessage::Repeat,
                        None,
                    ))
                    .spacing(12),
            );
            // Nothing is wrong before something was typed.
            let hint = match self.problem() {
                Some(problem) if !self.passphrase.unsecure().is_empty() => {
                    caption(problem, design::warning_text())
                }
                _ => caption(
                    fl!("data-export-passphrase-about"),
                    design::secondary_text(),
                ),
            };
            column = column.push(hint);
        }
        column
            .push(widget::text::body(fl!("data-export-without")))
            .push(widget::text::body(fl!("data-export-warning")))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_need_a_long_passphrase_typed_twice() {
        let mut export = Export {
            sessions: 1,
            folders: 0,
            saved: 1,
            named: 0,
            passwords: true,
            passphrase: "".into(),
            repeat: "".into(),
            visible: false,
        };
        assert!(!export.ready());
        export.update(ExportMessage::Passphrase("curta".into()));
        export.update(ExportMessage::Repeat("curta".into()));
        assert!(!export.ready());
        export.update(ExportMessage::Passphrase("frase longa".into()));
        assert!(!export.ready(), "typed differently");
        export.update(ExportMessage::Repeat("frase longa".into()));
        assert!(export.ready() && export.passphrase().is_some());
        assert!(!format!("{export:?}").contains("frase longa"));
        export.update(ExportMessage::Passwords(false));
        export.update(ExportMessage::Repeat("".into()));
        assert!(export.ready() && export.passphrase().is_none());
    }
}
