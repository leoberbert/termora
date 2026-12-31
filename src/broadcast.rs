// SPDX-License-Identifier: GPL-3.0-only

//! The command composer: sends one line to several open terminals, SSH or
//! local, or to one picked explicitly.
//!
//! A destination is a connection *attempt* ([`crate::connections::Connection`]
//! id), not a saved session or a tab: two tabs of the same session are two
//! destinations, and a reconnected tab is a new one that must be selected
//! again. Nothing is persisted: selection, draft and the list of sent commands
//! live in memory only, and commands are never logged. The library of saved
//! commands ([`crate::commands`]) only fills the draft.

use crate::{
    access::{Kind, access},
    commands::{Problem, check},
    connections::State,
    design, fl,
    history::{self, Entry, Outcome},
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
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

/// Longest name in the composer; the side panel and the confirmation have it
/// whole.
const NAME_CHARS: usize = 24;

/// An open terminal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    /// Connection attempt id, or the id given to a local terminal; both come
    /// from one counter.
    pub id: u64,
    /// Name of the tab, numbered when several terminals share it.
    pub label: String,
    /// Address and position of the tab, for the tooltip.
    pub details: String,
    /// Empty for a local terminal.
    pub host: String,
    pub port: Option<u16>,
    pub user: String,
    pub production: bool,
    /// A local shell is running a program, which would get the command.
    pub busy: bool,
    pub state: State,
}

impl Target {
    pub fn local(&self) -> bool {
        self.host.is_empty()
    }

    /// The name of a local terminal is its directory: the end says the most.
    fn short_label(&self, max: usize) -> String {
        if self.local() {
            design::truncate_path(&self.label, max)
        } else {
            design::truncate_middle(&self.label, max)
        }
        .unwrap_or_else(|| self.label.clone())
    }

    pub fn connected(&self) -> bool {
        self.state == State::Connected
    }
}

struct Review {
    command: String,
    targets: Vec<Target>,
    /// Whether "remember my decision" is offered, and checked.
    remember: Option<bool>,
}

/// A command meant for servers may do harm here (`reboot`), and the reverse.
fn mixed(targets: &[Target]) -> bool {
    targets.iter().any(Target::local) && !targets.iter().all(Target::local)
}

/// Where a prepared command goes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Destination {
    /// This terminal, whatever tab is active later.
    Terminal(Target),
    /// The terminals selected in the sidebar.
    Selection,
    /// Nobody yet: the user has to choose.
    Nobody,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tab {
    #[default]
    Compose,
    /// Drawn by the application, from [`crate::history`].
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
    /// The context menu of a row, asked for with the keyboard.
    Actions(Option<widget::Id>, Vec<(String, Message)>),
    Filter(String),
    FieldFocus,
    Edit(Action),
    Submit,
    Confirm,
    CancelReview,
    /// Leave the single terminal and use the sidebar selection again.
    UseSelection,
    /// The confirmation is on screen: Enter must be harmless in it.
    ReviewFocus,
    /// Do not ask again for the terminals under review.
    Remember(bool),
    /// Ask again for the remembered terminals.
    AskAgain,
    /// Show the panel (status bar, sidebar).
    Open,
    Hide,
    ToggleMaximize,
    ShowTab(Tab),
    /// Switch the bottom panel to the file manager.
    ShowFiles(FilesTab),
    /// Address the composer to the terminal the user is working in.
    UseActive,
    /// Keep the next send out of the history.
    Unrecorded(bool),
}

#[derive(Default)]
pub struct Broadcast {
    /// The composer is shown in the bottom panel.
    pub open: bool,
    pub maximized: bool,
    tab: Tab,
    /// Selected connection ids and their names. Empty while there is a
    /// `single`: what is marked is always what receives the command.
    selected: BTreeMap<u64, String>,
    filter: String,
    /// The only destination, while the composer is addressed to one terminal.
    /// It follows the active tab only until a command is written.
    single: Option<Target>,
    draft: Content<cosmic::Renderer>,
    /// A prepared command waiting for the user to give up the current draft.
    replacement: Option<(String, Destination)>,
    review: Option<Review>,
    /// Connections the user chose to send to without a confirmation, together
    /// or in part. A reconnected terminal has a new id, so it asks again.
    remembered: BTreeSet<u64>,
    /// Something changed the destinations without the user asking.
    notice: Option<String>,
    /// Destinations were lost while a command was written: the next request
    /// shows the ones left, production or not.
    changed: bool,
    /// The next send is not recorded.
    unrecorded: bool,
    /// Result of the last send; without its text when it was not recorded.
    last: Option<Entry>,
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

