// SPDX-License-Identifier: GPL-3.0-only

//! Command library: side panel tree, editor and details.
//!
//! The panel never writes to a terminal. Using a command is a [`Request`] the
//! application turns into a draft in the shared composer.

use super::{CommandDraft, DESCRIPTION_LIMIT, Library, NAME_LIMIT, check, store};
use crate::{
    access::{self, Kind, access},
    design, fl,
    sessions::{
        Row, folder_path, folder_subtree, name_order,
        panel::View,
        store::{Store, StoreError},
        tree_rows,
    },
    tree_view::{
        self, Cursor, DOUBLE_CLICK, MenuEntry, Nav, RowStyle, SECTION_ALL, SECTION_FAVORITES, Step,
        icon_action, muted_color, muted_icon, name_label,
    },
};
use cosmic::{
    Element, Task,
    iced::{Alignment, Length, widget::text::Wrapping, window},
    widget::{
        self,
        text_editor::{Action, Binding, Content, KeyPress, TextEditor},
    },
};
use std::{collections::HashSet, sync::LazyLock, time::Instant};

const TREE_ID: &str = "commands-tree";

type AppTask = Task<cosmic::Action<crate::Message>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    Name,
    Description,
}

#[derive(Clone, Debug)]
pub enum Message {
    Loaded(Result<Library, StoreError>),
    /// A change finished; the id is the command to highlight.
    Saved(Result<Option<String>, StoreError>),
    Filter(String),
    FieldFocus,
    ToggleFolder(String),
    ToggleSection(&'static str),
    /// Click on a command: selects it and shows its details; a second click
    /// prepares it for the active terminal.
    Select(&'static str, String),
    Nav(Nav),
    Scrolled(cosmic::iced::widget::scrollable::Viewport),
    Surface(cosmic::surface::Action<Message>),
    /// The context menu of a row, asked for with the keyboard.
    Actions(Option<widget::Id>, Vec<(String, Message)>),
    New(Option<String>),
    /// New command with the text filled in.
    NewFrom(String),
    NewFolder(Option<String>),
    Edit(String),
    EditFolder(String),
    Duplicate(String),
    ToggleFavorite(String),
    AskMove(String),
    AskDelete {
        folder: bool,
        id: String,
    },
    AddExamples,
    Copy(String),
    PrepareTerminal(String),
    PrepareBroadcast(String),
    Input(Field, String),
    Command(Action),
    Favorite(bool),
    Parent(usize),
    Save,
    Cancel,
    KeepEditing,
    ConfirmDelete,
}

/// What the panel asks the application to do. None of these sends anything.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Request {
    /// Show the details in the bottom panel.
    ShowDetails,
    /// Put the command in the composer, addressed to the active terminal.
    PrepareTerminal(String),
    /// Put the command in the composer, addressed to the broadcast selection.
    PrepareBroadcast(String),
}

/// Folder choices of an editor.
struct Parents {
    ids: Vec<Option<String>>,
    labels: Vec<String>,
    chosen: usize,
}

struct Editor {
    /// `Some` when editing an existing item.
    id: Option<String>,
    folder: bool,
    name: String,
    description: String,
    command: Content<cosmic::Renderer>,
    favorite: bool,
    parents: Parents,
    /// The last save failed.
    error: Option<String>,
    dirty: bool,
    confirm_discard: bool,
    saving: bool,
}

enum Mode {
    Browse,
    Editing(Box<Editor>),
    Moving {
        id: String,
        name: String,
        parents: Parents,
    },
    Deleting {
        folder: bool,
        id: String,
        name: String,
        contents: usize,
    },
}

pub struct CommandsPanel {
    /// Set when the view is first shown, so an unused library costs nothing.
    store: Option<Store>,
    library: Library,
    loaded: bool,
    error: Option<String>,
    filter: String,
    expanded: HashSet<String>,
    collapsed: HashSet<String>,
    /// Derived from the library, filter and expansion; `view` runs on every
    /// frame, including terminal output.
    rows: Vec<Row>,
    favorites: Vec<(String, String)>,
    mode: Mode,
    selected: Option<String>,
    cursor: Option<Cursor>,
    last_click: Option<(String, Instant)>,
    tree_focus: bool,
    viewport: (f32, f32),
}

impl CommandsPanel {
    pub fn new(expanded: &[String], collapsed: &[String]) -> Self {
        Self {
            store: None,
            library: Library::default(),
            loaded: false,
            error: None,
            filter: String::new(),
            expanded: expanded.iter().cloned().collect(),
            collapsed: collapsed.iter().cloned().collect(),
            rows: Vec::new(),
            favorites: Vec::new(),
            mode: Mode::Browse,
            selected: None,
            cursor: None,
            last_click: None,
            tree_focus: false,
            viewport: (0.0, 0.0),
        }
    }

    pub fn started(&self) -> bool {
        self.store.is_some()
    }

    pub fn start(&mut self, store: Store) -> AppTask {
        self.store = Some(store);
        self.reload()
    }

    /// Expanded folders and collapsed sections, sorted, for persistence.
    pub fn tree_state(&self) -> (Vec<String>, Vec<String>) {
        let sorted = |set: &HashSet<String>| {
            let mut list: Vec<String> = set.iter().cloned().collect();
            list.sort_unstable();
            list
        };
        (sorted(&self.expanded), sorted(&self.collapsed))
    }

    /// Whether navigation keys belong to the tree (while its view is shown).
    pub fn tree_focused(&self) -> bool {
        self.tree_focus && !self.is_busy()
    }

    pub fn blur_tree(&mut self) {
        self.tree_focus = false;
    }

    /// Whether a dialog is open.
    pub fn is_busy(&self) -> bool {
        !matches!(self.mode, Mode::Browse)
    }

