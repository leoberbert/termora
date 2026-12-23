// SPDX-License-Identifier: GPL-3.0-only

//! Sent commands: list in the side panel, details in the bottom panel.
//!
//! Nothing here sends. Using an entry again is a [`Request`] that the
//! application turns into a draft without destinations.

use super::{Entry, Filter, Outcome, Place, Retention, store};
use crate::{
    access::{self},
    design, fl,
    sessions::store::{Store, StoreError},
    tree_view::{
        self, Cursor, MenuEntry, Nav, SECTION_ALL, Step, empty_state, icon_action, muted_color,
        with_menu,
    },
};
use cosmic::{
    Element, Task,
    iced::{Alignment, Color, Length, widget::text::Wrapping, window},
    widget,
};
use std::collections::{BTreeSet, HashSet};

const LIST_ID: &str = "history-list";
/// Entries drawn at once; the list grows on request.
const PAGE: usize = 100;
/// Fixed heights, so the highlighted entry can be scrolled into view.
const ROW: f32 = 52.0;
const DAY: f32 = 24.0;

type AppTask = Task<cosmic::Action<crate::Message>>;

/// The two lists of the History view.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tab {
    #[default]
    Connections,
    Commands,
}

#[derive(Clone, Debug)]
pub enum Message {
    Loaded(Result<store::Loaded, StoreError>),
    Recorded(Result<(), StoreError>),
    Deleted(Result<usize, StoreError>),
    ShowTab(Tab),
    Search(String),
    FieldFocus,
    Place(usize),
    Outcome(usize),
    ClearFilters,
    ShowMore,
    Select(i64),
    /// Back to the list in the bottom panel.
    Unselect,
    Nav(Nav),
    Scrolled(cosmic::iced::widget::scrollable::Viewport),
    Surface(cosmic::surface::Action<Message>),
    /// The context menu of a row, asked for with the keyboard.
    Actions(Option<widget::Id>, Vec<(String, Message)>),
    /// Turn recording on.
    Enable,
    Copy(i64),
    Prepare(i64),
    Save(i64),
    AskDelete(i64),
    AskClear,
    Confirm,
    Cancel,
}

