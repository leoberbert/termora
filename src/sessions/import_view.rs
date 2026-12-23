// SPDX-License-Identifier: GPL-3.0-only

//! What an import found, for the user to choose from before anything is
//! written, and what came of it.

use super::{
    Catalog, Protocol,
    interchange::{ImportPlan, ImportedSession},
    store::{self, ImportSummary},
};
use crate::{
    access::{Kind, access},
    design, fl,
};
use cosmic::{
    Element,
    iced::{Alignment, Length},
    widget,
};
use std::collections::HashSet;

/// Rows drawn at once; the search reaches the others.
const ROWS: usize = 200;

#[derive(Clone, Debug)]
pub enum ImportMessage {
    Filter(String),
    Toggle(usize, bool),
    /// Every session the search shows.
    ToggleShown(bool),
    ShowSkipped(bool),
    Confirm,
    Written(Result<ImportSummary, String>),
    /// Not written: the sessions changed meanwhile, as this shows.
    Changed(Box<Review>),
    /// Goes to the folder that was created.
    Reveal,
    /// The search field took the focus.
    Focus,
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
    filter: String,
    show_skipped: bool,
    pub writing: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub summary: ImportSummary,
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
                    items.push(Item {
                        session,
                        duplicate: false,
                        selected: true,
                    });
                }
                Err(error) => skipped.push(format!("{}: {error}", session.draft.name)),
            }
        }
        Self {
            source,
            origin,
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
            .map(|item| item.session.clone())
            .collect();
        let all = sessions.len() == self.items.len();
        (!sessions.is_empty()).then(|| ImportPlan {
            folders: if all {
                self.folders.clone()
            } else {
                Vec::new()
            },
            sessions,
            skipped: self.skipped.clone(),
        })
    }

    pub fn outcome(&self, summary: ImportSummary) -> Outcome {
        Outcome {
            summary,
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
            control = control.push(widget::text::body(if self.skipped.is_empty() {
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
            control = control.push(
                widget::scrollable(list.padding([0, 14, 0, 0]))
                    .height(Length::Fixed((max_height - around).clamp(60.0, 340.0))),
            );
        }
        control = control.push_maybe(skipped_view(&self.skipped, self.show_skipped));
        if let Some(error) = &self.error {
            control = control.push(
                widget::text::body(error.clone())
                    .class(cosmic::theme::Text::Color(design::warning_text())),
            );
        }
        if !self.items.is_empty() {
            control = control.push(caption(fl!("import-safe")));
        }
        control.into()
    }

    /// The button that writes what was chosen.
    pub fn confirm(&self) -> Element<'_, ImportMessage> {
        let selected = self.selected();
        let label = if self.writing {
            fl!("import-writing")
        } else {
            fl!("import-go", count = selected)
        };
        widget::button::suggested(label)
            .on_press_maybe((selected > 0 && !self.writing).then_some(ImportMessage::Confirm))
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
        let details = [address, folder]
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
    pub fn show_skipped(&mut self, on: bool) {
        self.show_skipped = on;
    }

    pub fn view(&self) -> Element<'_, ImportMessage> {
        let muted = design::secondary_text();
        let mut column = widget::column::with_capacity(6)
            .push(widget::text::body(fl!(
                "import-done-count",
                count = self.summary.imported
            )))
            .push(widget::text::body(fl!(
                "import-done-folder",
                folder = self.summary.folder.as_str()
            )))
            .spacing(10);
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
                widget::icon::from_name(if open {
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
