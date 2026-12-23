// SPDX-License-Identifier: GPL-3.0-only

//! Library of saved commands.
//!
//! A saved command is text the user keeps for later. Nothing here runs or
//! writes to a terminal: a command only reaches one through the composer of
//! [`crate::broadcast`]. This module and [`store`] do not depend on the UI
//! toolkit; [`panel`] does.

use crate::{
    fl,
    sessions::{Folder, Leaf, name_order},
};

pub mod panel;
pub mod store;

pub const NAME_LIMIT: usize = 120;
pub const DESCRIPTION_LIMIT: usize = 500;
/// Longest line accepted by a terminal in canonical mode, newline included.
pub const COMMAND_LIMIT: usize = 4096;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SavedCommand {
    pub id: String,
    pub folder_id: Option<String>,
    pub name: String,
    pub description: String,
    pub command: String,
    pub favorite: bool,
}

/// User-editable fields of a command.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommandDraft {
    pub folder_id: Option<String>,
    pub name: String,
    pub description: String,
    pub command: String,
    pub favorite: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Library {
    pub folders: Vec<Folder>,
    pub commands: Vec<SavedCommand>,
}

impl Library {
    pub fn command(&self, id: &str) -> Option<&SavedCommand> {
        self.commands.iter().find(|c| c.id == id)
    }

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn favorites(&self) -> Vec<&SavedCommand> {
        let mut list: Vec<_> = self.commands.iter().filter(|c| c.favorite).collect();
        list.sort_by(|a, b| name_order(&a.name, &b.name));
        list
    }
}

impl Leaf for SavedCommand {
    fn id(&self) -> &str {
        &self.id
    }

    fn folder_id(&self) -> Option<&str> {
        self.folder_id.as_deref()
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn favorite(&self) -> bool {
        self.favorite
    }

    fn matches(&self, query: &str) -> bool {
        [&self.name, &self.description, &self.command]
            .iter()
            .any(|text| text.to_lowercase().contains(query))
    }
}

/// Why a text cannot be sent to a terminal, nor saved to be sent later.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    Empty,
    MultiLine,
    Control,
    Invisible,
    TooLong,
}

impl Problem {
    pub fn message(self) -> String {
        match self {
            Self::Empty => fl!("command-problem-empty"),
            Self::MultiLine => fl!("command-problem-lines"),
            Self::Control => fl!("command-problem-control"),
            Self::Invisible => fl!("command-problem-invisible"),
            Self::TooLong => fl!("command-problem-long"),
        }
    }
}

/// Only one printable line is accepted: anything else could run something
/// other than what the composer and the confirmation show.
pub fn check(command: &str) -> Option<Problem> {
    if command.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        return Some(Problem::MultiLine);
    }
    if command.chars().any(char::is_control) {
        return Some(Problem::Control);
    }
    // Zero-width and bidirectional controls make text read differently from
    // what is sent.
    if command.chars().any(|c| {
        matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    }) {
        return Some(Problem::Invisible);
    }
    if command.trim().is_empty() {
        return Some(Problem::Empty);
    }
    (command.len() >= COMMAND_LIMIT).then_some(Problem::TooLong)
}

/// Commands offered while the library is empty, by folder. They only read
/// state, but are not presented as safe: output may be sensitive.
pub fn examples() -> Vec<(String, Vec<CommandDraft>)> {
    let draft = |name: String, command: &str| CommandDraft {
        name,
        command: command.to_string(),
        ..CommandDraft::default()
    };
    vec![
        (
            fl!("commands-example-linux"),
            vec![
                draft(fl!("commands-example-uptime"), "uptime"),
                draft(fl!("commands-example-disk"), "df -h"),
                draft(fl!("commands-example-memory"), "free -h"),
                draft(fl!("commands-example-hostname"), "hostname"),
                draft(fl!("commands-example-processes"), "ps aux"),
            ],
        ),
        (
            "Kubernetes".to_string(),
            vec![
                draft(fl!("commands-example-pods"), "kubectl get pods -A"),
                draft(fl!("commands-example-nodes"), "kubectl get nodes"),
            ],
        ),
        (
            fl!("commands-example-network"),
            vec![
                draft(fl!("commands-example-addresses"), "ip addr"),
                draft(fl!("commands-example-ports"), "ss -tln"),
            ],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_printable_line_is_accepted() {
        assert_eq!(check("df -h"), None);
        assert_eq!(check("  "), Some(Problem::Empty));
        assert_eq!(check("a\nb"), Some(Problem::MultiLine));
        assert_eq!(check("reboot\r"), Some(Problem::MultiLine));
        assert_eq!(check("a\u{1b}[A"), Some(Problem::Control));
        assert_eq!(check("a\tb"), Some(Problem::Control));
        assert_eq!(check("rm \u{202e}txt"), Some(Problem::Invisible));
        assert_eq!(check(&"x".repeat(COMMAND_LIMIT)), Some(Problem::TooLong));
        assert_eq!(check(&"x".repeat(COMMAND_LIMIT - 1)), None);
        assert_eq!(check("echo ação"), None);
    }
}