/// What the panel asks the application to do. None of these sends anything.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Request {
    Enable,
    ShowDetails,
    /// Put the command in the composer, with no destination.
    Prepare(String),
    /// Open the library editor with the command filled in.
    Save(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Question {
    Delete(i64),
    Clear,
}

#[derive(Default)]
pub struct HistoryPanel {
    /// Set on first use, so an unused history costs nothing.
    store: Option<Store>,
    tab: Tab,
    /// Newest first.
    entries: Vec<Entry>,
    today: String,
    yesterday: String,
    loaded: bool,
    error: Option<String>,
    /// Result of the last deletion.
    notice: Option<String>,
    filter: Filter,
    /// Destination choices, from the entries.
    places: Vec<Place>,
    /// Entries that match the filter; `view` runs on every frame.
    shown: Vec<usize>,
    limit: usize,
    selected: Option<i64>,
    question: Option<Question>,
    focus: bool,
    viewport: (f32, f32),
}

impl HistoryPanel {
    pub fn started(&self) -> bool {
        self.store.is_some()
    }

    /// Opens the history and drops what is past the retention.
    pub fn start(&mut self, store: Store, retention: Retention) -> AppTask {
        self.limit = PAGE;
        self.store = Some(store);
        self.prune(retention)
    }

    /// Applies a retention now, e.g. after it was shortened.
    pub fn prune(&self, retention: Retention) -> AppTask {
        self.run(Message::Loaded, move |c| {
            store::prune(c, retention)?;
            store::load(c)
        })
    }

    /// Stores a send. A failure is shown and nothing else happens: the
    /// command itself was already handled.
    pub fn record(&self, entry: Entry, retention: Retention) -> AppTask {
        self.run(Message::Recorded, move |c| {
            store::record(c, &entry, retention)
        })
    }

    fn run<T: Send + 'static>(
        &self,
        done: fn(Result<T, StoreError>) -> Message,
        work: impl FnOnce(&mut rusqlite::Connection) -> Result<T, StoreError> + Send + 'static,
    ) -> AppTask {
        let Some(store) = &self.store else {
            return Task::none();
        };
        let work = store.run(work);
        cosmic::task::future(async move { crate::Message::History(done(work.await)) })
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    /// Whether navigation keys belong to the list (while its view is shown).
    pub fn focused(&self) -> bool {
        self.focus && self.tab == Tab::Commands && self.question.is_none()
    }

    pub fn blur(&mut self) {
        self.focus = false;
    }

    pub fn asking(&self) -> bool {
        self.question.is_some()
    }

    pub fn cancel(&mut self) -> bool {
        self.question.take().is_some()
    }

    fn entry(&self, id: i64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn refresh(&mut self) {
        let names: BTreeSet<&String> = self
            .entries
            .iter()
            .flat_map(|e| &e.targets)
            .filter(|t| !t.host.is_empty())
            .map(|t| &t.name)
            .collect();
        self.places = [Place::Any, Place::Production, Place::Local]
            .into_iter()
            .chain(names.into_iter().cloned().map(Place::Named))
            .collect();
        if !self.places.contains(&self.filter.place) {
            self.filter.place = Place::Any;
        }
        self.apply_filter();
    }

    fn filtered(&mut self) {
        self.limit = PAGE;
        self.apply_filter();
    }

    /// The details follow the list: an entry it no longer shows is not kept
    /// selected, or its actions would apply to something else than what the
    /// user is looking at. Nothing is selected in its place.
    fn apply_filter(&mut self) {
        self.shown = self.filter.apply(&self.entries);
        if let Some(id) = self.selected
            && !self.shown.iter().any(|i| self.entries[*i].id == id)
        {
            self.selected = None;
        }
    }

    /// Entries on screen, after filter and page.
    fn visible(&self) -> impl Iterator<Item = &Entry> {
        self.shown
            .iter()
            .take(self.limit)
            .map(|i| &self.entries[*i])
    }

    fn navigate(&mut self, nav: Nav) -> (AppTask, Option<Request>) {
        let cursor = |id: i64| Cursor {
            section: SECTION_ALL,
            folder: false,
            id: id.to_string(),
        };
        let items: Vec<Cursor> = self.visible().map(|e| cursor(e.id)).collect();
        let current = self.selected.map(cursor);
        let step = tree_view::step(nav, &items, current.as_ref(), &HashSet::new(), |_| None);
        match (step, self.selected) {
            (Step::Move(index), _) => {
                let mut top = 0.0;
                let mut day = "";
                let mut id = 0;
                for entry in self.visible().take(index + 1) {
                    if entry.day != day {
                        top += DAY;
                        day = &entry.day;
                    }
                    top += ROW;
                    id = entry.id;
                }
                top -= ROW;
                self.selected = Some(id);
                let (offset, height) = self.viewport;
                let y = if top < offset {
                    top
                } else if height > 0.0 && top + ROW > offset + height {
                    top + ROW - height
                } else {
                    return (Task::none(), None);
                };
                let task = cosmic::iced::widget::scrollable::scroll_to(
                    widget::Id::new(LIST_ID),
                    cosmic::iced::widget::scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(y),
                    },
                );
                (task, None)
            }
            (Step::Open, Some(id)) => self.update(Message::Prepare(id)),
            _ => (Task::none(), None),
        }
    }

    pub fn update(&mut self, message: Message) -> (AppTask, Option<Request>) {
        match message {
            Message::Loaded(Ok(loaded)) => {
                self.loaded = true;
                self.error = None;
                self.entries = loaded.entries;
                self.today = loaded.today;
                self.yesterday = loaded.yesterday;
                self.refresh();
            }
            Message::Recorded(Ok(())) => {
                self.notice = None;
                return (self.run(Message::Loaded, |c| store::load(c)), None);
            }
            Message::Deleted(Ok(count)) => {
                self.notice = Some(fl!("history-removed", count = count));
                return (self.run(Message::Loaded, |c| store::load(c)), None);
            }
            Message::Loaded(Err(error))
            | Message::Recorded(Err(error))
            | Message::Deleted(Err(error)) => {
                // Database messages do not include the command.
                self.error = Some(fl!("history-error", error = error.to_string()));
            }
            Message::ShowTab(tab) => self.tab = tab,
            Message::Search(text) => {
                self.filter.text = text;
                self.filtered();
            }
            Message::Place(index) => {
                self.filter.place = self.places.get(index).cloned().unwrap_or_default();
                self.filtered();
            }
            Message::Outcome(index) => {
                self.filter.outcome = index
                    .checked_sub(1)
                    .and_then(|i| Outcome::ALL.get(i).copied());
                self.filtered();
            }
            Message::ClearFilters => {
                self.filter = Filter::default();
                self.filtered();
            }
            Message::ShowMore => self.limit += PAGE,
            Message::Select(id) => {
                self.selected = Some(id);
                self.focus = true;
                return (Task::none(), Some(Request::ShowDetails));
            }
            Message::Unselect => self.selected = None,
            Message::Nav(nav) => return self.navigate(nav),
            Message::Scrolled(viewport) => {
                self.viewport = (viewport.absolute_offset().y, viewport.bounds().height);
            }
            // Handled by the application.
            Message::FieldFocus | Message::Surface(_) | Message::Actions(..) => {}
            Message::Enable => return (Task::none(), Some(Request::Enable)),
            Message::Copy(id) => {
                if let Some(entry) = self.entry(id) {
                    return (cosmic::iced::clipboard::write(entry.command.clone()), None);
                }
            }
            Message::Prepare(id) => {
                self.focus = false;
                let request = self.entry(id).map(|e| Request::Prepare(e.command.clone()));
                return (Task::none(), request);
            }
            Message::Save(id) => {
                self.focus = false;
                let request = self.entry(id).map(|e| Request::Save(e.command.clone()));
                return (Task::none(), request);
            }
            Message::AskDelete(id) => {
                self.question = self.entry(id).map(|_| Question::Delete(id));
            }
            Message::AskClear => self.question = Some(Question::Clear),
            Message::Cancel => self.question = None,
            Message::Confirm => {
                let task = match self.question.take() {
                    Some(Question::Delete(id)) => {
                        self.run(Message::Deleted, move |c| store::delete(c, id))
                    }
                    Some(Question::Clear) => self.run(Message::Deleted, store::clear),
                    None => Task::none(),
                };
                return (task, None);
            }
        }
        (Task::none(), None)
    }

    /// Title and tabs of the History view.
    pub fn header(&self) -> Element<'_, Message> {
        let tab = |label: String, tab: Tab| {
            let active = self.tab == tab;
            let text = widget::text::body(label);
            widget::button::custom(if active {
                text.font(cosmic::font::semibold())
            } else {
                text
            })
            .on_press(Message::ShowTab(tab))
            .class(design::list_row(active))
            .padding([4, 10])
        };
        widget::column::with_capacity(2)
            .push(
                widget::container(widget::text::heading(fl!("history-title")))
                    .center_y(Length::Fixed(32.0)),
            )
            .push(
                widget::row::with_capacity(2)
                    .push(tab(fl!("history-tab-connections"), Tab::Connections))
                    .push(tab(fl!("history-tab-commands"), Tab::Commands))
                    .spacing(4),
            )
            .spacing(8)
            .into()
    }

    /// Side panel list. `recording` is the setting.
    pub fn list(
        &self,
        recording: bool,
        width: f32,
        window_id: Option<window::Id>,
    ) -> Element<'_, Message> {
        let mut column = widget::column::with_capacity(6).spacing(8);
        if let Some(error) = &self.error {
            column = column.push(colored(error.clone(), design::error_text()));
        }
        if !recording {
            column = column.push(offer());
        }
        if let Some(notice) = &self.notice {
            column = column.push(muted(notice.clone()));
        }
        if self.entries.is_empty() {
            if self.loaded && recording {
                column = column.push(empty_state(
                    "document-open-recent-symbolic",
                    fl!("history-commands-empty"),
                ));
            }
            return column.into();
        }

        let mut search = widget::search_input(fl!("history-search"), &self.filter.text)
            .on_input(Message::Search)
            .on_focus(Message::FieldFocus);
        if !self.filter.text.is_empty() {
            search = search.on_clear(Message::Search(String::new()));
        }
        let place = self.places.iter().position(|p| *p == self.filter.place);
        let outcome = self
            .filter
            .outcome
            .and_then(|o| Outcome::ALL.iter().position(|x| *x == o))
            .map_or(0, |i| i + 1);
        let places: Vec<String> = self
            .places
            .iter()
            .map(|p| match p {
                Place::Any => fl!("history-filter-destination"),
                Place::Production => fl!("sessions-production-badge"),
                Place::Local => fl!("composer-local-terminal"),
                Place::Named(name) => name.clone(),
            })
            .collect();
        let outcomes: Vec<String> = std::iter::once(fl!("history-filter-outcome"))
            .chain(Outcome::ALL.map(outcome_label))
            .collect();
        let places = access::dropdown(places, place, Length::Fill, Message::Place);
        let outcomes = access::dropdown(outcomes, Some(outcome), Length::Fill, Message::Outcome);
        // Side by side the labels do not fit the narrowest panels.
        let filters: Element<'_, Message> = if width < 230.0 {
            widget::column::with_capacity(2)
                .push(places)
                .push(outcomes)
                .into()
        } else {
            widget::row::with_capacity(2)
                .push(places)
                .push(outcomes)
                .spacing(4)
                .into()
        };
        column = column.push(search).push(filters);
        if !self.filter.is_empty() {
            column = column.push(
                widget::button::text(fl!("history-clear-filters"))
                    .on_press(Message::ClearFilters)
                    .padding([0, 8]),
            );
        }

        let mut list = widget::column::with_capacity(self.shown.len().min(self.limit) + 8);
        let mut day = "";
        for entry in self.visible() {
            if entry.day != day {
                day = &entry.day;
                list = list.push(
                    widget::container(
                        widget::text::caption_heading(self.day_label(day))
                            .class(cosmic::theme::Text::Color(muted_color())),
                    )
                    .padding([0, 6])
                    .center_y(Length::Fixed(DAY)),
                );
            }
            list = list.push(self.row(entry, width, window_id));
        }
        if self.shown.is_empty() {
            list = list.push(muted(fl!("history-no-match")));
        }
        if self.shown.len() > self.limit {
            list = list.push(widget::button::text(fl!("history-more")).on_press(Message::ShowMore));
        }
        column
            .push(
                widget::scrollable(list.padding([0, 10, 0, 0]))
                    .id(widget::Id::new(LIST_ID))
                    .on_scroll(Message::Scrolled)
                    .height(Length::Fill),
            )
            .push(
                widget::row::with_capacity(2)
                    .push(
                        widget::container(muted(if self.filter.is_empty() {
                            fl!("history-count", count = self.entries.len())
                        } else {
                            fl!(
                                "history-count-filtered",
                                shown = self.shown.len(),
                                count = self.entries.len()
                            )
                        }))
                        .width(Length::Fill),
                    )
                    .push(icon_action(
                        "edit-delete-symbolic",
                        fl!("history-clear-commands"),
                        Message::AskClear,
                    ))
                    .align_y(Alignment::Center)
                    .padding([0, 0, 4, 0]),
            )
            .into()
    }

    fn day_label(&self, day: &str) -> String {
        day_label(day, &self.today, &self.yesterday)
    }

    fn row<'a>(
        &self,
        entry: &Entry,
        width: f32,
        window_id: Option<window::Id>,
    ) -> Element<'a, Message> {
        // Row and panel padding take about 50 px; the 13 px monospaced font is
        // under 8 px wide.
        let fit = (((width - 50.0) / 7.9) as usize).max(8);
        let mut shown: String = entry.command.chars().take(fit).collect();
        if shown.len() < entry.command.len() {
            shown.pop();
            shown.push('…');
        }
        let id = entry.id;
        // The seconds matter in the details, not here.
        let time = entry.time.get(..5).unwrap_or(&entry.time);
        let destination = if entry.targets.len() > 2 {
            fl!("history-destinations", count = entry.targets.len())
        } else {
            entry.names()
        };
        let mut second = widget::row::with_capacity(3)
            .push(
                widget::container(
                    widget::text::caption(format!("{time} · {destination}"))
                        .wrapping(Wrapping::None)
                        .class(cosmic::theme::Text::Color(muted_color())),
                )
                .width(Length::Fill)
                .clip(true),
            )
            .spacing(6)
            .align_y(Alignment::Center);
        if entry.production() {
            second = second.push(badge());
        }
        // Only what went wrong needs attention in the list.
        if entry.count(Outcome::Queued) < entry.targets.len() {
            for outcome in Outcome::ALL {
                let count = entry.count(outcome);
                // Narrow panels keep the problems only.
                if count > 0 && (width >= 280.0 || outcome != Outcome::Queued) {
                    let (symbol, _, color) = outcome_style(outcome);
                    second = second.push(colored(format!("{symbol} {count}"), color));
                }
            }
        }
        let content = widget::column::with_capacity(2)
            .push(
                widget::container(
                    widget::text::monotext(shown)
                        .size(13)
                        .font(cosmic::iced::Font {
                            // Selected entries are bold, like in the trees.
                            weight: if self.selected == Some(id) {
                                cosmic::iced::font::Weight::Bold
                            } else {
                                cosmic::iced::font::Weight::Normal
                            },
                            ..cosmic::font::mono()
                        })
                        .wrapping(Wrapping::None),
                )
                .width(Length::Fill)
                .clip(true),
            )
            .push(second)
            .spacing(2);
        let button = widget::button::custom(content)
            .on_press(Message::Select(id))
            .class(design::list_row(self.selected == Some(id)))
            .padding([6, 8])
            .height(Length::Fixed(ROW))
            .width(Length::Fill);
        let command =
            design::truncate_middle(&entry.command, 80).unwrap_or_else(|| entry.command.clone());
        let row = widget::tooltip(
            button,
            widget::text::caption(format!(
                "{command}\n{}\n{}",
                design::truncate_middle(&entry.names(), 80).unwrap_or_else(|| entry.names()),
                totals(entry)
            )),
            widget::tooltip::Position::Right,
        );
        let menu: Vec<MenuEntry<Message>> = vec![
            Some((
                "mail-send-symbolic",
                fl!("history-prepare"),
                Message::Prepare(id),
            )),
            Some((
                "edit-copy-symbolic",
                fl!("commands-copy"),
                Message::Copy(id),
            )),
            Some((
                "utilities-terminal-symbolic",
                fl!("history-save"),
                Message::Save(id),
            )),
            None,
            Some((
                "edit-delete-symbolic",
                fl!("sessions-delete"),
                Message::AskDelete(id),
            )),
        ];
        with_menu(
            row.into(),
            false,
            menu,
            window_id,
            Message::Surface,
            Message::Actions,
        )
    }

    /// Bottom panel: the selected entry, or the most recent ones.
    pub fn details(&self, recording: bool, width: f32, height: f32) -> Element<'_, Message> {
        match self.selected.and_then(|id| self.entry(id)) {
            Some(entry) => self.entry_details(entry, width, height),
            None => self.recent(recording),
        }
    }

    fn recent(&self, recording: bool) -> Element<'_, Message> {
        let mut column = widget::column::with_capacity(PAGE + 2).spacing(2);
        if let Some(error) = &self.error {
            column = column.push(colored(error.clone(), design::error_text()));
        }
        if !recording {
            column = column.push(offer());
        }
        if self.entries.is_empty() {
            if recording {
                column = column.push(muted(fl!("history-commands-empty")));
            }
            return column.into();
        }
        // The same entries as the side list, whose filter may be out of sight.
        if !self.filter.is_empty() {
            column = column.push(
                widget::row::with_capacity(2)
                    .push(muted(fl!(
                        "history-count-filtered",
                        shown = self.shown.len(),
                        count = self.entries.len()
                    )))
                    .push(
                        widget::button::text(fl!("history-clear-filters"))
                            .on_press(Message::ClearFilters),
                    )
                    .spacing(8)
                    .align_y(Alignment::Center),
            );
            if self.shown.is_empty() {
                column = column.push(muted(fl!("history-no-match")));
            }
        }
        for entry in self.shown.iter().take(PAGE).map(|i| &self.entries[*i]) {
            let when = if entry.day == self.today {
                entry.time.clone()
            } else {
                format!("{} {}", self.day_label(&entry.day), entry.time)
            };
            column = column.push(
                widget::button::custom(line(entry, when))
                    .on_press(Message::Select(entry.id))
                    .class(design::list_row(false))
                    .padding([5, 8])
                    .width(Length::Fill),
            );
        }
        widget::scrollable(column.padding([0, 10, 0, 0]))
            .height(Length::Fill)
            .into()
    }

    fn entry_details<'a>(
        &'a self,
        entry: &'a Entry,
        width: f32,
        height: f32,
    ) -> Element<'a, Message> {
        let id = entry.id;
        let wide = width >= 640.0;
        let tall = height >= 200.0;
        let title = widget::row::with_capacity(3)
            .push(icon_action(
                "go-previous-symbolic",
                fl!("history-back"),
                Message::Unselect,
            ))
            .push(widget::text::heading(format!(
                "{} {}",
                self.day_label(&entry.day),
                entry.time
            )))
            .push(muted(if entry.broadcast {
                fl!("broadcast-title")
            } else {
                fl!("history-single")
            }))
            .spacing(8)
            .align_y(Alignment::Center);

        // Destinations can be many: everything above the actions scrolls.
        let mut body = widget::column::with_capacity(entry.targets.len() + 3)
            .push(
                widget::container(
                    widget::text::monotext(entry.command.clone())
                        .size(14)
                        .wrapping(Wrapping::WordOrGlyph),
                )
                .padding([8, 10])
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(design::table_header_style)),
            )
            .spacing(6);
        body = body.push(
            widget::text::caption_heading(fl!("history-original"))
                .class(cosmic::theme::Text::Color(muted_color())),
        );
        for target in &entry.targets {
            let (symbol, text, color) = outcome_style(target.outcome);
            let mut row = widget::row::with_capacity(4)
                .push(widget::text::body(target.name.clone()).wrapping(Wrapping::None))
                .spacing(8)
                .align_y(Alignment::Center);
            if target.production {
                row = row.push(badge());
            }
            let place = match target.port {
                _ if target.host.is_empty() => target.details.clone(),
                Some(port) if !target.user.is_empty() => {
                    format!("{}@{}:{port}", target.user, target.host)
                }
                None if !target.user.is_empty() => format!("{}@{}", target.user, target.host),
                Some(port) => format!("{}:{port}", target.host),
                None => target.host.clone(),
            };
            body = body.push(
                row.push(
                    widget::container(
                        widget::text::caption(place)
                            .wrapping(Wrapping::None)
                            .class(cosmic::theme::Text::Color(muted_color())),
                    )
                    .width(Length::Fill)
                    .clip(true),
                )
                .push(colored(format!("{symbol} {text}"), color)),
            );
        }
        let note = muted(fl!("history-note"));
        // Always in view when there is room for it.
        let note = if tall {
            Some(note)
        } else {
            body = body.push(note);
            None
        };

        let mut actions = widget::row::with_capacity(5)
            .spacing(8)
            .align_y(Alignment::Center);
        for (icon, label, message) in [
            (
                "edit-copy-symbolic",
                fl!("commands-copy"),
                Message::Copy(id),
            ),
            (
                "utilities-terminal-symbolic",
                fl!("history-save"),
                Message::Save(id),
            ),
            (
                "edit-delete-symbolic",
                fl!("sessions-delete"),
                Message::AskDelete(id),
            ),
        ] {
            actions = actions.push(if wide {
                Element::from(widget::button::standard(label).on_press(message))
            } else {
                icon_action(icon, label, message)
            });
        }
        actions = actions
            .push(widget::Space::new().width(Length::Fill).height(1))
            .push(widget::button::suggested(fl!("history-prepare")).on_press(Message::Prepare(id)));
        widget::column::with_capacity(3)
            .push(title)
            .push(
                widget::container(widget::scrollable(body.padding([0, 12, 0, 0])))
                    .max_height((height - if tall { 150.0 } else { 116.0 }).max(40.0)),
            )
            .push_maybe(note)
            .push(actions)
            .spacing(6)
            .into()
    }

    pub fn dialog(&self) -> Option<Element<'_, Message>> {
        let (title, body, action) = match self.question? {
            Question::Delete(id) => (
                fl!("history-delete-title"),
                fl!(
                    "history-delete-body",
                    command = self.entry(id).map_or_else(String::new, |e| {
                        design::truncate_middle(&e.command, 80).unwrap_or_else(|| e.command.clone())
                    })
                ),
                fl!("sessions-delete"),
            ),
            Question::Clear => (
                fl!("history-clear-title"),
                fl!("history-clear-body", count = self.entries.len()),
                fl!("history-clear"),
            ),
        };
        Some(
            widget::dialog()
                .title(title)
                .body(body)
                .secondary_action(widget::button::standard(fl!("cancel")).on_press(Message::Cancel))
                .primary_action(widget::button::destructive(action).on_press(Message::Confirm))
                .into(),
        )
    }
}

