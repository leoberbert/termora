// SPDX-License-Identifier: GPL-3.0-only

//! The command composer: sends one line to several connected SSH terminals,
//! or to one terminal picked explicitly (which may be local).
//!
//! A destination is a connection *attempt* ([`crate::connections::Connection`]
//! id), not a saved session or a tab: two tabs of the same session are two
//! destinations, and a reconnected tab is a new one that must be selected
//! again. Nothing is persisted: selection, draft and the list of sent commands
//! live in memory only, and commands are never logged. The library of saved
//! commands ([`crate::commands`]) only fills the draft.

use crate::{
    commands::{Problem, check},
    connections::State,
    design, fl,
    sessions::{panel::View, sftp_view::FilesTab},
    tree_view::with_menu,
};
use cosmic::{
    Apply, Element,
    iced::{
        Alignment, Color, Length,
        keyboard::{Key, key::Named},
        widget::text::Wrapping,
        window,
    },
    widget::{
        self,
        text_editor::{Action, Binding, Content, KeyPress, TextEditor},
    },
};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::LazyLock,
};

/// Sent commands kept in memory.
const HISTORY_LIMIT: usize = 100;

/// An open terminal. The sidebar lists only the SSH ones.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    /// Connection attempt id, or the id given to a local terminal; both come
    /// from one counter.
    pub id: u64,
    /// Session name, numbered when several terminals share it.
    pub label: String,
    /// Address and position of the tab, for the tooltip.
    pub details: String,
    pub production: bool,
    pub state: State,
}

impl Target {
    pub fn connected(&self) -> bool {
        self.state == State::Connected
    }
}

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

struct Review {
    command: String,
    targets: Vec<Target>,
}

/// Where a prepared command goes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Destination {
    /// This terminal, whatever tab is active later.
    Terminal(Target),
    /// The terminals selected in the sidebar.
    Selection,
    /// Whatever the composer is addressed to now.
    Current,
}

struct Record {
    time: String,
    command: String,
    results: Vec<(Target, Outcome)>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tab {
    #[default]
    Compose,
    History,
    /// Details of a saved command, drawn by the application.
    Commands,
}

#[derive(Clone, Debug)]
pub enum Message {
    Toggle(u64),
    SelectOthers,
    Clear,
    /// Bring a terminal to the front.
    Locate(u64),
    Surface(cosmic::surface::Action<Message>),
    Filter(String),
    FieldFocus,
    Edit(Action),
    Submit,
    Confirm,
    CancelReview,
    /// Leave the single terminal and use the sidebar selection again.
    UseSelection,
    /// Show the panel (status bar, sidebar).
    Open,
    Hide,
    ToggleMaximize,
    ShowTab(Tab),
    /// Switch the bottom panel to the file manager.
    ShowFiles(FilesTab),
    /// Copies a sent command back to the composer; does not send it.
    Reuse(usize),
    ClearHistory,
}

#[derive(Default)]
pub struct Broadcast {
    /// The composer is shown in the bottom panel.
    pub open: bool,
    pub maximized: bool,
    tab: Tab,
    /// Selected connection ids and their names.
    selected: BTreeMap<u64, String>,
    filter: String,
    /// The only destination, while the composer is addressed to one terminal.
    /// It never follows the active tab.
    single: Option<Target>,
    draft: Content<cosmic::Renderer>,
    /// A prepared command waiting for the user to give up the current draft.
    replacement: Option<(String, Destination)>,
    review: Option<Review>,
    /// Something changed the destinations without the user asking.
    notice: Option<String>,
    /// Destinations were lost while a command was written, or replaced a
    /// single terminal: the next request shows them, production or not.
    changed: bool,
    history: VecDeque<Record>,
}

/// A command ready to be written, with the destinations it was reviewed for.
pub struct Send {
    pub command: String,
    pub targets: Vec<Target>,
}

impl Send {
    /// The bytes typed into each terminal: the line and Enter, in one write.
    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.command.len() + 1);
        bytes.extend_from_slice(self.command.as_bytes());
        bytes.push(b'\r');
        bytes
    }
}

impl Broadcast {
    pub fn composer_id() -> widget::Id {
        static ID: LazyLock<widget::Id> = LazyLock::new(widget::Id::unique);
        ID.clone()
    }

