// SPDX-License-Identifier: GPL-3.0-only

//! What an import found, for the user to choose from before anything is
//! written, and what came of it.

use super::{
    Catalog, Protocol,
    foreign_secrets::Found,
    interchange::{ImportPlan, ImportedSession},
    store::{self, ImportSummary},
};
use crate::{
    access::{Kind, access},
    connections::credentials,
    design, fl,
};
use cosmic::{
    Element,
    iced::{Alignment, Length},
    widget,
};
use secstr::SecUtf8;
use std::{collections::HashSet, sync::Arc};

/// Rows drawn at once; the search reaches the others.
const ROWS: usize = 200;

#[derive(Clone, Debug)]
pub enum ImportMessage {
    Filter(String),
    Toggle(usize, bool),
    /// Every session the search shows.
    ToggleShown(bool),
    ShowSkipped(bool),
    /// Whether the passwords come too.
    Passwords(bool),
    /// What opens them in the program they come from.
    Passphrase(SecUtf8),
    ShowPassphrase,
    Confirm,
    Written(Result<Box<Written>, String>),
    /// The keyring took the first ones; the others and why they are left.
    Kept(usize, Vec<Secret>, Option<String>),
    /// Entries for the Passwords menu: names that exist with another password.
    NamedKept(Result<Vec<String>, String>),
    RetryPasswords,
    /// Not written: the sessions changed meanwhile, as this shows.
    Changed(Box<Review>),
    /// Goes to the folder that was created.
    Reveal,
    /// The search field took the focus.
    Focus,
}

/// A password on its way to the keyring: session id, its name and the secret.
pub type Secret = (String, String, SecUtf8);