    /// Tells apart dialogs that take each other's place.
    pub fn dialog_name(&self) -> &'static str {
        match &self.mode {
            Mode::Editing(editor) if editor.confirm_discard => "command-discard",
            Mode::Editing(_) => "command-editor",
            _ => "command",
        }
    }

    pub fn first_field() -> widget::Id {
        static ID: LazyLock<widget::Id> = LazyLock::new(widget::Id::unique);
        ID.clone()
    }

    fn command_field() -> widget::Id {
        static ID: LazyLock<widget::Id> = LazyLock::new(widget::Id::unique);
        ID.clone()
    }

    /// Escape or Cancel. An editor with changes asks first; asking again
    /// returns to it.
    pub fn cancel_pending(&mut self) -> bool {
        match &mut self.mode {
            Mode::Browse => return false,
            Mode::Editing(editor) if editor.dirty => {
                editor.confirm_discard = !editor.confirm_discard;
                return true;
            }
            _ => {}
        }
        self.mode = Mode::Browse;
        true
    }

    fn reload(&self) -> AppTask {
        let Some(store) = &self.store else {
            return Task::none();
        };
        let work = store.run(|c| store::load(c));
        cosmic::task::future(async move { crate::Message::Commands(Message::Loaded(work.await)) })
    }

    fn mutate(
        &self,
        work: impl FnOnce(&mut rusqlite::Connection) -> Result<Option<String>, StoreError>
        + Send
        + 'static,
    ) -> AppTask {
        let Some(store) = &self.store else {
            return Task::none();
        };
        let work = store.run(work);
        cosmic::task::future(async move { crate::Message::Commands(Message::Saved(work.await)) })
    }

    fn refresh(&mut self) {
        self.rows = tree_rows(
            &self.library.folders,
            &self.library.commands,
            &self.filter,
            &self.expanded,
        );
        self.favorites = self
            .library
            .favorites()
            .into_iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
    }

    fn has_sections(&self) -> bool {
        self.filter.trim().is_empty() && !self.favorites.is_empty()
    }

    fn visible_items(&self) -> Vec<Cursor> {
        let mut items = Vec::new();
        if self.has_sections() {
            if !self.collapsed.contains(SECTION_FAVORITES) {
                items.extend(self.favorites.iter().map(|(id, _)| Cursor {
                    section: SECTION_FAVORITES,
                    folder: false,
                    id: id.clone(),
                }));
            }
            if self.collapsed.contains(SECTION_ALL) {
                return items;
            }
        }
        items.extend(self.rows.iter().map(|row| {
            let (folder, id) = match row {
                Row::Folder { id, .. } => (true, id),
                Row::Item { id, .. } => (false, id),
            };
            Cursor {
                section: SECTION_ALL,
                folder,
                id: id.clone(),
            }
        }));
        items
    }