fn offer<'a>() -> Element<'a, Message> {
    widget::container(
        widget::column::with_capacity(2)
            .push(widget::text::caption(fl!("history-offer")))
            .push(widget::button::standard(fl!("history-enable")).on_press(Message::Enable))
            .spacing(8),
    )
    .padding(10)
    .width(Length::Fill)
    .class(cosmic::theme::Container::custom(
        design::notice_neutral_style,
    ))
    .into()
}

fn colored<'a, M: 'static>(text: String, color: Color) -> Element<'a, M> {
    widget::text::caption(text)
        .class(cosmic::theme::Text::Color(color))
        .into()
}

fn muted<'a, M: 'static>(text: String) -> Element<'a, M> {
    colored(text, muted_color())
}

fn badge<'a, M: 'static>() -> Element<'a, M> {
    widget::container(widget::text::caption_heading(fl!("sessions-production-badge")).size(10))
        .padding([0, 5])
        .class(cosmic::theme::Container::custom(design::badge_style))
        .into()
}

fn outcome_label(outcome: Outcome) -> String {
    match outcome {
        Outcome::Queued => fl!("broadcast-queued"),
        Outcome::Failed => fl!("broadcast-failed"),
        Outcome::Skipped => fl!("broadcast-skipped"),
    }
}