/// Sessions that are in the database now.
#[derive(Clone, Debug)]
pub struct Written {
    pub summary: ImportSummary,
    pub secrets: Vec<Secret>,
    /// Entries for the Passwords menu.
    pub named: Vec<(String, SecUtf8)>,
    /// Sessions whose password could not be read where it came from.
    pub unread: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Item {
    session: ImportedSession,
    /// An equal session exists already.
    duplicate: bool,
    selected: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Review {
    /// Program the sessions come from; names the folder.
    pub source: String,
    /// File or folder that was read.
    origin: String,
    items: Vec<Item>,
    folders: Vec<Vec<String>>,
    skipped: Vec<String>,
    /// The closed passwords of a Termora backup.
    backup: Option<Arc<str>>,
    filter: String,
    show_skipped: bool,
    passwords: bool,
    /// Some passwords need the passphrase.
    locked: bool,
    passphrase: SecUtf8,
    passphrase_visible: bool,
    pub writing: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub summary: ImportSummary,
    /// Passwords the keyring has.
    kept: usize,
    /// Passwords it does not have yet; asked for while there is no error.
    secrets: Vec<Secret>,
    error: Option<String>,
    /// Entries for the Passwords menu, and how many of them it has now.
    named: Vec<(String, SecUtf8)>,
    named_kept: Option<usize>,
    named_error: Option<String>,
    /// Those that exist there with another password.
    named_different: Vec<String>,
    unread: Vec<String>,
    duplicates: usize,
    show_skipped: bool,
}

/// Everything about a session that changes what it does. Its folder, notes
/// and marks do not: the same server filed elsewhere is no news.
type Key = (String, Protocol, String, String, String);

fn known(catalog: &Catalog) -> HashSet<Key> {
    catalog
        .sessions
        .iter()
        .map(|s| {
            (
                s.name.clone(),
                s.protocol.clone(),
                s.command.clone(),
                s.working_directory.clone(),
                s.tunnels.clone(),
            )
        })
        .collect()
}

fn key(session: &ImportedSession) -> Key {
    let draft = &session.draft;
    (
        draft.name.clone(),
        draft.protocol.clone(),
        draft.command.clone(),
        draft.working_directory.clone(),
        draft.tunnels.clone(),
    )
}

impl Review {
    /// Checks what was read, as writing it would. Runs off the interface.
    pub fn new(source: String, origin: String, plan: ImportPlan) -> Self {
        let mut skipped = plan.skipped;
        let mut items = Vec::with_capacity(plan.sessions.len());
        for mut session in plan.sessions {
            match store::check_import(&session) {
                Ok(draft) => {
                    session.draft = draft;
                    if !credentials::AVAILABLE {
                        session.secret = None;
                    }
                    items.push(Item {
                        session,
                        duplicate: false,
                        selected: true,
                    });
                }
                Err(error) => skipped.push(format!("{}: {error}", session.draft.name)),
            }
        }
        let backup = plan.backup.filter(|_| credentials::AVAILABLE);
        let locked = backup.is_some()
            || items
                .iter()
                .any(|item| item.session.secret.as_ref().is_some_and(Found::is_locked));
        Self {
            backup,
            source,
            origin,
            passwords: true,
            locked,
            passphrase: SecUtf8::from(""),
            passphrase_visible: false,
            items,
            folders: plan.folders,
            skipped,
            filter: String::new(),
            show_skipped: false,
            writing: false,
            error: None,
        }
    }

    /// Compares with the sessions there are now. New duplicates are left out;
    /// whether there were any among the chosen ones.
    pub fn compare(&mut self, catalog: &Catalog) -> bool {
        let known = known(catalog);
        let mut changed = false;
        for item in &mut self.items {
            let duplicate = known.contains(&key(&item.session));
            if duplicate && !item.duplicate {
                changed |= item.selected;
                item.selected = false;
            }
            item.duplicate = duplicate;
        }
        // What is new comes first.
        self.items.sort_by_key(|item| item.duplicate);
        changed
    }

    fn selected(&self) -> usize {
        self.items.iter().filter(|item| item.selected).count()
    }

    fn duplicates(&self) -> usize {
        self.items.iter().filter(|item| item.duplicate).count()
    }

    fn matches(&self, item: &Item) -> bool {
        let needle = self.filter.trim().to_lowercase();
        needle.is_empty()
            || item.session.draft.name.to_lowercase().contains(&needle)
            || address(&item.session).to_lowercase().contains(&needle)
            || folder_name(&item.session).to_lowercase().contains(&needle)
    }

    pub fn update(&mut self, message: &ImportMessage) {
        if self.writing {
            return;
        }
        match message {
            ImportMessage::Filter(text) => self.filter.clone_from(text),
            ImportMessage::Toggle(index, on) => {
                if let Some(item) = self.items.get_mut(*index) {
                    item.selected = *on;
                }
            }
            ImportMessage::ToggleShown(on) => {
                let shown: Vec<bool> = self.items.iter().map(|item| self.matches(item)).collect();
                for (item, shown) in self.items.iter_mut().zip(shown) {
                    if shown {
                        item.selected = *on;
                    }
                }
            }
            ImportMessage::ShowSkipped(on) => self.show_skipped = *on,
            ImportMessage::Passwords(on) => {
                self.passwords = *on;
                self.error = None;
            }
            ImportMessage::Passphrase(text) => {
                self.passphrase = text.clone();
                self.error = None;
            }
            ImportMessage::ShowPassphrase => self.passphrase_visible = !self.passphrase_visible,
            _ => {}
        }
    }

    /// What was chosen; `None` with nothing to write. Empty folders only come
    /// along with everything else.
    pub fn chosen(&self) -> Option<ImportPlan> {
        let sessions: Vec<_> = self
            .items
            .iter()
            .filter(|item| item.selected)
            .map(|item| ImportedSession {
                secret: item.session.secret.clone().filter(|_| self.passwords),
                ..item.session.clone()
            })
            .collect();
        let all = sessions.len() == self.items.len();
        let backup = self.backup.clone().filter(|_| self.passwords);
        (!sessions.is_empty() || backup.is_some()).then(|| ImportPlan {
            backup,
            folders: if all {
                self.folders.clone()
            } else {
                Vec::new()
            },
            sessions,
            skipped: self.skipped.clone(),
        })
    }

    pub fn passphrase(&self) -> SecUtf8 {
        self.passphrase.clone()
    }

    pub fn wrong_passphrase(&mut self) {
        self.error = Some(if self.backup.is_some() {
            fl!("import-backup-passphrase-wrong")
        } else {
            fl!("import-passphrase-wrong")
        });
    }

    fn has_passwords(&self) -> bool {
        self.backup.is_some()
            || self.items.iter().any(|item| {
                let secret = item.session.secret.as_ref();
                secret.is_some_and(|secret| *secret != Found::Unsupported)
            })
    }

    pub fn outcome(&self, written: Written) -> Outcome {
        Outcome {
            summary: written.summary,
            kept: 0,
            secrets: written.secrets,
            error: None,
            named: written.named,
            named_kept: None,
            named_error: None,
            named_different: Vec::new(),
            unread: written.unread,
            duplicates: self
                .items
                .iter()
                .filter(|item| item.duplicate && !item.selected)
                .count(),
            show_skipped: false,
        }
    }

    pub fn view<'a>(
        &'a self,
        max_height: f32,
        production: impl Fn(&ImportedSession) -> bool,
    ) -> Element<'a, ImportMessage> {
        let muted = design::secondary_text();
        let caption =
            |text: String| widget::text::caption(text).class(cosmic::theme::Text::Color(muted));
        let mut control = widget::column::with_capacity(8).spacing(10).push(
            widget::column::with_capacity(2)
                .push(widget::text::heading(self.source.clone()))
                .push(caption(self.origin.clone())),
        );
        if self.items.is_empty() {
            control = control.push(widget::text::body(if self.backup.is_some() {
                fl!("import-only-passwords")
            } else if self.skipped.is_empty() {
                fl!("import-nothing")
            } else {
                fl!("import-nothing-valid")
            }));
        } else {
            let duplicates = self.duplicates();
            let mut summary = fl!("import-new", count = (self.items.len() - duplicates));
            if duplicates > 0 {
                summary = format!(
                    "{summary}  ·  {}",
                    fl!("import-duplicates", count = duplicates)
                );
            }
            if !self.skipped.is_empty() {
                let skipped = fl!("import-skipped", count = self.skipped.len());
                summary = format!("{summary}  ·  {skipped}");
            }
            control = control.push(widget::text::body(summary));
            if duplicates == self.items.len() {
                control = control.push(widget::text::body(fl!("import-all-known")));
            }
            let mut search = widget::search_input(fl!("sessions-search"), &self.filter)
                .on_input(ImportMessage::Filter)
                .on_focus(ImportMessage::Focus);
            if !self.filter.is_empty() {
                search = search.on_clear(ImportMessage::Filter(String::new()));
            }
            control = control.push(search);

            let shown: Vec<(usize, &Item)> = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, item)| self.matches(item))
                .collect();
            let all = !shown.is_empty() && shown.iter().all(|(_, item)| item.selected);
            control = control.push(
                widget::row::with_capacity(2)
                    .push(access(
                        widget::checkbox(all)
                            .label(fl!("import-select-shown"))
                            .on_toggle(ImportMessage::ToggleShown),
                        Kind::Click,
                    ))
                    .push(widget::Space::new().width(Length::Fill).height(1))
                    .push(caption(fl!("import-selected", count = self.selected())))
                    .align_y(Alignment::Center),
            );
            let mut list = widget::column::with_capacity(shown.len()).spacing(6);
            let more = shown.len().saturating_sub(ROWS);
            for (index, item) in shown.into_iter().take(ROWS) {
                list = list.push(self.row(index, item, production(&item.session)));
            }
            if more > 0 {
                list = list.push(caption(fl!("import-more", count = more)));
            }
            // What else the dialog holds: its buttons must stay in the window.
            let mut around = 400.0;
            if self.show_skipped && !self.skipped.is_empty() {
                around += 120.0;
            }
            if self.error.is_some() {
                around += 60.0;
            }
            if self.has_passwords() {
                around += 34.0;
                if self.locked && self.passwords {
                    around += 68.0;
                }
            }
            control = control.push(
                widget::scrollable(list.padding([0, 14, 0, 0]))
                    .height(Length::Fixed((max_height - around).clamp(60.0, 340.0))),
            );
        }
        control = control.push_maybe(skipped_view(&self.skipped, self.show_skipped));
        if self.has_passwords() {
            control = control.push(access(
                widget::checkbox(self.passwords)
                    .label(fl!("import-passwords"))
                    .on_toggle(ImportMessage::Passwords),
                Kind::Click,
            ));
            if self.locked && self.passwords {
                control = control.push(
                    widget::column::with_capacity(2)
                        .push(widget::text::caption(if self.backup.is_some() {
                            fl!("data-export-passphrase")
                        } else {
                            fl!("import-passphrase", source = self.source.as_str())
                        }))
                        .push(
                            widget::secure_input(
                                "",
                                self.passphrase.unsecure(),
                                Some(ImportMessage::ShowPassphrase),
                                !self.passphrase_visible,
                            )
                            .on_input(|text| ImportMessage::Passphrase(text.into()))
                            .on_focus(ImportMessage::Focus),
                        )
                        .spacing(4),
                );
            }
        }
        if let Some(error) = &self.error {
            control = control.push(
                widget::text::body(error.clone())
                    .class(cosmic::theme::Text::Color(design::warning_text())),
            );
        }
        if !self.items.is_empty() {
            control = control.push(caption(if self.has_passwords() {
                fl!("import-safe-passwords")
            } else {
                fl!("import-safe")
            }));
        }
        control.into()
    }

    /// The button that writes what was chosen.
    pub fn confirm(&self) -> Element<'_, ImportMessage> {
        let selected = self.selected();
        let ready = self.chosen().is_some();
        let label = if self.writing {
            fl!("import-writing")
        } else if selected == 0 && ready {
            fl!("import-go-passwords")
        } else {
            fl!("import-go", count = selected)
        };
        widget::button::suggested(label)
            .on_press_maybe((ready && !self.writing).then_some(ImportMessage::Confirm))
            .into()
    }

    fn row<'a>(
        &self,
        index: usize,
        item: &'a Item,
        production: bool,
    ) -> Element<'a, ImportMessage> {
        let muted = design::secondary_text();
        let badge = |text: String| {
            widget::container(widget::text::caption_heading(text).size(10))
                .padding([0, 5])
                .class(cosmic::theme::Container::custom(design::badge_style))
        };
        let folder = folder_name(&item.session);
        // An OpenSSH alias is its own address: where it leads says more.
        let address = Some(address(&item.session))
            .filter(|address| *address != item.session.draft.name)
            .unwrap_or_else(|| item.session.draft.description.clone());
        // Whether the keyring has one is only known after asking it.
        let password = match &item.session.secret {
            Some(Found::Encrypted(_) | Found::Plain(_)) => fl!("import-with-password"),
            Some(Found::Unsupported) => fl!("import-password-unsupported"),
            _ => String::new(),
        };
        let details = [address, folder, password]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        let mut row = widget::row::with_capacity(4)
            .push(
                widget::column::with_capacity(2)
                    .push(access(
                        widget::checkbox(item.selected)
                            .label(item.session.draft.name.as_str())
                            .on_toggle(move |on| ImportMessage::Toggle(index, on)),
                        Kind::Click,
                    ))
                    .push(
                        widget::container(
                            widget::text::caption(details)
                                .class(cosmic::theme::Text::Color(muted))
                                .wrapping(cosmic::iced::widget::text::Wrapping::None),
                        )
                        .padding([0, 0, 0, 28])
                        .clip(true),
                    )
                    .width(Length::Fill),
            )
            .spacing(6)
            .align_y(Alignment::Center);
        if production {
            row = row.push(badge(fl!("sessions-production-badge")));
        }
        if item.duplicate {
            row = row.push(
                widget::text::caption(fl!("import-exists"))
                    .class(cosmic::theme::Text::Color(muted)),
            );
        }
        row.into()
    }
}