    fn navigate(&mut self, nav: Nav) -> (AppTask, Option<Request>) {
        let items = self.visible_items();
        let step = tree_view::step(nav, &items, self.cursor.as_ref(), &self.expanded, |item| {
            if item.folder {
                self.library
                    .folder(&item.id)
                    .and_then(|f| f.parent_id.clone())
            } else if item.section == SECTION_ALL {
                self.library
                    .command(&item.id)
                    .and_then(|c| c.folder_id.clone())
            } else {
                None
            }
        });
        if let Step::Move(index) = step {
            let item = items[index].clone();
            if !item.folder {
                self.selected = Some(item.id.clone());
            }
            let headers = if self.has_sections() {
                1 + usize::from(item.section == SECTION_ALL)
            } else {
                0
            };
            self.cursor = Some(item);
            let task = match tree_view::scroll_offset(index, headers, self.viewport) {
                Some(y) => cosmic::iced::widget::scrollable::scroll_to(
                    widget::Id::new(TREE_ID),
                    cosmic::iced::widget::scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(y),
                    },
                ),
                None => Task::none(),
            };
            return (task, None);
        }
        let Some(Cursor { folder, id, .. }) = self.cursor.clone() else {
            return (Task::none(), None);
        };
        match step {
            Step::Stay | Step::Move(_) => (Task::none(), None),
            Step::Toggle => self.update(Message::ToggleFolder(id)),
            Step::Open => self.update(Message::PrepareTerminal(id)),
            Step::Rename => self.update(if folder {
                Message::EditFolder(id)
            } else {
                Message::Edit(id)
            }),
        }
    }

    /// Highlights a command and opens the folders above it.
    fn reveal(&mut self, id: &str) {
        let Some(command) = self.library.command(id) else {
            return;
        };
        let mut current = command.folder_id.as_deref();
        for _ in 0..=self.library.folders.len() {
            let Some(folder) = current.and_then(|id| self.library.folder(id)) else {
                break;
            };
            self.expanded.insert(folder.id.clone());
            current = folder.parent_id.as_deref();
        }
        self.cursor = Some(Cursor {
            section: SECTION_ALL,
            folder: false,
            id: id.to_string(),
        });
    }

    pub fn update(&mut self, message: Message) -> (AppTask, Option<Request>) {
        let task = match message {
            Message::Loaded(Ok(library)) => {
                self.loaded = true;
                self.error = None;
                self.library = library;
                // Forget expansion state of folders that no longer exist.
                self.expanded
                    .retain(|id| self.library.folders.iter().any(|f| f.id == *id));
                match self.selected.clone() {
                    Some(id) if self.library.command(&id).is_some() => {
                        if self.cursor.is_none() {
                            self.reveal(&id);
                        }
                    }
                    _ => self.selected = None,
                }
                // An editor opened before the folders were known.
                if let Mode::Editing(editor) = &self.mode {
                    let parents = self.parents(
                        editor.parents.ids[editor.parents.chosen].as_deref(),
                        editor.id.as_deref().filter(|_| editor.folder),
                    );
                    if let Mode::Editing(editor) = &mut self.mode {
                        editor.parents = parents;
                    }
                }
                self.refresh();
                Task::none()
            }
            Message::Loaded(Err(error)) => {
                self.error = Some(error.to_string());
                Task::none()
            }
            Message::Saved(Ok(id)) => {
                self.mode = Mode::Browse;
                self.error = None;
                if let Some(id) = id {
                    // Highlighted once the change is loaded.
                    self.selected = Some(id);
                    self.cursor = None;
                }
                self.reload()
            }
            Message::Saved(Err(error)) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.saving = false;
                    editor.error = Some(error.to_string());
                } else {
                    self.mode = Mode::Browse;
                    self.error = Some(error.to_string());
                }
                Task::none()
            }
            Message::Filter(filter) => {
                self.filter = filter;
                self.refresh();
                Task::none()
            }
            // Handled by the application.
            Message::FieldFocus | Message::Surface(_) | Message::Actions(..) => Task::none(),
            Message::ToggleFolder(id) => {
                self.tree_focus = true;
                self.cursor = Some(Cursor {
                    section: SECTION_ALL,
                    folder: true,
                    id: id.clone(),
                });
                if !self.expanded.remove(&id) {
                    self.expanded.insert(id);
                }
                self.refresh();
                Task::none()
            }
            Message::ToggleSection(section) => {
                if !self.collapsed.remove(section) {
                    self.collapsed.insert(section.to_string());
                }
                Task::none()
            }
            Message::Select(section, id) => {
                let now = Instant::now();
                let double = self
                    .last_click
                    .take()
                    .is_some_and(|(last, at)| last == id && now.duration_since(at) < DOUBLE_CLICK);
                self.selected = Some(id.clone());
                self.cursor = Some(Cursor {
                    section,
                    folder: false,
                    id: id.clone(),
                });
                if double {
                    return self.update(Message::PrepareTerminal(id));
                }
                self.tree_focus = true;
                self.last_click = Some((id, now));
                return (Task::none(), Some(Request::ShowDetails));
            }
            Message::Nav(nav) => return self.navigate(nav),
            Message::Scrolled(viewport) => {
                self.viewport = (viewport.absolute_offset().y, viewport.bounds().height);
                Task::none()
            }
            Message::New(folder) => {
                self.start_editor(None, false, folder);
                Task::none()
            }
            Message::NewFrom(command) => {
                self.start_editor(None, false, None);
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.command = Content::with_text(&command);
                    editor.dirty = true;
                }
                Task::none()
            }
            Message::NewFolder(parent) => {
                self.start_editor(None, true, parent);
                Task::none()
            }
            Message::Edit(id) => {
                self.start_editor(Some(id), false, None);
                Task::none()
            }
            Message::EditFolder(id) => {
                self.start_editor(Some(id), true, None);
                Task::none()
            }
            Message::Duplicate(id) => self.mutate(move |c| store::duplicate(c, &id).map(Some)),
            Message::ToggleFavorite(id) => {
                let favorite = self.library.command(&id).is_some_and(|c| !c.favorite);
                self.mutate(move |c| store::set_favorite(c, &id, favorite).map(|()| None))
            }
            Message::AskMove(id) => {
                if let Some(command) = self.library.command(&id) {
                    self.mode = Mode::Moving {
                        name: command.name.clone(),
                        parents: self.parents(command.folder_id.as_deref(), None),
                        id,
                    };
                }
                Task::none()
            }
            Message::AskDelete { folder, id } => {
                let name = if folder {
                    self.library.folder(&id).map(|f| f.name.clone())
                } else {
                    self.library.command(&id).map(|c| c.name.clone())
                };
                if let Some(name) = name {
                    let contents = if folder {
                        let inside = folder_subtree(&self.library.folders, &id);
                        self.library
                            .commands
                            .iter()
                            .filter(|c| c.folder_id.as_ref().is_some_and(|f| inside.contains(f)))
                            .count()
                    } else {
                        0
                    };
                    self.mode = Mode::Deleting {
                        folder,
                        id,
                        name,
                        contents,
                    };
                }
                Task::none()
            }
            Message::AddExamples => {
                // Only offered while the library is empty.
                if !self.library.commands.is_empty() || !self.library.folders.is_empty() {
                    return (Task::none(), None);
                }
                self.mutate(|c| store::add_all(c, &super::examples()).map(|()| None))
            }
            Message::Copy(id) => match self.library.command(&id) {
                Some(command) => cosmic::iced::clipboard::write(command.command.clone()),
                None => Task::none(),
            },
            Message::PrepareTerminal(id) => {
                self.tree_focus = false;
                let command = self.library.command(&id);
                return (
                    Task::none(),
                    command.map(|c| Request::PrepareTerminal(c.command.clone())),
                );
            }
            Message::PrepareBroadcast(id) => {
                self.tree_focus = false;
                let command = self.library.command(&id);
                return (
                    Task::none(),
                    command.map(|c| Request::PrepareBroadcast(c.command.clone())),
                );
            }
            Message::Input(field, value) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    match field {
                        Field::Name => editor.name = value,
                        Field::Description => editor.description = value,
                    }
                    editor.touched();
                }
                Task::none()
            }
            Message::Command(action) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    let edit = action.is_edit();
                    editor.command.perform(action);
                    if edit {
                        editor.touched();
                    }
                }
                Task::none()
            }
            Message::Favorite(favorite) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.favorite = favorite;
                    editor.touched();
                }
                Task::none()
            }
            Message::Parent(index) => {
                match &mut self.mode {
                    Mode::Editing(editor) => {
                        editor.parents.chosen = index;
                        editor.touched();
                    }
                    Mode::Moving { parents, .. } => parents.chosen = index,
                    _ => {}
                }
                Task::none()
            }
            Message::Save => self.save(),
            Message::Cancel => {
                if let Mode::Editing(editor) = &mut self.mode {
                    // The discard question's own button.
                    editor.dirty &= !editor.confirm_discard;
                }
                self.cancel_pending();
                Task::none()
            }
            Message::KeepEditing => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.confirm_discard = false;
                }
                Task::none()
            }
            Message::ConfirmDelete => {
                let Mode::Deleting { folder, id, .. } = &self.mode else {
                    return (Task::none(), None);
                };
                let (folder, id) = (*folder, id.clone());
                self.mode = Mode::Browse;
                self.cursor = None;
                self.mutate(move |c| {
                    if folder {
                        store::delete_folder(c, &id)?;
                    } else {
                        store::delete(c, &id)?;
                    }
                    Ok(None)
                })
            }
        };
        (task, None)
    }

    /// Folder choices with `current` selected; a folder being edited cannot
    /// go into itself.
    fn parents(&self, current: Option<&str>, editing: Option<&str>) -> Parents {
        let folders = &self.library.folders;
        let excluded = editing.map_or_else(HashSet::new, |id| folder_subtree(folders, id));
        let mut options: Vec<(String, String)> = folders
            .iter()
            .filter(|f| !excluded.contains(&f.id))
            .map(|f| (folder_path(folders, Some(&f.id)), f.id.clone()))
            .collect();
        options.sort_by(|a, b| name_order(&a.0, &b.0));
        let mut ids = vec![None];
        let mut labels = vec![fl!("commands-root")];
        for (label, id) in options {
            labels.push(label);
            ids.push(Some(id));
        }
        let chosen = ids
            .iter()
            .position(|id| id.as_deref() == current)
            .unwrap_or(0);
        Parents {
            ids,
            labels,
            chosen,
        }
    }

    fn start_editor(&mut self, id: Option<String>, folder: bool, parent: Option<String>) {
        let mut draft = CommandDraft {
            folder_id: parent,
            ..CommandDraft::default()
        };
        if let Some(id) = &id {
            if folder {
                let Some(f) = self.library.folder(id) else {
                    return;
                };
                draft.name = f.name.clone();
                draft.folder_id = f.parent_id.clone();
            } else {
                let Some(c) = self.library.command(id) else {
                    return;
                };
                draft = CommandDraft {
                    folder_id: c.folder_id.clone(),
                    name: c.name.clone(),
                    description: c.description.clone(),
                    command: c.command.clone(),
                    favorite: c.favorite,
                };
            }
        }
        let parents = self.parents(draft.folder_id.as_deref(), id.as_deref().filter(|_| folder));
        self.mode = Mode::Editing(Box::new(Editor {
            id,
            folder,
            name: draft.name,
            description: draft.description,
            command: Content::with_text(&draft.command),
            favorite: draft.favorite,
            parents,
            error: None,
            dirty: false,
            confirm_discard: false,
            saving: false,
        }));
    }

    /// Why the editor cannot be saved; `Some(None)` when a required field is
    /// just empty.
    fn problem(&self, editor: &Editor) -> Option<Option<String>> {
        let name = editor.name.trim();
        if name.chars().count() > NAME_LIMIT {
            return Some(Some(fl!("commands-problem-name", limit = NAME_LIMIT)));
        }
        if !editor.folder {
            if editor.description.trim().chars().count() > DESCRIPTION_LIMIT {
                return Some(Some(fl!(
                    "commands-problem-description",
                    limit = DESCRIPTION_LIMIT
                )));
            }
            let command = editor.command.text();
            if !command.is_empty()
                && let Some(problem) = check(&command)
            {
                return Some(Some(problem.message()));
            }
            if command.is_empty() {
                return Some(None);
            }
        }
        if name.is_empty() {
            return Some(None);
        }
        let parent = &editor.parents.ids[editor.parents.chosen];
        let taken = if editor.folder {
            self.library.folders.iter().any(|f| {
                f.parent_id == *parent && f.name == name && Some(&f.id) != editor.id.as_ref()
            })
        } else {
            self.library.commands.iter().any(|c| {
                c.folder_id == *parent && c.name == name && Some(&c.id) != editor.id.as_ref()
            })
        };
        taken.then(|| Some(fl!("commands-problem-taken")))
    }

    fn save(&mut self) -> AppTask {
        match &self.mode {
            Mode::Editing(editor) => {
                if editor.saving || self.problem(editor).is_some() {
                    return Task::none();
                }
            }
            Mode::Moving { id, parents, .. } => {
                let (id, parent) = (id.clone(), parents.ids[parents.chosen].clone());
                self.mode = Mode::Browse;
                return self.mutate(move |c| {
                    store::move_to(c, &id, parent.as_deref())?;
                    Ok(Some(id))
                });
            }
            _ => return Task::none(),
        }
        let Mode::Editing(editor) = &mut self.mode else {
            return Task::none();
        };
        editor.saving = true;
        let folder = editor.folder;
        let id = editor.id.clone();
        let draft = CommandDraft {
            folder_id: editor.parents.ids[editor.parents.chosen].clone(),
            name: editor.name.clone(),
            description: editor.description.clone(),
            command: editor.command.text(),
            favorite: editor.favorite,
        };
        self.mutate(move |c| {
            if folder {
                store::save_folder(c, id.as_deref(), draft.folder_id.as_deref(), &draft.name)?;
                Ok(None)
            } else {
                store::save(c, id.as_deref(), &draft).map(Some)
            }
        })
    }

    /// Default folder for new items: the highlighted one, or the one that
    /// holds the selected command.
    fn current_folder(&self) -> Option<String> {
        match &self.cursor {
            Some(c) if c.folder => Some(c.id.clone()),
            _ => self
                .selected
                .as_deref()
                .and_then(|id| self.library.command(id))
                .and_then(|c| c.folder_id.clone()),
        }
    }

    pub fn view(&self, width: f32, window_id: Option<window::Id>) -> Element<'_, Message> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let header = widget::row::with_capacity(3)
            .push(widget::text::heading(View::Commands.title()).width(Length::Fill))
            .push(icon_action(
                "document-new-symbolic",
                fl!("commands-new"),
                Message::New(self.current_folder()),
            ))
            .push(icon_action(
                "folder-new-symbolic",
                fl!("commands-new-folder"),
                Message::NewFolder(self.current_folder()),
            ))
            .align_y(Alignment::Center)
            .height(Length::Fixed(32.0));
        let mut search = widget::search_input(fl!("commands-search"), &self.filter)
            .on_input(Message::Filter)
            .on_focus(Message::FieldFocus);
        if !self.filter.is_empty() {
            search = search.on_clear(Message::Filter(String::new()));
        }

        let mut list = widget::column::with_capacity(self.rows.len() + 8).spacing(1);
        if let Some(error) = &self.error {
            list = list.push(widget::text::caption(error.clone()));
        } else if !self.loaded {
            list = list.push(widget::text::caption(fl!("sessions-loading")));
        }
        let sections = self.has_sections();
        if sections {
            list = list.push(self.section(
                SECTION_FAVORITES,
                fl!("sessions-favorites"),
                self.favorites.len(),
            ));
            if !self.collapsed.contains(SECTION_FAVORITES) {
                for (id, name) in &self.favorites {
                    list = list.push(self.command_row(
                        SECTION_FAVORITES,
                        id,
                        name,
                        false,
                        0,
                        width,
                        window_id,
                    ));
                }
            }
            list = list.push(self.section(
                SECTION_ALL,
                // The long label does not fit the narrowest panels.
                if width < 230.0 {
                    fl!("commands-title")
                } else {
                    fl!("commands-all")
                },
                self.library.commands.len(),
            ));
        }
        if self.rows.is_empty() && self.loaded {
            list = list.push(if self.filter.trim().is_empty() {
                empty()
            } else {
                muted(fl!("commands-no-match"))
            });
        }
        if !sections || !self.collapsed.contains(SECTION_ALL) {
            for row in &self.rows {
                list = list.push(match row {
                    Row::Folder {
                        id,
                        depth,
                        name,
                        expanded,
                        items,
                    } => self.folder_row(id, *depth, name, *expanded, *items, width, window_id),
                    Row::Item {
                        id,
                        depth,
                        name,
                        favorite,
                    } => {
                        self.command_row(SECTION_ALL, id, name, *favorite, *depth, width, window_id)
                    }
                });
            }
        }
        let mut column = widget::column::with_capacity(4)
            .push(header)
            .push(search)
            // Room on the right so the overlay scrollbar never covers counts.
            .push(
                widget::scrollable(list.padding([0, 10, 0, 0]))
                    .id(widget::Id::new(TREE_ID))
                    .on_scroll(Message::Scrolled)
                    .height(Length::Fill),
            )
            .spacing(spacing.space_xs);
        if !self.library.commands.is_empty() {
            column = column.push(
                widget::container(muted(format!(
                    "{} · {}",
                    fl!("commands-count", count = self.library.commands.len()),
                    fl!("commands-folder-count", count = self.library.folders.len())
                )))
                .padding([0, 0, 8, 0]),
            );
        }
        column.into()
    }

    fn section(&self, key: &'static str, label: String, count: usize) -> Element<'_, Message> {
        tree_view::section(
            &label,
            count,
            self.collapsed.contains(key),
            Message::ToggleSection(key),
        )
    }

    fn is_cursor(&self, section: &'static str, folder: bool, id: &str) -> bool {
        self.cursor
            .as_ref()
            .is_some_and(|c| c.section == section && c.folder == folder && c.id == id)
    }

    #[allow(clippy::too_many_arguments)]
    fn folder_row(
        &self,
        id: &str,
        depth: usize,
        name: &str,
        expanded: bool,
        items: usize,
        width: f32,
        window_id: Option<window::Id>,
    ) -> Element<'_, Message> {
        let id = id.to_string();
        let menu: Vec<MenuEntry<Message>> = vec![
            Some((
                "document-new-symbolic",
                fl!("commands-new"),
                Message::New(Some(id.clone())),
            )),
            Some((
                "folder-new-symbolic",
                fl!("commands-new-folder"),
                Message::NewFolder(Some(id.clone())),
            )),
            Some((
                "edit-symbolic",
                fl!("sessions-edit"),
                Message::EditFolder(id.clone()),
            )),
            None,
            Some((
                "edit-delete-symbolic",
                fl!("sessions-delete"),
                Message::AskDelete {
                    folder: true,
                    id: id.clone(),
                },
            )),
        ];
        let (content, cut) = tree_view::folder_content(
            name,
            depth,
            expanded,
            items,
            width,
            self.is_cursor(SECTION_ALL, true, &id),
        );
        tree_view::item(
            content,
            cut.then(|| name.to_string()),
            RowStyle {
                depth,
                selected: self.is_cursor(SECTION_ALL, true, &id),
                keyboard: self.tree_focused(),
                width,
                window_id,
            },
            Message::ToggleFolder(id),
            menu,
            Message::Surface,
            Message::Actions,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn command_row(
        &self,
        section: &'static str,
        id: &str,
        name: &str,
        favorite: bool,
        depth: usize,
        width: f32,
        window_id: Option<window::Id>,
    ) -> Element<'_, Message> {
        let command = self.library.command(id);
        let selected = self.is_cursor(section, false, id);
        let trailing = if favorite { 18.0 } else { 0.0 };
        let shown = design::truncate_middle(name, tree_view::fit(width, depth, trailing));
        let mut content = widget::row::with_capacity(4)
            .push(widget::Space::new().width(16).height(16))
            .push(muted_icon("utilities-terminal-symbolic"))
            .push(name_label(
                shown.unwrap_or_else(|| name.to_string()),
                selected,
            ))
            .spacing(6)
            .align_y(Alignment::Center);
        if favorite {
            content = content.push(crate::icon_cache::from_name("starred-symbolic").size(12));
        }
        let id = id.to_string();
        let is_favorite = command.is_some_and(|c| c.favorite);
        let menu: Vec<MenuEntry<Message>> = vec![
            Some((
                "utilities-terminal-symbolic",
                fl!("commands-prepare-terminal"),
                Message::PrepareTerminal(id.clone()),
            )),
            Some((
                View::Broadcast.icon(),
                fl!("commands-prepare-broadcast"),
                Message::PrepareBroadcast(id.clone()),
            )),
            Some((
                "edit-copy-symbolic",
                fl!("commands-copy"),
                Message::Copy(id.clone()),
            )),
            None,
            Some((
                if is_favorite {
                    "non-starred-symbolic"
                } else {
                    "starred-symbolic"
                },
                if is_favorite {
                    fl!("sessions-unfavorite")
                } else {
                    fl!("commands-favorite")
                },
                Message::ToggleFavorite(id.clone()),
            )),
            Some((
                "edit-symbolic",
                fl!("sessions-edit"),
                Message::Edit(id.clone()),
            )),
            Some((
                "edit-copy-symbolic",
                fl!("sessions-duplicate"),
                Message::Duplicate(id.clone()),
            )),
            Some((
                "folder-symbolic",
                fl!("commands-move"),
                Message::AskMove(id.clone()),
            )),
            None,
            Some((
                "edit-delete-symbolic",
                fl!("sessions-delete"),
                Message::AskDelete {
                    folder: false,
                    id: id.clone(),
                },
            )),
        ];
        let tooltip = command.map(|c| {
            format!(
                "{}\n{}",
                c.name,
                design::truncate_middle(&c.command, 80).unwrap_or_else(|| c.command.clone())
            )
        });
        tree_view::item(
            content.into(),
            tooltip,
            RowStyle {
                depth,
                selected,
                keyboard: self.tree_focused(),
                width,
                window_id,
            },
            Message::Select(section, id),
            menu,
            Message::Surface,
            Message::Actions,
        )
    }

    /// Bottom panel: the selected command, read-only. The command and the
    /// main action come first when the panel is small.
    pub fn details(&self, width: f32, height: f32) -> Element<'_, Message> {
        let Some(command) = self
            .selected
            .as_deref()
            .and_then(|id| self.library.command(id))
        else {
            return widget::container(muted(fl!("commands-none-selected")))
                .center(Length::Fill)
                .into();
        };
        let wide = width >= 640.0;
        let tall = height >= 220.0;
        let id = || command.id.clone();

        let mut title = widget::row::with_capacity(3)
            .push(
                widget::text::heading(command.name.clone())
                    .size(16)
                    .wrapping(Wrapping::None),
            )
            .spacing(8)
            .align_y(Alignment::Center);
        if command.favorite {
            title = title.push(crate::icon_cache::from_name("starred-symbolic").size(12));
        }
        let path = folder_path(&self.library.folders, command.folder_id.as_deref());
        if !path.is_empty() {
            title = title.push(
                widget::text::caption(path)
                    .wrapping(Wrapping::None)
                    .class(cosmic::theme::Text::Color(muted_color())),
            );
        }

        let mut actions = widget::row::with_capacity(5)
            .spacing(8)
            .align_y(Alignment::Center);
        if wide {
            actions = actions
                .push(
                    widget::button::standard(fl!("commands-copy-short"))
                        .on_press(Message::Copy(id())),
                )
                .push(
                    widget::button::standard(fl!("commands-edit-short"))
                        .on_press(Message::Edit(id())),
                );
        } else {
            actions = actions
                .push(icon_action(
                    "edit-copy-symbolic",
                    fl!("commands-copy"),
                    Message::Copy(id()),
                ))
                .push(icon_action(
                    "edit-symbolic",
                    fl!("sessions-edit"),
                    Message::Edit(id()),
                ));
        }
        actions = actions
            .push(widget::Space::new().width(Length::Fill).height(1))
            .push(
                widget::button::standard(if width >= 480.0 {
                    fl!("commands-prepare-broadcast")
                } else {
                    fl!("broadcast-title")
                })
                .on_press(Message::PrepareBroadcast(id())),
            )
            .push(
                widget::button::suggested(fl!("commands-prepare-terminal"))
                    .on_press(Message::PrepareTerminal(id())),
            );

        let mut column = widget::column::with_capacity(4)
            .push(
                widget::container(title)
                    .width(Length::Fill)
                    .clip(true)
                    .height(Length::Fixed(24.0)),
            )
            .spacing(6)
            .height(Length::Fill);
        if tall && !command.description.is_empty() {
            column = column.push(
                widget::container(muted(command.description.clone()))
                    .max_height(36.0)
                    .clip(true),
            );
        }
        column
            // As tall as the command; long ones wrap and scroll in the box.
            .push(
                widget::container(
                    widget::scrollable(
                        widget::container(
                            widget::text::monotext(command.command.clone())
                                .size(14)
                                .wrapping(Wrapping::WordOrGlyph),
                        )
                        .padding([8, 14, 8, 10])
                        .width(Length::Fill),
                    )
                    .height(Length::Shrink),
                )
                .width(Length::Fill)
                .max_height((height - if tall { 164.0 } else { 120.0 }).max(38.0))
                .class(cosmic::theme::Container::custom(design::table_header_style)),
            )
            .push(actions)
            .into()
    }

    pub fn dialog(&self) -> Option<Element<'_, Message>> {
        match &self.mode {
            Mode::Browse => None,
            Mode::Editing(editor) => Some(self.editor_dialog(editor)),
            Mode::Moving { name, parents, .. } => Some(
                widget::dialog()
                    .title(fl!("commands-move-title"))
                    .control(
                        widget::column::with_capacity(2)
                            .push(widget::text::body(name.clone()))
                            .push(parent_field(parents))
                            .spacing(12),
                    )
                    .width(Length::Fixed(460.0))
                    .secondary_action(cancel())
                    .primary_action(
                        widget::button::suggested(fl!("commands-move-confirm"))
                            .on_press(Message::Save),
                    )
                    .into(),
            ),
            Mode::Deleting {
                folder,
                name,
                contents,
                ..
            } => Some(
                widget::dialog()
                    .title(if *folder {
                        fl!("commands-delete-folder-title")
                    } else {
                        fl!("commands-delete-title")
                    })
                    .body(if *folder {
                        fl!(
                            "commands-delete-folder-body",
                            name = name.as_str(),
                            count = (*contents)
                        )
                    } else {
                        fl!("commands-delete-body", name = name.as_str())
                    })
                    .secondary_action(cancel())
                    .primary_action(
                        widget::button::destructive(fl!("sessions-delete"))
                            .on_press(Message::ConfirmDelete),
                    )
                    .into(),
            ),
        }
    }

    fn editor_dialog<'a>(&'a self, editor: &'a Editor) -> Element<'a, Message> {
        let title = match (editor.folder, editor.id.is_some()) {
            (false, false) => fl!("commands-new"),
            (false, true) => fl!("commands-edit-title"),
            (true, false) => fl!("commands-new-folder"),
            (true, true) => fl!("sessions-edit-folder"),
        };
        let problem = self.problem(editor);
        let mut column = widget::column::with_capacity(8)
            .push(labelled(
                fl!("sessions-name"),
                widget::text_input("", &editor.name)
                    .id(Self::first_field())
                    .on_input(|v| Message::Input(Field::Name, v))
                    .on_focus(Message::FieldFocus)
                    .into(),
            ))
            .spacing(12);
        if !editor.folder {
            column = column
                .push(labelled(
                    fl!("sessions-description"),
                    widget::text_input("", &editor.description)
                        .on_input(|v| Message::Input(Field::Description, v))
                        .on_focus(Message::FieldFocus)
                        .into(),
                ))
                .push(labelled(
                    fl!("commands-command"),
                    // A text input would silently join pasted lines; this
                    // keeps them so the problem can be shown.
                    TextEditor::new(&editor.command)
                        .context_menu(false)
                        .style(design::command_field_style)
                        .id(Self::command_field())
                        .placeholder(fl!("commands-command-placeholder"))
                        .font(cosmic::font::mono())
                        .size(14)
                        .padding([7, 10])
                        .height(Length::Fixed(56.0))
                        .key_binding(key_binding)
                        .on_action(Message::Command)
                        .into(),
                ));
        }
        column = column.push(parent_field(&editor.parents));
        if !editor.folder {
            column = column
                .push(access(
                    widget::checkbox(editor.favorite)
                        .label(fl!("commands-favorite"))
                        .on_toggle(Message::Favorite),
                    Kind::Click,
                ))
                .push(muted(fl!("commands-storage-note")));
        }
        let error = editor.error.clone().or_else(|| problem.clone().flatten());
        if let Some(error) = error {
            column = column.push(
                widget::text::caption(error)
                    .class(cosmic::theme::Text::Color(design::error_text())),
            );
        }
        let dialog = widget::dialog()
            .title(title)
            .control(column)
            .width(Length::Fixed(if editor.folder { 460.0 } else { 620.0 }));
        if editor.confirm_discard {
            return dialog
                .tertiary_action(widget::text::body(fl!("editor-discard-question")))
                .secondary_action(
                    widget::button::standard(fl!("editor-keep-editing"))
                        .on_press(Message::KeepEditing),
                )
                .primary_action(
                    widget::button::destructive(fl!("editor-discard")).on_press(Message::Cancel),
                )
                .into();
        }
        let mut save = widget::button::suggested(if editor.saving {
            fl!("editor-saving")
        } else {
            fl!("save")
        });
        if problem.is_none() && !editor.saving {
            save = save.on_press(Message::Save);
        }
        dialog
            .secondary_action(cancel())
            .primary_action(save)
            .into()
    }
}