    pub fn cancel_id() -> widget::Id {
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
            Destination::Terminal(target) => self.address(target),
            Destination::Selection => self.single = None,
            Destination::Nobody => {
                self.single = None;
                self.clear();
            }
        }
    }

    /// Leaves the single terminal, with nothing selected in its place.
    pub fn use_selection(&mut self) {
        if self.single.take().is_some() {
            self.notice = None;
        }
    }

    /// The single terminal, while it may still follow the active tab.
    pub fn following(&self) -> Option<u64> {
        let single = self.single.as_ref()?;
        (self.command().is_empty() && !self.reviewing()).then_some(single.id)
    }

    pub fn selected(&self) -> usize {
        self.selected.len()
    }

    pub fn is_selected(&self, id: u64) -> bool {
        self.selected.contains_key(&id)
    }

    /// Adds or removes one destination; only connected terminals can be added.
    /// Adding one leaves the single terminal, which does not come along.
    pub fn toggle(&mut self, id: u64, targets: &[Target]) {
        self.notice = None;
        if self.selected.remove(&id).is_none()
            && let Some(target) = targets.iter().find(|t| t.id == id && t.connected())
        {
            self.single = None;
            self.selected.insert(id, target.label.clone());
        }
    }

    /// Adds every connected SSH terminal not marked as production. Production
    /// and this computer are only ever selected one by one.
    pub fn select_others(&mut self, targets: &[Target]) {
        self.notice = None;
        for target in targets.iter().filter(|t| Self::in_bulk(t)) {
            self.single = None;
            self.selected.insert(target.id, target.label.clone());
        }
    }

    fn in_bulk(target: &Target) -> bool {
        target.connected() && !target.production && !target.local()
    }

    /// Makes one terminal the only destination, instead of the selected ones.
    pub fn address(&mut self, target: Target) {
        self.clear();
        self.single = Some(target);
    }

    pub fn set_unrecorded(&mut self, unrecorded: bool) {
        self.unrecorded = unrecorded;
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

    /// Whether these selected terminals include a server the user has not
    /// chosen to stop being asked about.
    fn asks(&self, targets: &[Target]) -> bool {
        !targets.iter().all(Target::local)
            && !targets.iter().all(|t| self.remembered.contains(&t.id))
    }

    pub fn set_remember(&mut self, remember: bool) {
        if let Some(Review {
            remember: Some(checked),
            ..
        }) = &mut self.review
        {
            *checked = remember;
        }
    }

    pub fn ask_again(&mut self) {
        self.remembered.clear();
    }

    /// Asks to send the draft. With a production destination, a selected
    /// server, a program running in a selected local terminal, or after some
    /// were lost, this only opens the confirmation; otherwise it returns what
    /// to write. Only the question about servers can be remembered.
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
        let several = self.single.is_none();
        let always = self.changed || targets.iter().any(|t| t.production || (several && t.busy));
        if always || (several && self.asks(&targets)) {
            self.review = Some(Review {
                command,
                targets,
                remember: (!always).then_some(false),
            });
            return None;
        }
        Some(Send { command, targets })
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
        self.changed = false;
        if review.remember == Some(true) {
            self.remembered = review.targets.iter().map(|t| t.id).collect();
        }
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

    /// Writes to each destination once. Returns the entry for the history,
    /// unless recording is off or this send was excluded; then no copy of the
    /// text is kept, only the result. The draft is cleared so a second
    /// Ctrl+Enter cannot repeat the command.
    pub fn deliver(
        &mut self,
        send: Send,
        recording: bool,
        time: String,
        sent_at: i64,
        mut write: impl FnMut(&Target) -> Outcome,
    ) -> Option<Entry> {
        let targets = send
            .targets
            .into_iter()
            .map(|target| history::Destination {
                outcome: write(&target),
                name: target.label,
                host: target.host,
                port: target.port,
                user: target.user,
                production: target.production,
                details: target.details,
            })
            .collect();
        let mut entry = Entry {
            id: 0,
            command: send.command,
            sent_at,
            day: String::new(),
            time,
            broadcast: self.single.is_none(),
            targets,
        };
        self.draft = Content::new();
        self.changed = false;
        if std::mem::take(&mut self.unrecorded) || !recording {
            entry.command.clear();
            self.last = Some(entry);
            return None;
        }
        self.last = Some(entry.clone());
        Some(entry)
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
        let gap = || widget::Space::new().height(8).width(1);
        // Checkbox, badge, paddings and scrollbar take about 100 px.
        let fit = (((width - 110.0) / 7.6).floor() as usize).max(6);
        let mut list = widget::column::with_capacity(targets.len() + 2).spacing(2);
        let (ready, unavailable): (Vec<_>, Vec<_>) =
            targets.iter().filter(shown).partition(|t| t.connected());
        if ready.is_empty() && unavailable.is_empty() {
            list = list.push(muted(fl!("broadcast-no-match")));
        }
        let (local, ssh): (Vec<_>, Vec<_>) = ready.into_iter().partition(|t| t.local());
        let both = !local.is_empty() && !ssh.is_empty();
        if !ssh.is_empty() {
            list = list.push(section(fl!("broadcast-section-ssh")));
        }
        for target in ssh {
            list = list.push(self.target_row(target, fit, window_id));
        }
        if both {
            list = list.push(gap());
        }
        if !local.is_empty() {
            list = list.push(section(fl!("broadcast-section-local")));
        }
        for target in local {
            list = list.push(self.target_row(target, fit, window_id));
        }
        if !unavailable.is_empty() {
            list = list
                .push(gap())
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
            .any(|t| Self::in_bulk(t) && !self.is_selected(t.id));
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
        let label = target.short_label(fit);
        let mut name = widget::text::body(label).wrapping(Wrapping::None);
        if !target.connected() {
            name = name.class(cosmic::theme::Text::Color(design::secondary_text()));
        }
        // The whole row toggles; the box only shows the state.
        let mut row = widget::row::with_capacity(3)
            .push(
                crate::icon_cache::from_name(if selected {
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
        if target.busy {
            tooltip = format!("{tooltip}\n{}", fl!("broadcast-busy"));
        }
        let row = widget::tooltip(
            button,
            widget::text::caption(tooltip),
            widget::tooltip::Position::Right,
        );
        with_menu(
            row.into(),
            false,
            vec![Some((
                "edit-find-symbolic",
                fl!("broadcast-locate"),
                Message::Locate(target.id),
            ))],
            window_id,
            Message::Surface,
            Message::Actions,
        )
    }

    /// Tabs and window actions of the bottom panel. `files` is the number of
    /// pending transfers when the file manager shares the panel.
    pub fn header(&self, files: Option<Option<usize>>, width: f32) -> Element<'_, Message> {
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
            if let Some(pending) = pending
                && (wide || pending > 0)
            {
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

    /// `targets` are all open terminals, local ones included, and `active` the
    /// one the user is working in. `recording` is whether sends are stored.
    pub fn composer<'a>(
        &'a self,
        targets: &[Target],
        active: Option<u64>,
        recording: bool,
        width: f32,
        height: f32,
    ) -> Element<'a, Message> {
        let selection = self.selection(targets);
        let production = selection.iter().filter(|t| t.production).count();
        let local = selection.iter().filter(|t| t.local()).count();
        let command = self.command();
        let problem = check(&command);
        let use_active = || {
            widget::tooltip(
                widget::button::text(fl!("composer-use-active"))
                    .on_press(Message::UseActive)
                    .padding([0, 4]),
                widget::text::caption(fl!("composer-use-active-tooltip")),
                widget::tooltip::Position::Top,
            )
        };

        // Who receives it.
        let mut names = None;
        let mut to = widget::row::with_capacity(4)
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(single) = &self.single {
            // Its own live state, not the one it had when it was picked.
            let live = selection.first();
            to = to.push(widget::text::caption_heading(if command.is_empty() {
                fl!("composer-single")
            } else {
                fl!("composer-single-fixed")
            }));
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
                .push(active.filter(|id| *id != single.id).map(|_| use_active()))
                .push(widget::tooltip(
                    widget::button::text(fl!("composer-use-broadcast"))
                        .on_press(Message::UseSelection)
                        .padding([0, 4]),
                    widget::text::caption(fl!("composer-use-broadcast-tooltip")),
                    widget::tooltip::Position::Top,
                ));
        } else if selection.is_empty() {
            to = to
                .push(widget::container(muted(fl!("broadcast-no-targets"))).width(Length::Fill))
                .push(active.map(|_| use_active()));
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
            if mixed(&selection) {
                to = to.push(colored(
                    fl!("broadcast-local-count", count = local),
                    design::warning_text(),
                ));
            }
            let shown: Vec<_> = selection
                .iter()
                .map(|target| target.short_label(NAME_CHARS))
                .collect();
            let shown = shown.join(", ");
            // Every name: beside the count, or below it on as many lines as
            // they take. The count, the badges and the button take 420 px.
            if shown.chars().count() as f32 * 7.0 < width - 420.0 {
                to = to.push(widget::container(muted(shown)).width(Length::Fill));
            } else {
                names = Some(muted(shown));
                to = to.push(widget::Space::new().width(Length::Fill).height(1));
            }
            to = to.push(active.map(|_| use_active()));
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
        let mut send = widget::button::suggested(match selection.as_slice() {
            [] => fl!("broadcast-send-none"),
            _ if self.changed => fl!("broadcast-review"),
            [target] => fl!("composer-send", name = target.short_label(NAME_CHARS)),
            _ => fl!("broadcast-send", count = selection.len()),
        });
        if problem.is_none() && !selection.is_empty() && !self.reviewing() {
            send = send.on_press(Message::Submit);
        }
        let mut left = widget::column::with_capacity(3).push(hint).spacing(4);
        // A remembered decision is visible and can be taken back.
        if self.single.is_none()
            && !self.changed
            && production == 0
            && local < selection.len()
            && !self.asks(&selection)
        {
            left = left.push(
                widget::row::with_capacity(2)
                    .push(muted(fl!("broadcast-remembered")))
                    .push(
                        widget::button::text(fl!("broadcast-ask-again"))
                            .on_press(Message::AskAgain)
                            .padding([0, 4]),
                    )
                    .spacing(4)
                    .align_y(Alignment::Center),
            );
        }
        if recording {
            left = left.push(widget::tooltip(
                access(
                    widget::checkbox(self.unrecorded)
                        .label(fl!("composer-unrecorded"))
                        .size(14)
                        .text_size(12)
                        .on_toggle(Message::Unrecorded),
                    Kind::Click,
                ),
                widget::text::caption(fl!("composer-unrecorded-tooltip")),
                widget::tooltip::Position::Top,
            ));
        }
        let mut column = widget::column::with_capacity(5)
            .push(to)
            .push(names)
            .push(editor)
            .push(
                widget::row::with_capacity(2)
                    .push(widget::container(left).width(Length::Fill))
                    .push(send)
                    .spacing(8)
                    .align_y(Alignment::Center),
            )
            .spacing(6);
        if let Some(last) = &self.last {
            // A short panel keeps one line; the history has the details.
            let mut summary = widget::column::with_capacity(3).spacing(4);
            if height >= 200.0 {
                summary = summary
                    .push(section(fl!("broadcast-last")))
                    .push(history::panel::line(last, last.time.clone()))
                    .push(history::panel::results(last));
            } else {
                summary = summary.push(history::panel::line(last, last.time.clone()));
            }
            column = column.push(summary);
        }
        widget::scrollable(column.padding([0, 10, 0, 0]))
            .height(Length::Fill)
            .into()
    }

    /// Asked on every send with a production destination: "remember my
    /// decision" is offered only for the other servers.
    pub fn dialog(&self) -> Option<Element<'_, Message>> {
        if let Some((command, _)) = &self.replacement {
            return Some(replacement_dialog(command));
        }
        let review = self.review.as_ref()?;
        let production = review.targets.iter().filter(|t| t.production).count();
        let mixed = mixed(&review.targets);
        let busy = review.targets.iter().any(|t| t.busy);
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
                    .push(muted(target.details.clone()))
                    .push(
                        target
                            .busy
                            .then(|| colored(fl!("broadcast-busy"), design::warning_text())),
                    ),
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
        let body = widget::column::with_capacity(7)
            .push(widget::text::body(if production > 0 {
                fl!(
                    "broadcast-confirm-body",
                    count = review.targets.len(),
                    production = production
                )
            } else {
                fl!("broadcast-review-body", count = review.targets.len())
            }))
            .push(mixed.then(|| {
                widget::text::body(fl!("broadcast-mixed-warning"))
                    .class(cosmic::theme::Text::Color(design::warning_text()))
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
            .push(review.remember.map(|checked| {
                widget::tooltip(
                    access(
                        widget::checkbox(checked)
                            .label(fl!("broadcast-remember"))
                            .on_toggle(Message::Remember),
                        Kind::Click,
                    ),
                    widget::text::caption(fl!("broadcast-remember-tooltip")),
                    widget::tooltip::Position::Top,
                )
            }))
            .spacing(12);
        Some(
            widget::dialog()
                .title(if production > 0 {
                    fl!("broadcast-confirm-title")
                } else if mixed {
                    fl!("broadcast-mixed-title")
                } else if busy {
                    fl!("broadcast-busy-title")
                } else if review.remember.is_some() {
                    fl!("broadcast-ssh-title")
                } else {
                    fl!("broadcast-review-title")
                })
                .control(body)
                .secondary_action(
                    widget::button::standard(fl!("cancel"))
                        .id(Self::cancel_id())
                        .on_press(Message::CancelReview),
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
        .push(crate::icon_cache::from_name(View::Broadcast.icon()).size(32))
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
        widget::button::icon(crate::icon_cache::from_name(icon).size(16)).on_press(message),
        widget::text::caption(tooltip),
        widget::tooltip::Position::Bottom,
    )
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
            host: format!("h{id}"),
            port: None,
            user: String::new(),
            production,
            busy: false,
            state: State::Connected,
        }
    }

    fn local(id: u64, busy: bool) -> Target {
        Target {
            host: String::new(),
            busy,
            ..target(id, false)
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
        assert!(b.submit(&targets).is_none(), "servers are confirmed");
        let send = b.confirm(&targets).unwrap();
        assert_eq!(send.bytes(), b"hostname\r");
        let mut written = Vec::new();
        b.deliver(send, true, String::new(), 0, |t| {
            written.push(t.id);
            if t.id == 3 {
                Outcome::Failed
            } else {
                Outcome::Queued
            }
        });
        assert_eq!(written, [1, 3]);
        assert_eq!(b.last.as_ref().unwrap().targets[1].outcome, Outcome::Failed);
        // The draft is gone, so repeating the shortcut sends nothing, and a
        // failed destination is not retried.
        assert!(b.submit(&targets).is_none());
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
        b.deliver(send, true, String::new(), 0, |_| Outcome::Queued);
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
        b.deliver(send, true, String::new(), 0, |_| Outcome::Queued);
        paste(&mut b, "uptime");
        b.submit(&targets);
        assert_eq!(
            b.review.as_ref().unwrap().remember,
            Some(false),
            "the change was reviewed once; this is the usual question"
        );
        b.cancel_review();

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
        assert_eq!(b.selected(), 0, "nothing looks selected");
        let send = b.submit(&targets).unwrap();
        assert_eq!(send.targets, [targets[1].clone()], "not the selection");
        b.deliver(send, true, String::new(), 0, |_| Outcome::Queued);

        // Its terminal ended: nothing is sent anywhere until the user chooses.
        paste(&mut b, "uptime");
        targets.remove(1);
        b.retain_connected(|id| targets.iter().any(|t| t.id == id));
        assert!(b.submit(&targets).is_none());
        b.use_selection();
        assert!(b.submit(&targets).is_none(), "nothing is selected for them");
        assert!(!b.reviewing());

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
    fn this_computer_is_marked_by_hand_and_confirmed_along_with_servers() {
        let targets = [local(1, false), local(2, false), target(3, false)];
        let mut b = Broadcast::default();
        b.select_others(&targets);
        assert!(b.is_selected(3) && b.selected() == 1, "never in bulk");
        b.clear();

        b.toggle(1, &targets);
        b.toggle(2, &targets);
        paste(&mut b, "uptime");
        assert_eq!(b.submit(&targets).unwrap().targets.len(), 2, "only local");

        b.toggle(3, &targets);
        assert!(b.submit(&targets).is_none());
        assert!(b.reviewing());
        assert_eq!(b.confirm(&targets).unwrap().targets.len(), 3);

        // A program started while the dialog was open.
        b.submit(&targets);
        let started = [local(1, true), local(2, false), target(3, false)];
        assert!(b.confirm(&started).is_none());
        b.clear();
        b.toggle(1, &started);
        assert!(b.submit(&started).is_none(), "the program would get it");
        assert!(b.confirm(&started).is_some());
    }

    #[test]
    fn a_remembered_decision_covers_only_those_servers() {
        let mut targets = vec![
            target(1, false),
            target(2, false),
            target(3, false),
            target(4, true),
            local(5, false),
        ];
        let mut b = Broadcast::default();
        b.toggle(1, &targets);
        b.toggle(2, &targets);
        paste(&mut b, "uptime");

        // Checked, but cancelled: nothing is remembered.
        assert!(b.submit(&targets).is_none());
        b.set_remember(true);
        b.cancel_review();
        assert!(b.submit(&targets).is_none());
        assert!(b.confirm(&targets).is_some(), "confirmed without checking");
        assert!(b.submit(&targets).is_none(), "so it asks again");
        b.set_remember(true);
        assert!(b.confirm(&targets).is_some());
        assert_eq!(b.submit(&targets).unwrap().targets.len(), 2);
        b.toggle(2, &targets);
        assert!(b.submit(&targets).is_some(), "part of what was approved");

        // Another server, this computer or production was not approved.
        for (id, offered) in [(3, true), (5, true), (4, false)] {
            b.toggle(id, &targets);
            assert!(b.submit(&targets).is_none());
            assert_eq!(b.review.as_ref().unwrap().remember.is_some(), offered);
            b.set_remember(true);
            if offered {
                b.cancel_review();
            } else {
                assert!(b.confirm(&targets).is_some());
                assert!(b.submit(&targets).is_none(), "production always asks");
                b.cancel_review();
            }
            b.toggle(id, &targets);
        }

        // Marked as production later, or reconnected.
        targets[0].production = true;
        assert!(b.submit(&targets).is_none());
        b.cancel_review();
        targets[0] = target(9, false);
        b.toggle(1, &targets);
        b.toggle(9, &targets);
        assert!(b.submit(&targets).is_none());
        b.set_remember(true);
        assert!(b.confirm(&targets).is_some());
        assert!(b.submit(&targets).is_some());
        b.ask_again();
        assert!(b.submit(&targets).is_none());
    }

    #[test]
    fn marking_terminals_replaces_the_single_one() {
        let targets = [target(1, false), target(2, false), target(3, true)];
        let ids = |send: Send| send.targets.iter().map(|t| t.id).collect::<Vec<_>>();
        let mut b = Broadcast {
            remembered: BTreeSet::from([1, 2]),
            ..Default::default()
        };
        b.address(targets[0].clone());
        assert_eq!(b.following(), Some(1));
        paste(&mut b, "uptime");
        assert_eq!(b.following(), None, "a written command keeps its terminal");
        b.toggle(2, &targets);
        assert_eq!(b.command(), "uptime");
        assert_eq!(ids(b.submit(&targets).unwrap()), [2], "1 was not marked");
        b.toggle(1, &targets);
        assert_eq!(ids(b.submit(&targets).unwrap()), [1, 2]);

        // Unmarking all of them does not bring the single one back.
        b.toggle(1, &targets);
        b.toggle(2, &targets);
        assert!(b.submit(&targets).is_none());

        b.address(targets[0].clone());
        b.select_others(&targets);
        assert_eq!(ids(b.submit(&targets).unwrap()), [1, 2]);
        b.address(targets[1].clone());
        assert_eq!(b.selected(), 0);
        assert_eq!(ids(b.submit(&targets).unwrap()), [2]);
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
    fn a_send_is_handed_to_the_history_once_unless_excluded() {
        let targets = [target(1, false), target(2, false)];
        let mut b = Broadcast {
            remembered: BTreeSet::from([1, 2]),
            ..Default::default()
        };
        b.toggle(1, &targets);
        b.toggle(2, &targets);
        paste(&mut b, "export TOKEN=x");
        b.set_unrecorded(true);
        let send = b.submit(&targets).unwrap();
        assert!(
            b.deliver(send, true, String::new(), 0, |_| Outcome::Queued)
                .is_none()
        );
        let last = b.last.as_ref().unwrap();
        assert!(last.command.is_empty(), "no copy of the text is kept");
        assert_eq!(last.targets.len(), 2);
        paste(&mut b, "ls");
        let send = b.submit(&targets).unwrap();
        assert!(
            b.deliver(send, false, String::new(), 0, |_| Outcome::Queued)
                .is_none(),
            "recording is off"
        );
        assert!(b.last.as_ref().unwrap().command.is_empty());

        // The choice is for one send.
        paste(&mut b, "uptime");
        let send = b.submit(&targets).unwrap();
        let entry = b
            .deliver(send, true, String::new(), 7, |_| Outcome::Queued)
            .unwrap();
        assert_eq!((entry.command.as_str(), entry.sent_at), ("uptime", 7));
        assert!(entry.broadcast);
    }

    #[test]
    fn a_command_from_the_history_has_no_destination() {
        let targets = [target(1, false), target(2, false)];
        let mut b = Broadcast::default();
        b.toggle(1, &targets);
        b.prepare("uptime".into(), Destination::Nobody);
        assert!(!b.has_destinations());
        assert!(b.submit(&targets).is_none());
        b.address(targets[1].clone());
        assert_eq!(b.submit(&targets).unwrap().targets[0].id, 2);
    }
}