impl Outcome {
    /// Not only passwords came.
    pub fn has_sessions(&self) -> bool {
        !self.summary.folder_id.is_empty()
    }

    pub fn show_skipped(&mut self, on: bool) {
        self.show_skipped = on;
    }

    /// Passwords to hand to the keyring, again or for the first time.
    pub fn take_secrets(&mut self) -> Vec<Secret> {
        self.error = None;
        self.secrets.clone()
    }

    /// Entries to hand to the Passwords menu, unless it has them.
    pub fn take_named(&mut self) -> Vec<(String, SecUtf8)> {
        self.named_error = None;
        self.named.clone()
    }

    pub fn named_kept(&mut self, result: Result<Vec<String>, String>) {
        match result {
            Ok(different) => {
                self.named_kept = Some(self.named.len() - different.len());
                self.named_different = different;
                self.named.clear();
            }
            Err(error) => self.named_error = Some(error),
        }
    }

    pub fn kept(&mut self, count: usize, left: Vec<Secret>, error: Option<String>) {
        self.kept += count;
        self.secrets = left;
        self.error = error;
    }

    fn passwords_view(&self) -> Option<Element<'_, ImportMessage>> {
        /// Names shown before the rest is only counted.
        const NAMES: usize = 5;
        let mut column = widget::column::with_capacity(8).spacing(10);
        if self.kept == 0
            && self.secrets.is_empty()
            && self.unread.is_empty()
            && self.named.is_empty()
            && self.named_kept.is_none()
        {
            return None;
        }
        if self.kept > 0 {
            column = column.push(widget::text::body(fl!(
                "import-passwords-kept",
                count = self.kept
            )));
        }
        let warning = |text| {
            widget::text::body(text).class(cosmic::theme::Text::Color(design::warning_text()))
        };
        if let Some(count) = self.named_kept.filter(|count| *count > 0) {
            column = column.push(widget::text::body(fl!("import-named-kept", count = count)));
        }
        if !self.named_different.is_empty() {
            column = column.push(warning(fl!(
                "import-named-different",
                names = self.named_different.join(", ")
            )));
        }
        match self.error.as_ref().or(self.named_error.as_ref()) {
            Some(error) => {
                let mut left = 0;
                if self.error.is_some() {
                    left += self.secrets.len();
                }
                if self.named_error.is_some() {
                    left += self.named.len();
                }
                column = column
                    .push(warning(format!(
                        "{} {error}",
                        fl!("import-passwords-left", count = left)
                    )))
                    .push(
                        widget::button::standard(fl!("keyring-retry"))
                            .on_press(ImportMessage::RetryPasswords),
                    );
            }
            None if !self.secrets.is_empty() || !self.named.is_empty() => {
                column = column.push(widget::text::body(fl!("import-passwords-keeping")));
            }
            None => {}
        }
        if !self.unread.is_empty() {
            let mut names = self.unread[..self.unread.len().min(NAMES)].join(", ");
            if self.unread.len() > NAMES {
                names.push_str(&format!(" +{}", self.unread.len() - NAMES));
            }
            column = column.push(warning(fl!("import-passwords-unread", names = names)));
        }
        Some(column.into())
    }

    pub fn view(&self) -> Element<'_, ImportMessage> {
        let muted = design::secondary_text();
        let mut column = widget::column::with_capacity(6).spacing(10);
        if self.has_sessions() {
            column = column
                .push(widget::text::body(fl!(
                    "import-done-count",
                    count = self.summary.imported
                )))
                .push(widget::text::body(fl!(
                    "import-done-folder",
                    folder = self.summary.folder.as_str()
                )));
        } else if self.named.is_empty() && self.named_kept.is_none() {
            column = column.push(widget::text::body(fl!("import-named-none")));
        }
        column = column.push_maybe(self.passwords_view());
        if self.duplicates > 0 {
            column = column.push(widget::text::body(fl!(
                "import-done-duplicates",
                count = self.duplicates
            )));
        }
        column
            .push_maybe(skipped_view(&self.summary.skipped, self.show_skipped))
            .push(
                widget::text::caption(fl!("import-done-safe"))
                    .class(cosmic::theme::Text::Color(muted)),
            )
            .into()
    }
}