impl Editor {
    fn touched(&mut self) {
        self.dirty = true;
        self.error = None;
    }
}

/// Enter does not break the line; Escape is left to the window.
fn key_binding(press: KeyPress) -> Option<Binding<Message>> {
    use cosmic::iced::keyboard::{Key, key::Named};
    match press.key {
        Key::Named(Named::Enter) => Some(Binding::Sequence(Vec::new())),
        Key::Named(Named::Escape) => None,
        _ => Binding::from_key_press(press),
    }
}

fn cancel<'a>() -> Element<'a, Message> {
    widget::button::standard(fl!("cancel"))
        .on_press(Message::Cancel)
        .into()
}

fn labelled<'a>(label: String, field: Element<'a, Message>) -> Element<'a, Message> {
    widget::column::with_capacity(2)
        .push(widget::text::caption(label))
        .push(field)
        .spacing(4)
        .width(Length::Fill)
        .into()
}

fn parent_field<'a>(parents: &Parents) -> Element<'a, Message> {
    labelled(
        fl!("sessions-folder"),
        access::dropdown(
            parents.labels.clone(),
            Some(parents.chosen),
            Length::Fill,
            Message::Parent,
        )
        .into(),
    )
}

fn muted<'a>(text: String) -> Element<'a, Message> {
    widget::text::caption(text)
        .class(cosmic::theme::Text::Color(muted_color()))
        .into()
}