/// Symbol, name and color: the state never depends on color alone.
fn outcome_style(outcome: Outcome) -> (&'static str, String, Color) {
    let (symbol, color) = match outcome {
        Outcome::Queued => ("✓", design::success_text()),
        Outcome::Failed => ("✗", design::error_text()),
        Outcome::Skipped => ("–", design::warning_text()),
    };
    (symbol, outcome_label(outcome), color)
}

/// Counts by result, without the ones that are zero.
fn totals(entry: &Entry) -> String {
    let [queued, failed, skipped] = Outcome::ALL.map(|o| entry.count(o));
    let mut parts = Vec::with_capacity(3);
    if queued > 0 {
        parts.push(fl!("broadcast-total-queued", count = queued));
    }
    if failed > 0 {
        parts.push(fl!("broadcast-total-failed", count = failed));
    }
    if skipped > 0 {
        parts.push(fl!("broadcast-total-skipped", count = skipped));
    }
    parts.join(" · ")
}

/// Time, command (one clipped line) and totals.
pub fn line<'a, M: 'static>(entry: &Entry, when: String) -> Element<'a, M> {
    // A send the user asked not to record keeps no text, not even in memory.
    let command: Element<'a, M> = if entry.command.is_empty() {
        muted(fl!("history-not-recorded"))
    } else {
        widget::text::monotext(entry.command.clone())
            .size(13)
            .wrapping(Wrapping::None)
            .into()
    };
    widget::row::with_capacity(3)
        .push(muted(when))
        .push(widget::container(command).width(Length::Fill).clip(true))
        .push(muted(totals(entry)))
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
}