/// Every entry left out, with its reason, behind a line that opens the list.
fn skipped_view(skipped: &[String], open: bool) -> Option<Element<'_, ImportMessage>> {
    if skipped.is_empty() {
        return None;
    }
    let title = widget::button::custom(
        widget::row::with_capacity(2)
            .push(
                crate::icon_cache::from_name(if open {
                    "pan-down-symbolic"
                } else {
                    "pan-end-symbolic"
                })
                .size(16),
            )
            .push(widget::text::body(fl!(
                "import-skipped-title",
                count = skipped.len()
            )))
            .spacing(6)
            .align_y(Alignment::Center),
    )
    .on_press(ImportMessage::ShowSkipped(!open))
    .padding([4, 6])
    .class(design::list_row(false));
    let mut column = widget::column::with_capacity(2).push(title).spacing(4);
    if open {
        let mut list = widget::column::with_capacity(skipped.len()).spacing(4);
        for reason in skipped {
            list = list.push(widget::text::caption(reason.as_str()));
        }
        column = column.push(
            widget::container(widget::scrollable(
                list.padding([0, 14, 0, 28]).width(Length::Fill),
            ))
            .max_height(110.0),
        );
    }
    Some(column.into())
}

fn address(session: &ImportedSession) -> String {
    match &session.draft.protocol {
        Protocol::Ssh(target) => target.display(),
        Protocol::Local if session.draft.command.is_empty() => fl!("editor-protocol-local"),
        Protocol::Local => session.draft.command.clone(),
    }
}