    /// Whether a dialog is open.
    pub fn reviewing(&self) -> bool {
        self.review.is_some() || self.replacement.is_some()
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    /// Whether some terminal is a destination, so its state must be followed.
    pub fn has_destinations(&self) -> bool {
        self.single.is_some() || !self.selected.is_empty()
    }

    /// Fills the composer without sending. A different draft is replaced only
    /// after the user agrees.
    pub fn prepare(&mut self, command: String, destination: Destination) {
        if self.reviewing() {
            return;
        }
        self.tab = Tab::Compose;
        let draft = self.command();
        if draft.is_empty() || draft == command {
            self.load(command, destination);
        } else {
            self.replacement = Some((command, destination));
        }
    }

    fn load(&mut self, command: String, destination: Destination) {
        self.draft = Content::with_text(&command);
        self.notice = None;
        match destination {
            Destination::Terminal(target) => self.single = Some(target),
            Destination::Selection => self.leave_single(),
            Destination::Current => {}
        }
    }

    pub fn use_selection(&mut self) {
        self.notice = None;
        self.leave_single();
    }

    /// Going from one terminal to the selection widens the destinations, so
    /// the next send shows them, production or not.
    fn leave_single(&mut self) {
        self.changed |= self.single.take().is_some();
    }

    pub fn selected(&self) -> usize {
        self.selected.len()
    }

    pub fn is_selected(&self, id: u64) -> bool {
        self.selected.contains_key(&id)
    }

    /// Adds or removes one destination; only connected terminals can be added.
    pub fn toggle(&mut self, id: u64, targets: &[Target]) {
        self.notice = None;
        if self.selected.remove(&id).is_none()
            && let Some(target) = targets.iter().find(|t| t.id == id && t.connected())
        {
            self.selected.insert(id, target.label.clone());
        }
    }

    /// Adds every connected terminal not marked as production. Production is
    /// only ever selected one by one.
    pub fn select_others(&mut self, targets: &[Target]) {
        self.notice = None;
        for target in targets.iter().filter(|t| t.connected() && !t.production) {
            self.selected.insert(target.id, target.label.clone());
        }
    }

    pub fn clear(&mut self) {
        self.notice = None;
        self.selected.clear();
        self.changed = false;
    }

    /// Drops destinations whose connection ended or was replaced, and with
    /// them a confirmation that listed them.
    pub fn retain_connected(&mut self, connected: impl Fn(u64) -> bool) {
        let mut gone = Vec::new();
        self.selected.retain(|id, name| {
            let keep = connected(*id);
            if !keep {
                gone.push(std::mem::take(name));
            }
            keep
        });
        if let Some(single) = &self.single {
            // The lost terminal stays as the destination, which blocks the
            // send: nothing may silently go to the selection instead.
            let alive = connected(single.id);
            if !alive && self.review.take().is_some() {
                self.notice = Some(fl!(
                    "broadcast-review-cancelled",
                    names = single.label.as_str()
                ));
            }
            self.changed |= !gone.is_empty() && !self.draft.is_empty();
        } else if !gone.is_empty() {
            let names = gone.join(", ");
            self.changed |= !self.draft.is_empty() || self.review.is_some();
            self.notice = Some(if self.review.take().is_some() {
                fl!("broadcast-review-cancelled", names = names)
            } else {
                fl!("broadcast-removed", names = names)
            });
        }
    }

    fn command(&self) -> String {
        self.draft.text()
    }

    fn selection(&self, targets: &[Target]) -> Vec<Target> {
        targets
            .iter()
            .filter(|t| {
                t.connected()
                    && match &self.single {
                        Some(single) => single.id == t.id,
                        None => self.is_selected(t.id),
                    }
            })
            .cloned()
            .collect()
    }

    /// Asks to send the draft. With a production destination, or after some
    /// were lost, this only opens the confirmation; otherwise it returns what
    /// to write.
    pub fn submit(&mut self, targets: &[Target]) -> Option<Send> {
        if self.reviewing() {
            return None;
        }
        let command = self.command();
        let targets = self.selection(targets);
        if targets.is_empty() || check(&command).is_some() {
            return None;
        }
        self.notice = None;
        if self.needs_review() || targets.iter().any(|t| t.production) {
            self.review = Some(Review { command, targets });
            return None;
        }
        Some(Send { command, targets })
    }

    /// The selection is not what the user last reviewed or built.
    fn needs_review(&self) -> bool {
        self.changed && self.single.is_none()
    }

    /// The user confirmed. Sends exactly what was reviewed, or nothing when a
    /// destination is not what the dialog showed any more.
    pub fn confirm(&mut self, targets: &[Target]) -> Option<Send> {
        if let Some((command, destination)) = self.replacement.take() {
            self.load(command, destination);
            return None;
        }
        let review = self.review.take()?;
        if self.selection(targets) != review.targets {
            self.changed |= self.single.is_none();
            self.notice = Some(fl!("broadcast-review-changed"));
            return None;
        }
        self.changed &= self.single.is_some();
        Some(Send {
            command: review.command,
            targets: review.targets,
        })
    }

    pub fn cancel_review(&mut self) -> bool {
        self.replacement.take().is_some() || self.review.take().is_some()
    }

    pub fn edit(&mut self, action: Action) {
        self.draft.perform(action);
    }

    pub fn set_filter(&mut self, filter: String) {
        self.filter = filter;
    }

    pub fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    /// Writes to each destination once and records the result. The draft is
    /// cleared so a second Ctrl+Enter cannot repeat the command.
    pub fn deliver(&mut self, send: Send, time: String, mut write: impl FnMut(&Target) -> Outcome) {
        let results = send
            .targets
            .into_iter()
            .map(|target| {
                let outcome = write(&target);
                (target, outcome)
            })
            .collect();
        self.history.push_front(Record {
            time,
            command: send.command,
            results,
        });
        self.history.truncate(HISTORY_LIMIT);
        self.draft = Content::new();
        self.changed &= self.single.is_some();
    }

    pub fn reuse(&mut self, index: usize) {
        if let Some(record) = self.history.get(index) {
            self.prepare(record.command.clone(), Destination::Current);
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Sidebar: which terminals receive the command.
    pub fn sidebar<'a>(
        &'a self,
        targets: &[Target],
        width: f32,
        window_id: Option<window::Id>,
    ) -> Element<'a, Message> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let connected = targets.iter().filter(|t| t.connected()).count();
        let header = widget::row::with_capacity(2)
            .push(widget::text::heading(View::Broadcast.title()).width(Length::Fill))
            .align_y(Alignment::Center)
            .height(Length::Fixed(32.0));
        let mut column = widget::column::with_capacity(6)
            .push(header)
            .spacing(spacing.space_xs);
        if targets.is_empty() {
            return column
                .push(empty(
                    fl!("broadcast-empty-title"),
                    fl!("broadcast-empty-body"),
                ))
                .into();
        }
        column = column.push(muted(format!(
            "{} · {}",
            fl!("broadcast-connected", count = connected),
            fl!("broadcast-selected", count = self.selected.len())
        )));
        let mut search = widget::search_input(fl!("broadcast-search"), &self.filter)
            .on_input(Message::Filter)
            .on_focus(Message::FieldFocus);
        if !self.filter.is_empty() {
            search = search.on_clear(Message::Filter(String::new()));
        }
        column = column.push(search);

        let needle = self.filter.trim().to_lowercase();
        let shown = |t: &&Target| needle.is_empty() || t.label.to_lowercase().contains(&needle);
        // Checkbox, badge, paddings and scrollbar take about 100 px.
        let fit = (((width - 110.0) / 7.6).floor() as usize).max(6);
        let mut list = widget::column::with_capacity(targets.len() + 2).spacing(2);
        let (ready, unavailable): (Vec<_>, Vec<_>) =
            targets.iter().filter(shown).partition(|t| t.connected());
        if ready.is_empty() && unavailable.is_empty() {
            list = list.push(muted(fl!("broadcast-no-match")));
        }
        if !ready.is_empty() {
            list = list.push(section(fl!("broadcast-section-connected")));
        }
        for target in ready {
            list = list.push(self.target_row(target, fit, window_id));
        }
        if !unavailable.is_empty() {
            list = list
                .push(widget::Space::new().height(8).width(1))
                .push(section(fl!("broadcast-section-unavailable")));
        }
        for target in unavailable {
            list = list.push(self.target_row(target, fit, window_id));
        }
        column = column.push(
            widget::scrollable(list.padding([0, 10, 0, 0]))
                .height(Length::Fill)
                .width(Length::Fill),
        );

        let others = targets
            .iter()
            .any(|t| t.connected() && !t.production && !self.is_selected(t.id));
        let mut select = widget::button::text(if width < 230.0 {
            fl!("broadcast-select-others-short")
        } else {
            fl!("broadcast-select-others")
        })
        .padding([4, 0]);
        if others {
            select = select.on_press(Message::SelectOthers);
        }
        let mut clear = widget::button::text(fl!("broadcast-clear")).padding([4, 0]);
        if !self.selected.is_empty() {
            clear = clear.on_press(Message::Clear);
        }
        column
            .push(
                widget::container(
                    widget::row::with_capacity(3)
                        .push(widget::tooltip(
                            select,
                            widget::text::caption(fl!("broadcast-select-others-tooltip")),
                            widget::tooltip::Position::Top,
                        ))
                        .push(widget::Space::new().width(Length::Fill).height(1))
                        .push(clear),
                )
                .padding([4, 0, 8, 0]),
            )
            .into()
    }

    fn target_row<'a>(
        &self,
        target: &Target,
        fit: usize,
        window_id: Option<window::Id>,
    ) -> Element<'a, Message> {
        let selected = self.is_selected(target.id);
        let label =
            design::truncate_middle(&target.label, fit).unwrap_or_else(|| target.label.clone());
        let mut name = widget::text::body(label).wrapping(Wrapping::None);
        if !target.connected() {
            name = name.class(cosmic::theme::Text::Color(design::secondary_text()));
        }
        // The whole row toggles; the box only shows the state.
        let mut row = widget::row::with_capacity(3)
            .push(
                widget::icon::from_name(if selected {
                    "checkbox-checked-symbolic"
                } else {
                    "checkbox-symbolic"
                })
                .size(16)
                .icon()
                .opacity(if target.connected() { 1.0 } else { 0.4 }),
            )
            .push(widget::container(name).width(Length::Fill).clip(true))
            .spacing(8)
            .align_y(Alignment::Center);
        if target.production {
            row = row.push(badge());
        }
        let mut button = widget::button::custom(row)
            .padding([4, 8])
            .width(Length::Fill)
            .class(design::list_row(selected));
        if target.connected() {
            button = button.on_press(Message::Toggle(target.id));
        }
        let state = match target.state {
            State::Connected => fl!("status-connected"),
            State::Connecting => fl!("status-connecting"),
            State::Unverified => fl!("status-unverified"),
            State::Failed => fl!("status-failed"),
            State::Lost => fl!("status-lost"),
            State::Closed | State::Killed | State::Cancelled => fl!("status-closed"),
        };
        let mut tooltip = format!("{} · {state}\n{}", target.label, target.details);
        if target.production {
            tooltip = format!("{tooltip}\n{}", fl!("broadcast-production-tag"));
        }
        let row = widget::tooltip(
            button,
            widget::text::caption(tooltip),
            widget::tooltip::Position::Right,
        );
        with_menu(
            row.into(),
            vec![Some((
                "edit-find-symbolic",
                fl!("broadcast-locate"),
                Message::Locate(target.id),
            ))],
            window_id,
            Message::Surface,
        )
    }

    /// Tabs and window actions of the bottom panel. `files` is the number of
    /// pending transfers when the file manager shares the panel.
    pub fn header(&self, files: Option<usize>, width: f32) -> Element<'_, Message> {
        let wide = width >= 640.0;
        let tab = |label: String, active: bool, message: Message| -> Element<'_, Message> {
            let text = widget::text::body(label);
            widget::button::custom(if active {
                text.font(cosmic::font::semibold())
            } else {
                text
            })
            .on_press(message)
            .class(design::list_row(active))
            .padding([4, 10])
            .into()
        };
        let mut header = widget::row::with_capacity(8)
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(pending) = files {
            header = header.push(tab(
                fl!("files-title"),
                false,
                Message::ShowFiles(FilesTab::Files),
            ));
            if wide || pending > 0 {
                let label = match (wide, pending) {
                    (true, 0) => fl!("sftp-transfers"),
                    (true, n) => format!("{} ({n})", fl!("sftp-transfers")),
                    (false, n) => format!("⇅ {n}"),
                };
                header = header.push(tab(label, false, Message::ShowFiles(FilesTab::Transfers)));
            }
        }
        header = header
            .push(tab(
                fl!("commands-title"),
                self.tab == Tab::Commands,
                Message::ShowTab(Tab::Commands),
            ))
            .push(tab(
                if self.single.is_some() {
                    fl!("composer-tab")
                } else {
                    fl!("broadcast-title")
                },
                self.tab == Tab::Compose,
                Message::ShowTab(Tab::Compose),
            ));
        // Five tabs do not fit as text in a narrow panel.
        header = header
            .push(if files.is_some() && !wide && self.tab != Tab::History {
                icon_button(
                    View::History.icon(),
                    fl!("broadcast-history"),
                    Message::ShowTab(Tab::History),
                )
            } else {
                tab(
                    if wide {
                        fl!("broadcast-history")
                    } else {
                        fl!("broadcast-history-short")
                    },
                    self.tab == Tab::History,
                    Message::ShowTab(Tab::History),
                )
            })
            .push(widget::Space::new().width(Length::Fill).height(1))
            .push(icon_button(
                if self.maximized {
                    "view-restore-symbolic"
                } else {
                    "view-fullscreen-symbolic"
                },
                if self.maximized {
                    fl!("files-restore")
                } else {
                    fl!("files-maximize")
                },
                Message::ToggleMaximize,
            ))
            .push(icon_button(
                "go-down-symbolic",
                fl!("broadcast-hide"),
                Message::Hide,
            ));
        header.into()
    }

    /// Bottom panel content for the composer and the sent commands.
    /// `targets` are all open terminals, local ones included.
    pub fn body<'a>(&'a self, targets: &[Target], width: f32, height: f32) -> Element<'a, Message> {
        match self.tab {
            Tab::Compose | Tab::Commands => self.composer(targets, width, height),
            Tab::History => self.history_view(),
        }
    }

    fn composer<'a>(&'a self, targets: &[Target], width: f32, height: f32) -> Element<'a, Message> {
        let selection = self.selection(targets);
        let production = selection.iter().filter(|t| t.production).count();
        let command = self.command();
        let problem = check(&command);

        // Who receives it.
        let mut to = widget::row::with_capacity(4)
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(single) = &self.single {
            // Its own live state, not the one it had when it was picked.
            let live = selection.first();
            to = to.push(widget::text::caption_heading(fl!("composer-single")));
            if live.unwrap_or(single).production {
                to = to.push(badge());
            }
            let target = live.unwrap_or(single);
            if live.is_some() {
                to = to.push(widget::text::caption_heading(target.label.clone()));
            }
            to = to
                .push(
                    widget::container(if live.is_some() {
                        widget::text::caption(target.details.clone())
                            .wrapping(Wrapping::None)
                            .class(cosmic::theme::Text::Color(design::secondary_text()))
                    } else {
                        widget::text::caption(fl!(
                            "composer-single-unavailable",
                            name = single.label.as_str()
                        ))
                        .wrapping(Wrapping::None)
                        .class(cosmic::theme::Text::Color(design::warning_text()))
                    })
                    .width(Length::Fill)
                    .clip(true),
                )
                .push(widget::tooltip(
                    widget::button::text(fl!("composer-use-broadcast"))
                        .on_press(Message::UseSelection)
                        .padding([0, 4]),
                    widget::text::caption(fl!("composer-use-broadcast-tooltip")),
                    widget::tooltip::Position::Top,
                ));
        } else if selection.is_empty() {
            to = to.push(muted(fl!("broadcast-no-targets")));
        } else {
            to = to.push(widget::text::caption_heading(fl!(
                "broadcast-targets",
                count = selection.len()
            )));
            if production > 0 {
                to = to.push(
                    widget::container(
                        widget::text::caption_heading(fl!(
                            "broadcast-production-count",
                            count = production
                        ))
                        .size(10),
                    )
                    .padding([0, 5])
                    .class(cosmic::theme::Container::custom(design::badge_style)),
                );
            }
            let names: Vec<&str> = selection.iter().map(|t| t.label.as_str()).collect();
            let names = names.join(", ");
            to = to.push(widget::tooltip(
                widget::container(
                    widget::text::caption(names.clone())
                        .wrapping(Wrapping::None)
                        .class(cosmic::theme::Text::Color(design::secondary_text())),
                )
                .max_width((width - 260.0).max(80.0))
                .clip(true),
                widget::text::caption(names),
                widget::tooltip::Position::Top,
            ));
        }

        // One line normally; a pasted block shows enough to be recognised.
        let lines = self.draft.line_count().clamp(1, 3) as f32;
        // libcosmic's context menu wrapper panics on its first layout inside a
        // panel that appears later, so the plain editor is used.
        let mut editor = TextEditor::new(&self.draft)
            .context_menu(false)
            .style(design::command_field_style)
            .id(Self::composer_id())
            .placeholder(fl!("broadcast-placeholder"))
            .font(cosmic::font::mono())
            .size(14)
            .padding([7, 10])
            .height(Length::Fixed(lines * 20.0 + 16.0))
            .key_binding(key_binding);
        if !self.reviewing() {
            editor = editor.on_action(Message::Edit);
        }

        let hint: Element<'a, Message> = match problem {
            Some(Problem::Empty) | None => {
                if let Some(notice) = &self.notice {
                    colored(notice.clone(), design::warning_text())
                } else {
                    muted(if height >= 200.0 {
                        format!(
                            "{} · {}",
                            fl!("broadcast-hint"),
                            if self.single.is_some() {
                                fl!("composer-context")
                            } else {
                                fl!("broadcast-context")
                            }
                        )
                    } else {
                        fl!("broadcast-context-short")
                    })
                }
            }
            Some(problem) => colored(problem.message(), design::error_text()),
        };
        let mut send = widget::button::suggested(if self.single.is_some() {
            fl!("composer-send")
        } else if selection.is_empty() {
            fl!("broadcast-send-none")
        } else if self.needs_review() {
            fl!("broadcast-review")
        } else {
            fl!("broadcast-send", count = selection.len())
        });
        if problem.is_none() && !selection.is_empty() && !self.reviewing() {
            send = send.on_press(Message::Submit);
        }
        let mut column = widget::column::with_capacity(4)
            .push(to)
            .push(editor)
            .push(
                widget::row::with_capacity(2)
                    .push(widget::container(hint).width(Length::Fill))
                    .push(send)
                    .spacing(8)
                    .align_y(Alignment::Center),
            )
            .spacing(6);
        if let Some(last) = self.history.front() {
            // A short panel keeps one line; the history has the details.
            let mut summary = widget::column::with_capacity(3).spacing(4);
            if height >= 200.0 {
                summary = summary
                    .push(section(fl!("broadcast-last")))
                    .push(record_line(last))
                    .push(results(last));
            } else {
                summary = summary.push(record_line(last));
            }
            column = column.push(summary);
        }
        widget::scrollable(column.padding([0, 10, 0, 0]))
            .height(Length::Fill)
            .into()
    }

    fn history_view(&self) -> Element<'_, Message> {
        if self.history.is_empty() {
            return widget::container(muted(fl!("broadcast-history-empty")))
                .center(Length::Fill)
                .into();
        }
        let mut column = widget::column::with_capacity(self.history.len() + 1)
            .push(
                widget::row::with_capacity(2)
                    .push(
                        widget::container(muted(fl!("broadcast-history-note"))).width(Length::Fill),
                    )
                    .push(
                        widget::button::text(fl!("broadcast-history-clear"))
                            .on_press(Message::ClearHistory),
                    )
                    .align_y(Alignment::Center),
            )
            .spacing(6);
        for (index, record) in self.history.iter().enumerate() {
            column = column.push(
                widget::container(
                    widget::column::with_capacity(2)
                        .push(
                            widget::row::with_capacity(2)
                                .push(widget::container(record_line(record)).width(Length::Fill))
                                .push(icon_button(
                                    "edit-copy-symbolic",
                                    fl!("broadcast-reuse"),
                                    Message::Reuse(index),
                                ))
                                .align_y(Alignment::Center),
                        )
                        .push(results(record))
                        .spacing(4),
                )
                .padding([6, 10])
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(design::table_header_style)),
            );
        }
        widget::scrollable(column.padding([0, 10, 0, 0]))
            .height(Length::Fill)
            .into()
    }

    /// Asked on every send with a production destination; there is no "do not
    /// ask again".
    pub fn dialog(&self) -> Option<Element<'_, Message>> {
        if let Some((command, _)) = &self.replacement {
            return Some(replacement_dialog(command));
        }
        let review = self.review.as_ref()?;
        let production = review.targets.iter().filter(|t| t.production).count();
        let mut list = widget::column::with_capacity(review.targets.len()).spacing(4);
        for target in &review.targets {
            let mut row = widget::row::with_capacity(2)
                .push(widget::text::body(target.label.clone()))
                .spacing(8)
                .align_y(Alignment::Center);
            if target.production {
                row = row.push(badge());
            }
            list = list.push(
                widget::column::with_capacity(2)
                    .push(row)
                    .push(muted(target.details.clone())),
            );
        }
        let list: Element<'_, Message> = if review.targets.len() > 4 {
            widget::scrollable(list.width(Length::Fill))
                .height(Length::Fixed(160.0))
                .into()
        } else {
            list.into()
        };
        // Always shown whole: the user approves this exact text.
        let command = widget::text::monotext(review.command.clone())
            .size(14)
            .wrapping(Wrapping::WordOrGlyph);
        let command: Element<'_, Message> = if review.command.len() > 300 {
            widget::scrollable(widget::container(command).padding([0, 12, 0, 0]))
                .height(Length::Fixed(140.0))
                .into()
        } else {
            command.into()
        };
        let body = widget::column::with_capacity(5)
            .push(widget::text::body(if production > 0 {
                fl!(
                    "broadcast-confirm-body",
                    count = review.targets.len(),
                    production = production
                )
            } else {
                fl!("broadcast-review-body", count = review.targets.len())
            }))
            .push(
                widget::container(command)
                    .padding([8, 10])
                    .width(Length::Fill)
                    .class(cosmic::theme::Container::custom(design::table_header_style)),
            )
            .push(section(fl!("broadcast-confirm-targets")))
            .push(list)
            .push(muted(fl!("broadcast-confirm-note")))
            .spacing(12);
        Some(
            widget::dialog()
                .title(if production > 0 {
                    fl!("broadcast-confirm-title")
                } else {
                    fl!("broadcast-review-title")
                })
                .control(body)
                .secondary_action(
                    widget::button::standard(fl!("cancel")).on_press(Message::CancelReview),
                )
                .primary_action(if production > 0 {
                    widget::button::custom(widget::text::body(fl!("broadcast-confirm")))
                        .class(design::warning_button())
                        .padding([6, 16])
                        .on_press(Message::Confirm)
                        .apply(Element::from)
                } else {
                    widget::button::suggested(fl!("broadcast-confirm"))
                        .on_press(Message::Confirm)
                        .into()
                })
                .into(),
        )
    }
}

