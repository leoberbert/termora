// SPDX-License-Identifier: GPL-3.0-only

//! Commands sent through the composer ([`crate::broadcast`]).
//!
//! Only what the composer sent is known here: text typed in a terminal, its
//! output and exit codes are never captured. Recording is off until the user
//! turns it on, because commands are stored as plain text. This module and
//! [`store`] do not depend on the UI toolkit; [`panel`] does.

pub mod panel;
pub mod store;

/// What happened to one destination. Queued says nothing about the write to
/// the PTY nor about the command itself, so there is no "sent" or "succeeded".
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// Accepted by the input queue of that terminal, and only that one.
    Queued,
    /// The terminal no longer takes input.
    Failed,
    /// Not the connection that was selected any more; nothing was written.
    Skipped,
}

impl Outcome {
    pub const ALL: [Self; 3] = [Self::Queued, Self::Failed, Self::Skipped];

    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    fn parse(text: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|o| o.as_str() == text)
            .unwrap_or(Self::Skipped)
    }
}

/// A destination as it was when the command was sent; later changes to the
/// session do not alter it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Destination {
    pub name: String,
    /// Empty for a local terminal.
    pub host: String,
    pub port: Option<u16>,
    /// As registered in the session, possibly empty.
    pub user: String,
    pub production: bool,
    /// Address and position of the tab.
    pub details: String,
    pub outcome: Outcome,
}

/// One send, whatever the number of destinations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    /// 0 until it is stored.
    pub id: i64,
    pub command: String,
    /// Unix seconds.
    pub sent_at: i64,
    /// Local date and time of `sent_at`.
    pub day: String,
    pub time: String,
    /// Sent to the broadcast selection, not to one terminal picked for it.
    pub broadcast: bool,
    pub targets: Vec<Destination>,
}

impl Entry {
    pub fn production(&self) -> bool {
        self.targets.iter().any(|t| t.production)
    }

    pub fn count(&self, outcome: Outcome) -> usize {
        self.targets.iter().filter(|t| t.outcome == outcome).count()
    }

    pub fn names(&self) -> String {
        let names: Vec<&str> = self.targets.iter().map(|t| t.name.as_str()).collect();
        names.join(", ")
    }
}

/// When old entries are dropped; whichever limit is reached first.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Retention {
    pub days: u16,
    pub entries: u16,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Place {
    #[default]
    Any,
    Production,
    Local,
    /// A destination name.
    Named(String),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Filter {
    pub text: String,
    pub place: Place,
    pub outcome: Option<Outcome>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `needle` is the search text, trimmed and lowercase.
    fn matches(&self, entry: &Entry, needle: &str) -> bool {
        let contains = |text: &str| text.to_lowercase().contains(needle);
        let text = needle.is_empty()
            || contains(&entry.command)
            || entry
                .targets
                .iter()
                .any(|t| contains(&t.name) || contains(&t.host));
        text && match &self.place {
            Place::Any => true,
            Place::Production => entry.production(),
            Place::Local => entry.targets.iter().any(|t| t.host.is_empty()),
            Place::Named(name) => entry.targets.iter().any(|t| t.name == *name),
        } && self.outcome.is_none_or(|o| entry.count(o) > 0)
    }

    /// Indexes of the entries that match, in the given order.
    pub fn apply(&self, entries: &[Entry]) -> Vec<usize> {
        let needle = self.text.trim().to_lowercase();
        (0..entries.len())
            .filter(|i| self.matches(&entries[*i], &needle))
            .collect()
    }
}

#[cfg(test)]
pub fn sample(command: &str, targets: &[(&str, bool, Outcome)]) -> Entry {
    Entry {
        id: 0,
        command: command.into(),
        sent_at: 0,
        day: String::new(),
        time: String::new(),
        broadcast: targets.len() > 1,
        targets: targets
            .iter()
            .map(|(name, production, outcome)| Destination {
                name: (*name).into(),
                host: if *name == "local" {
                    String::new()
                } else {
                    format!("{name}.example.org")
                },
                port: Some(22),
                user: "deploy".into(),
                production: *production,
                details: String::new(),
                outcome: *outcome,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_combine_and_match_any_destination() {
        let entries = [
            sample(
                "Uptime",
                &[
                    ("web-01", true, Outcome::Queued),
                    ("web-02", true, Outcome::Failed),
                ],
            ),
            sample("df -h", &[("local", false, Outcome::Queued)]),
        ];
        let find = |text: &str, place: Place, outcome| {
            Filter {
                text: text.into(),
                place,
                outcome,
            }
            .apply(&entries)
        };
        assert_eq!(find("", Place::Any, None), [0, 1]);
        assert_eq!(find(" uptime ", Place::Any, None), [0]);
        assert_eq!(find("web-02.EXAMPLE", Place::Any, None), [0]);
        assert_eq!(find("", Place::Any, Some(Outcome::Failed)), [0]);
        assert_eq!(find("", Place::Local, Some(Outcome::Queued)), [1]);
        assert_eq!(find("", Place::Production, None), [0]);
        assert_eq!(find("", Place::Named("web-01".into()), None), [0]);
        assert!(find("df", Place::Production, None).is_empty());
    }
}