fn empty<'a>() -> Element<'a, Message> {
    widget::column::with_capacity(5)
        .push(crate::icon_cache::from_name(View::Commands.icon()).size(32))
        .push(widget::text::body(fl!("commands-empty-title")).align_x(Alignment::Center))
        .push(
            widget::text::caption(fl!("commands-empty-body"))
                .align_x(Alignment::Center)
                .class(cosmic::theme::Text::Color(muted_color())),
        )
        .push(widget::button::suggested(fl!("commands-new")).on_press(Message::New(None)))
        .push(widget::tooltip(
            widget::button::text(fl!("commands-add-examples")).on_press(Message::AddExamples),
            widget::text::caption(fl!("commands-add-examples-tooltip")),
            widget::tooltip::Position::Bottom,
        ))
        .spacing(8)
        .align_x(Alignment::Center)
        .padding([24, 8])
        .width(Length::Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{commands::SavedCommand, sessions::Folder};
    use cosmic::widget::text_editor::Edit;
    use std::sync::Arc;

    fn panel() -> CommandsPanel {
        let mut panel = CommandsPanel::new(&["f".to_string()], &[]);
        let command = |id: &str, folder: Option<&str>, name: &str, text: &str| SavedCommand {
            id: id.into(),
            folder_id: folder.map(Into::into),
            name: name.into(),
            description: String::new(),
            command: text.into(),
            favorite: id == "c1",
        };
        let _ = panel.update(Message::Loaded(Ok(Library {
            folders: vec![Folder {
                id: "f".into(),
                parent_id: None,
                name: "Linux".into(),
            }],
            commands: vec![
                command("c1", Some("f"), "Disk", "df -h"),
                command("c2", None, "Uptime", "uptime"),
            ],
        })));
        panel
    }

    #[test]
    fn only_explicit_actions_ask_for_the_composer() {
        let mut p = panel();
        // Selecting, walking, editing, searching: nothing to prepare.
        assert_eq!(
            p.update(Message::Select(SECTION_ALL, "c2".into())).1,
            Some(Request::ShowDetails)
        );
        for message in [
            Message::Nav(Nav::Home),
            Message::Nav(Nav::Down),
            Message::Filter("up".into()),
            Message::Filter(String::new()),
            Message::Duplicate("c1".into()),
            Message::ToggleFavorite("c1".into()),
            Message::Edit("c1".into()),
            Message::Save,
            Message::Cancel,
            Message::AskMove("c1".into()),
            Message::Cancel,
        ] {
            assert_eq!(p.update(message).1, None);
        }
        assert_eq!(
            p.update(Message::PrepareBroadcast("c1".into())).1,
            Some(Request::PrepareBroadcast("df -h".into()))
        );
    }

    #[test]
    fn a_second_click_or_enter_prepares_for_the_terminal() {
        let mut p = panel();
        let _ = p.update(Message::Select(SECTION_ALL, "c2".into()));
        assert_eq!(
            p.update(Message::Select(SECTION_ALL, "c2".into())).1,
            Some(Request::PrepareTerminal("uptime".into()))
        );
        assert!(!p.tree_focused(), "the composer takes the keyboard");
        assert_eq!(
            p.update(Message::Nav(Nav::Enter)).1,
            Some(Request::PrepareTerminal("uptime".into()))
        );
    }

    #[test]
    fn the_editor_blocks_what_the_composer_would_not_send() {
        let mut p = panel();
        let _ = p.update(Message::New(None));
        let _ = p.update(Message::Input(Field::Name, "Uptime".into()));
        let _ = p.update(Message::Command(Action::Edit(Edit::Paste(Arc::new(
            "uptime\nreboot".into(),
        )))));
        let state = |p: &CommandsPanel| match &p.mode {
            Mode::Editing(e) => (p.problem(e), e.command.text(), e.saving),
            _ => panic!("no editor"),
        };
        let (problem, text, _) = state(&p);
        assert_eq!(text, "uptime\nreboot", "pasted lines stay visible");
        assert!(problem.flatten().is_some());
        let _ = p.update(Message::Save);
        assert!(!state(&p).2, "not saved");

        let _ = p.update(Message::Command(Action::SelectAll));
        let _ = p.update(Message::Command(Action::Edit(Edit::Paste(Arc::new(
            "uptime -p".into(),
        )))));
        assert!(state(&p).0.flatten().is_some(), "the name is taken here");
        let _ = p.update(Message::Parent(1));
        assert!(state(&p).0.is_none(), "but free in the other folder");
        let _ = p.update(Message::Save);
        assert!(state(&p).2);
    }

    #[test]
    fn unsaved_changes_are_discarded_only_after_asking() {
        let mut p = panel();
        let _ = p.update(Message::Edit("c1".into()));
        let _ = p.update(Message::Input(Field::Name, "Disks".into()));
        let _ = p.update(Message::Cancel);
        assert!(p.is_busy());
        assert!(p.cancel_pending(), "Escape returns to the editor");
        assert!(p.is_busy());
        let _ = p.update(Message::Cancel);
        let _ = p.update(Message::Cancel);
        assert!(!p.is_busy());
        assert_eq!(p.library.command("c1").unwrap().name, "Disk");
    }
}