fn replacement_dialog<'a>(command: &str) -> Element<'a, Message> {
    widget::dialog()
        .title(fl!("composer-replace-title"))
        .body(fl!("composer-replace-body"))
        .control(
            widget::container(
                widget::scrollable(
                    widget::container(
                        widget::text::monotext(command.to_string())
                            .size(14)
                            .wrapping(Wrapping::WordOrGlyph),
                    )
                    .padding([0, 12, 0, 0]),
                )
                .height(Length::Shrink),
            )
            .max_height(140.0)
            .padding([8, 10])
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(design::table_header_style)),
        )
        .secondary_action(
            widget::button::standard(fl!("composer-replace-keep")).on_press(Message::CancelReview),
        )
        .primary_action(
            widget::button::suggested(fl!("composer-replace-confirm")).on_press(Message::Confirm),
        )
        .into()
}

/// Enter alone never sends nor breaks the line; Ctrl+Enter asks to send.
/// Escape is left to the window, which gives the keyboard back to the terminal.
fn key_binding(press: KeyPress) -> Option<Binding<Message>> {
    use cosmic::widget::text_editor::Status;
    if matches!(press.status, Status::Focused { .. }) {
        match press.key {
            Key::Named(Named::Enter) if press.modifiers.control() => {
                return Some(Binding::Custom(Message::Submit));
            }
            Key::Named(Named::Enter) => return Some(Binding::Sequence(Vec::new())),
            Key::Named(Named::Escape) => return None,
            _ => {}
        }
    }
    Binding::from_key_press(press)
}