/// One item per destination: name, symbol and state in words.
pub fn results<'a, M: Clone + 'static>(entry: &Entry) -> Element<'a, M> {
    let items = entry
        .targets
        .iter()
        .map(|target| {
            let (symbol, text, color) = outcome_style(target.outcome);
            widget::row::with_capacity(2)
                .push(widget::text::caption(target.name.clone()))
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

/// Heading of a day (`YYYY-MM-DD`) in a history list.
pub fn day_label(day: &str, today: &str, yesterday: &str) -> String {
    if day == today {
        return fl!("history-today");
    }
    if day == yesterday {
        return fl!("history-yesterday");
    }
    let mut parts = day.splitn(3, '-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(year), Some(month), Some(date)) => {
            fl!("history-date", year = year, month = month, day = date)
        }
        _ => day.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{super::sample, *};

    fn panel() -> HistoryPanel {
        let mut panel = HistoryPanel {
            limit: PAGE,
            tab: Tab::Commands,
            ..HistoryPanel::default()
        };
        let entry = |id, command: &str| Entry {
            id,
            ..sample(command, &[("web-01", true, Outcome::Queued)])
        };
        let _ = panel.update(Message::Loaded(Ok(store::Loaded {
            entries: vec![entry(3, "uptime"), entry(2, "df -h"), entry(1, "free -h")],
            ..store::Loaded::default()
        })));
        panel
    }

    #[test]
    fn only_prepare_and_enter_ask_for_the_composer() {
        let mut p = panel();
        assert_eq!(p.update(Message::Select(3)).1, Some(Request::ShowDetails));
        for message in [
            Message::Nav(Nav::Down),
            Message::Search("df".into()),
            Message::Outcome(1),
            Message::AskDelete(2),
            Message::Cancel,
        ] {
            assert_eq!(p.update(message).1, None);
        }
        assert_eq!(p.selected, Some(2));
        let prepared = Some(Request::Prepare("df -h".into()));
        assert_eq!(p.update(Message::Nav(Nav::Enter)).1, prepared);
        assert_eq!(p.update(Message::Prepare(2)).1, prepared);
    }

    #[test]
    fn an_entry_hidden_by_the_filter_is_not_acted_on() {
        let mut p = panel();
        let _ = p.update(Message::Select(3));
        let _ = p.update(Message::Search("up".into()));
        assert_eq!(p.selected, Some(3), "still listed");
        let _ = p.update(Message::Search("df".into()));
        assert_eq!(p.selected, None, "and nothing takes its place");
        let _ = p.update(Message::ClearFilters);
        assert_eq!((p.selected, p.shown.len()), (None, 3));
    }

    #[test]
    fn an_entry_that_expired_is_not_kept_selected_or_filtered() {
        let mut p = panel();
        let _ = p.update(Message::Select(1));
        let _ = p.update(Message::Place(3));
        assert_eq!(p.filter.place, Place::Named("web-01".into()));
        let _ = p.update(Message::Loaded(Ok(store::Loaded {
            entries: vec![sample("ls", &[("local", false, Outcome::Queued)])],
            ..store::Loaded::default()
        })));
        assert_eq!(p.selected, None);
        assert_eq!(p.filter.place, Place::Any);
        assert_eq!(p.shown, [0]);
    }
}