fn folder_name(session: &ImportedSession) -> String {
    session.folder.join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::ssh::SshTarget;
    use crate::sessions::{Session, SessionDraft};

    fn found(name: &str, host: &str) -> ImportedSession {
        ImportedSession {
            folder: vec!["Web".into()],
            draft: SessionDraft {
                name: name.into(),
                protocol: Protocol::Ssh(SshTarget {
                    host: host.into(),
                    ..SshTarget::default()
                }),
                ..SessionDraft::default()
            },
            secret: None,
        }
    }

    fn having(name: &str, host: &str) -> Catalog {
        let draft = found(name, host).draft;
        Catalog {
            sessions: vec![Session {
                id: "1".into(),
                folder_id: None,
                name: draft.name,
                description: "noted by hand".into(),
                favorite: true,
                command: String::new(),
                working_directory: String::new(),
                tags: Vec::new(),
                last_opened_at: None,
                protocol: draft.protocol,
                credential: true,
                tunnels: String::new(),
            }],
            ..Catalog::default()
        }
    }

    fn review(sessions: Vec<ImportedSession>) -> Review {
        let plan = ImportPlan {
            folders: vec![vec!["Empty".into()]],
            sessions,
            skipped: vec!["old: unsupported".into()],
            backup: None,
        };
        Review::new("X".into(), "file".into(), plan)
    }

    #[test]
    fn only_equal_sessions_are_duplicates_and_start_unselected() {
        let mut r = review(vec![
            found("web", "10.0.0.1"),
            found("web", "10.0.0.2"),
            found("other", "10.0.0.1"),
            found("bad", "-oProxyCommand=x"),
        ]);
        assert_eq!(r.items.len(), 3, "invalid ones cannot be chosen");
        assert_eq!(r.skipped.len(), 2);
        r.compare(&having("web", "10.0.0.1"));
        let selected: Vec<bool> = r.items.iter().map(|i| i.selected).collect();
        assert_eq!(selected, [true, true, false], "new ones first");
        // Without everything, empty folders stay behind.
        assert!(r.chosen().unwrap().folders.is_empty());
        // The user may want it twice.
        r.update(&ImportMessage::Toggle(2, true));
        assert!(!r.compare(&having("web", "10.0.0.1")));
        let all = r.chosen().unwrap();
        assert_eq!((all.sessions.len(), all.folders.len()), (3, 1));
    }

    #[test]
    fn passwords_come_along_only_when_asked_for() {
        let mut with = found("web", "10.0.0.1");
        with.secret = Some(Found::Plain("hunter2".into()));
        let mut r = review(vec![with, found("db", "b")]);
        assert!(r.has_passwords() && !format!("{r:?}").contains("hunter2"));
        let secrets = |r: &Review| -> Vec<bool> {
            let sessions = r.chosen().unwrap().sessions;
            sessions.iter().map(|s| s.secret.is_some()).collect()
        };
        assert_eq!(secrets(&r), [true, false]);
        r.update(&ImportMessage::Passwords(false));
        assert_eq!(secrets(&r), [false, false]);
        // The password is no part of what makes a session known.
        assert!(r.compare(&having("web", "10.0.0.1")));
    }

    #[test]
    #[cfg(feature = "password_manager")]
    fn a_backup_of_known_sessions_still_brings_the_menu_passwords() {
        let plan = ImportPlan {
            sessions: vec![found("web", "10.0.0.1")],
            backup: Some("closed".into()),
            ..ImportPlan::default()
        };
        let mut r = Review::new("X".into(), "file".into(), plan);
        r.compare(&having("web", "10.0.0.1"));
        let chosen = r.chosen().unwrap();
        assert!(chosen.sessions.is_empty() && chosen.backup.is_some());
        r.update(&ImportMessage::Passwords(false));
        assert!(r.chosen().is_none());

        let mut outcome = r.outcome(Written {
            summary: ImportSummary::default(),
            secrets: Vec::new(),
            named: vec![("a".into(), "1".into()), ("b".into(), "2".into())],
            unread: Vec::new(),
        });
        outcome.named_kept(Err("locked".into()));
        assert_eq!(outcome.take_named().len(), 2, "to try again");
        outcome.named_kept(Ok(vec!["b".into()]));
        assert_eq!(outcome.named_kept, Some(1));
        assert!(outcome.take_named().is_empty());
    }

    #[test]
    fn a_session_created_meanwhile_needs_another_look() {
        let mut r = review(vec![found("web", "10.0.0.1")]);
        assert!(!r.compare(&Catalog::default()));
        assert!(r.compare(&having("web", "10.0.0.1")));
        assert!(r.chosen().is_none(), "nothing left to import");
    }

    #[test]
    fn selecting_what_the_search_shows_leaves_the_rest() {
        let mut r = review(vec![found("web", "a"), found("db", "b")]);
        r.update(&ImportMessage::Filter("db".into()));
        r.update(&ImportMessage::ToggleShown(false));
        let names: Vec<_> = r.chosen().unwrap().sessions;
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].draft.name, "web");
    }
}