fn colored<'a>(text: String, color: Color) -> Element<'a, Message> {
    widget::text::caption(text)
        .class(cosmic::theme::Text::Color(color))
        .into()
}

fn muted<'a>(text: String) -> Element<'a, Message> {
    colored(text, design::secondary_text())
}

fn section<'a>(text: String) -> Element<'a, Message> {
    widget::text::caption_heading(text)
        .class(cosmic::theme::Text::Color(design::secondary_text()))
        .into()
}

fn badge<'a>() -> Element<'a, Message> {
    widget::container(widget::text::caption_heading(fl!("sessions-production-badge")).size(10))
        .padding([0, 5])
        .class(cosmic::theme::Container::custom(design::badge_style))
        .into()
}

fn empty<'a>(title: String, body: String) -> Element<'a, Message> {
    widget::column::with_capacity(3)
        .push(widget::icon::from_name(View::Broadcast.icon()).size(32))
        .push(widget::text::body(title).align_x(Alignment::Center))
        .push(
            widget::text::caption(body)
                .align_x(Alignment::Center)
                .class(cosmic::theme::Text::Color(design::secondary_text())),
        )
        .spacing(8)
        .align_x(Alignment::Center)
        .padding([24, 8])
        .width(Length::Fill)
        .into()
}

fn icon_button<'a>(icon: &'static str, tooltip: String, message: Message) -> Element<'a, Message> {
    widget::tooltip(
        widget::button::icon(widget::icon::from_name(icon).size(16)).on_press(message),
        widget::text::caption(tooltip),
        widget::tooltip::Position::Bottom,
    )
    .into()
}

/// Time, command (one clipped line) and totals.
fn record_line<'a>(record: &Record) -> Element<'a, Message> {
    let count = |outcome| record.results.iter().filter(|(_, o)| *o == outcome).count();
    let mut totals = fl!("broadcast-total-queued", count = count(Outcome::Queued));
    let failed = count(Outcome::Failed);
    if failed > 0 {
        totals = format!(
            "{totals} · {}",
            fl!("broadcast-total-failed", count = failed)
        );
    }
    let skipped = count(Outcome::Skipped);
    if skipped > 0 {
        totals = format!(
            "{totals} · {}",
            fl!("broadcast-total-skipped", count = skipped)
        );
    }
    widget::row::with_capacity(3)
        .push(muted(record.time.clone()))
        .push(
            widget::container(
                widget::text::monotext(record.command.clone())
                    .size(13)
                    .wrapping(Wrapping::None),
            )
            .width(Length::Fill)
            .clip(true),
        )
        .push(muted(totals))
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
}

/// One entry per destination: symbol, name and state in words.
fn results<'a>(record: &Record) -> Element<'a, Message> {
    let items = record
        .results
        .iter()
        .map(|(target, outcome)| {
            let (symbol, text, color) = match outcome {
                Outcome::Queued => ("✓", fl!("broadcast-queued"), design::success_text()),
                Outcome::Failed => ("✗", fl!("broadcast-failed"), design::error_text()),
                Outcome::Skipped => ("–", fl!("broadcast-skipped"), design::warning_text()),
            };
            widget::row::with_capacity(2)
                .push(widget::text::caption(target.label.clone()))
                .push(colored(format!("{symbol} {text}"), color))
                .spacing(6)
                .into()
        })
        .collect();
    widget::flex_row(items)
        .column_spacing(16)
        .row_spacing(4)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic::widget::text_editor::Edit;
    use std::sync::Arc;

    fn target(id: u64, production: bool) -> Target {
        Target {
            id,
            label: format!("s{id}"),
            details: String::new(),
            production,
            state: State::Connected,
        }
    }

    fn paste(b: &mut Broadcast, text: &str) {
        b.edit(Action::Edit(Edit::Paste(Arc::new(text.to_string()))));
    }

    #[test]
    fn pasted_lines_are_kept_and_block_the_send() {
        let targets = [target(1, false)];
        let mut b = Broadcast::default();
        b.toggle(1, &targets);
        paste(&mut b, "uptime\nreboot");
        assert_eq!(check(&b.command()), Some(Problem::MultiLine));
        assert!(b.submit(&targets).is_none());
        assert!(!b.reviewing());
    }

    #[test]
    fn selected_terminals_get_the_command_once_and_others_nothing() {
        let targets = [target(1, false), target(2, false), target(3, false)];
        let mut b = Broadcast::default();
        paste(&mut b, "hostname");
        assert!(b.submit(&targets).is_none(), "nothing selected");
        b.toggle(1, &targets);
        b.toggle(3, &targets);
        let send = b.submit(&targets).unwrap();
        assert_eq!(send.bytes(), b"hostname\r");
        let mut written = Vec::new();
        b.deliver(send, String::new(), |t| {
            written.push(t.id);
            if t.id == 3 {
                Outcome::Failed
            } else {
                Outcome::Queued
            }
        });
        assert_eq!(written, [1, 3]);
        assert_eq!(b.history[0].results[1].1, Outcome::Failed);
        // The draft is gone, so repeating the shortcut sends nothing, and a
        // failed destination is not retried.
        assert!(b.submit(&targets).is_none());
        b.reuse(0);
        assert_eq!(b.command(), "hostname");
    }

    #[test]
    fn production_is_confirmed_every_time_with_what_was_reviewed() {
        let targets = [target(1, true), target(2, false)];
        let mut b = Broadcast::default();
        b.select_others(&targets);
        assert_eq!(b.selected(), 1, "production is never selected in bulk");
        b.toggle(1, &targets);
        paste(&mut b, "uptime");
        assert!(b.submit(&targets).is_none());
        assert!(b.reviewing());
        assert!(b.submit(&targets).is_none(), "a second request is ignored");
        assert!(b.cancel_review());
        assert_eq!(b.command(), "uptime", "cancelling keeps the draft");
        assert!(b.confirm(&targets).is_none(), "nothing to confirm");

        b.submit(&targets);
        let send = b.confirm(&targets).unwrap();
        assert_eq!(send.targets.len(), 2);
        assert!(b.confirm(&targets).is_none(), "a repeated click sends once");
        b.deliver(send, String::new(), |_| Outcome::Queued);
        paste(&mut b, "uptime");
        assert!(b.submit(&targets).is_none(), "asked again");
        assert!(b.reviewing());

        // The marking changed while the dialog was open.
        let changed = [target(1, true), target(2, true)];
        assert!(b.confirm(&changed).is_none());
        assert!(!b.reviewing());
    }

    #[test]
    fn a_lost_or_reconnected_terminal_leaves_the_selection() {
        let mut targets = vec![target(1, true), target(2, false)];
        let mut b = Broadcast::default();
        b.toggle(1, &targets);
        b.toggle(2, &targets);
        paste(&mut b, "uptime");
        b.submit(&targets);
        // Terminal 1 reconnected: same tab, new connection id.
        targets[0] = target(7, true);
        b.retain_connected(|id| targets.iter().any(|t| t.id == id));
        assert!(!b.reviewing(), "the confirmation is cancelled");
        assert!(b.notice.is_some());
        assert_eq!(b.selected(), 1);
        assert!(!b.is_selected(7));

        // What is left must be reviewed again before the kept draft goes out,
        // even without production in it.
        assert_eq!(b.command(), "uptime");
        assert!(b.submit(&targets).is_none());
        assert!(b.reviewing());
        let send = b.confirm(&targets).unwrap();
        assert_eq!(send.targets.len(), 1);
        b.deliver(send, String::new(), |_| Outcome::Queued);
        paste(&mut b, "uptime");
        assert!(b.submit(&targets).is_some(), "reviewed once");

        // Terminals that are not connected cannot be added.
        targets[0].state = State::Connecting;
        b.toggle(7, &targets);
        assert!(!b.is_selected(7));
    }

    #[test]
    fn a_single_terminal_is_kept_and_never_replaced_by_the_selection() {
        let mut targets = vec![target(1, false), target(2, false), target(3, true)];
        let mut b = Broadcast::default();
        b.toggle(1, &targets);
        b.prepare("uptime".into(), Destination::Terminal(targets[1].clone()));
        let send = b.submit(&targets).unwrap();
        assert_eq!(send.targets, [targets[1].clone()], "not the selection");
        b.deliver(send, String::new(), |_| Outcome::Queued);

        // Its terminal ended: nothing is sent anywhere until the user chooses.
        paste(&mut b, "uptime");
        targets.remove(1);
        b.retain_connected(|id| targets.iter().any(|t| t.id == id));
        assert!(b.submit(&targets).is_none());
        assert_eq!(b.selected(), 1);
        b.use_selection();
        assert!(
            b.submit(&targets).is_none(),
            "the new destinations are shown"
        );
        assert_eq!(b.confirm(&targets).unwrap().targets[0].id, 1);

        // Production asks here too.
        b.draft = Content::new();
        b.prepare("uptime".into(), Destination::Terminal(targets[1].clone()));
        assert!(b.submit(&targets).is_none());
        assert!(b.reviewing());
        b.retain_connected(|id| id == 1);
        assert!(!b.reviewing(), "lost during the confirmation");
        assert!(b.confirm(&targets).is_none());
    }

    #[test]
    fn a_draft_is_replaced_only_after_agreeing() {
        let targets = [target(1, false)];
        let mut b = Broadcast::default();
        b.toggle(1, &targets);
        paste(&mut b, "my draft");
        b.prepare("df -h".into(), Destination::Selection);
        assert!(b.reviewing());
        assert!(b.submit(&targets).is_none());
        assert!(b.cancel_review());
        assert_eq!(b.command(), "my draft");
        b.prepare("df -h".into(), Destination::Selection);
        assert!(b.confirm(&targets).is_none(), "replacing sends nothing");
        assert_eq!(b.command(), "df -h");
        assert!(!b.reviewing());
        b.prepare("df -h".into(), Destination::Selection);
        assert!(!b.reviewing(), "the same text needs no question");
    }

    #[test]
    fn history_is_bounded() {
        let mut b = Broadcast::default();
        for i in 0..HISTORY_LIMIT + 5 {
            b.deliver(
                Send {
                    command: i.to_string(),
                    targets: vec![],
                },
                String::new(),
                |_| Outcome::Queued,
            );
        }
        assert_eq!(b.history.len(), HISTORY_LIMIT);
        assert_eq!(b.history[0].command, (HISTORY_LIMIT + 4).to_string());
    }
}
