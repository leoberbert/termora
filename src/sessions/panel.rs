// SPDX-License-Identifier: GPL-3.0-only

//! Sidebar with the session tree: state, update logic and view.

use super::{
    Catalog, HistoryEntry, LaunchSpec, Protocol, Row, Session, SessionDraft, interchange,
    sftp_view::{SftpMessage, SftpRequest, SftpView},
    store::{self, Store, StoreError},
};
use crate::{
    Message,
    connections::{
        credentials,
        ssh::{AuthMethod, SshTarget},
    },
    fl,
};
use cosmic::{
    Element, Task,
    iced::{Alignment, Length, window},
    style, widget,
};
use secstr::SecUtf8;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

const RECENT_LIMIT: usize = 5;
pub const PANEL_WIDTH: f32 = 300.0;

#[derive(Clone, Debug)]
pub enum Target {
    Session(String),
    Folder(String),
}

#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum Field {
    Name,
    Description,
    Command,
    Directory,
    Tags,
    Host,
    Port,
    User,
    IdentityFile,
    ProxyJump,
    Keepalive,
    Timeout,
    Tunnels,
}

impl Field {
    /// Named ids: libcosmic matches unnamed widget ids by tree position, so a
    /// field that replaced another one would answer to the other one's id.
    fn id(self) -> widget::Id {
        widget::Id::new(match self {
            Self::Name => "sessions-field-name",
            Self::Description => "sessions-field-description",
            Self::Command => "sessions-field-command",
            Self::Directory => "sessions-field-directory",
            Self::Tags => "sessions-field-tags",
            Self::Host => "sessions-field-host",
            Self::Port => "sessions-field-port",
            Self::User => "sessions-field-user",
            Self::IdentityFile => "sessions-field-identity-file",
            Self::ProxyJump => "sessions-field-proxy-jump",
            Self::Keepalive => "sessions-field-keepalive",
            Self::Timeout => "sessions-field-timeout",
            Self::Tunnels => "sessions-field-tunnels",
        })
    }
}

#[derive(Clone, Debug)]
pub enum SessionsMessage {
    Loaded(Result<Catalog, StoreError>),
    Mutated(Result<(), StoreError>),
    Filter(String),
    ToggleFolder(String),
    Open(String),
    OpenFolder(String),
    NewSession(Option<String>),
    NewFolder(Option<String>),
    EditSession(String),
    EditFolder(String),
    Field(Field, String),
    Favorite(bool),
    ParentChoice(usize),
    ProtocolChoice(usize),
    AuthChoice(usize),
    /// Kept as `SecUtf8` so it is redacted in `Debug` and zeroed when dropped.
    Secret(SecUtf8),
    ToggleSecretVisible,
    RemoveSecret(bool),
    Save,
    Cancel,
    Duplicate(String),
    ToggleFavorite(String),
    AskDelete(Target),
    ConfirmDelete,
    Surface(cosmic::surface::Action<SessionsMessage>),
    /// A panel text field took focus; the app unfocuses the terminal so it
    /// stops receiving keystrokes.
    InputFocus,
    ViewChoice(usize),
    StartTunnels(String),
    StopTunnels(String),
    OpenSftp(String),
    Sftp(SftpMessage),
    ClearHistory,
    WorkspaceName(String),
    SaveWorkspace,
    OpenWorkspace(String),
    DeleteWorkspace(String),
    ImportOpenSsh,
    PickFile(Purpose),
    /// The app's file dialog returned.
    Picked(Purpose, Vec<PathBuf>),
    Imported(Result<store::ImportSummary, String>),
    Exported(Result<PathBuf, String>),
    /// Periodic while SFTP transfers run.
    Tick,
}

/// Why the panel asked for a file dialog.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    ImportTermora,
    ImportZash,
    ImportSecureCrt,
    Export,
    SftpUpload,
}

/// What the panel asks the app to do.
#[derive(Clone, Debug)]
pub enum Request {
    Launch(LaunchSpec),
    SaveWorkspace(String),
    Dialog(Purpose),
    StartTunnels {
        session_id: String,
        name: String,
        target: SshTarget,
        credential: bool,
        tunnels: String,
    },
    StopTunnels(String),
    OpenSftp {
        session_id: String,
        name: String,
        target: SshTarget,
        credential: bool,
    },
    CloseSftp(String),
}

/// State of a session's tunnels, reported by the app.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TunnelStatus {
    Starting,
    Running,
    Failed(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum View {
    Sessions,
    Tunnels,
    History,
    Workspaces,
    Data,
}

const VIEWS: [View; 5] = [
    View::Sessions,
    View::Tunnels,
    View::History,
    View::Workspaces,
    View::Data,
];

#[derive(Clone, Debug)]
struct Editor {
    /// `Some` when editing an existing item.
    id: Option<String>,
    is_folder: bool,
    name: String,
    description: String,
    command: String,
    directory: String,
    tags: String,
    favorite: bool,
    ssh: bool,
    host: String,
    port: String,
    user: String,
    auth: usize,
    identity_file: String,
    proxy_jump: String,
    keepalive: String,
    timeout: String,
    tunnels: String,
    /// New secret typed in this editor; empty keeps the stored one.
    secret: SecUtf8,
    secret_visible: bool,
    /// The session already has a keyring secret.
    has_secret: bool,
    remove_secret: bool,
    parents: Vec<Option<String>>,
    parent_labels: Vec<String>,
    parent: usize,
    error: Option<String>,
}

#[derive(Clone, Debug)]
enum Mode {
    Browse,
    Editing(Box<Editor>),
    Deleting {
        target: Target,
        label: String,
        contents: usize,
    },
}

pub struct SessionsPanel {
    /// Started on first use so a hidden panel costs no thread, database or memory.
    store: Option<Store>,
    catalog: Catalog,
    loaded: bool,
    error: Option<String>,
    filter: String,
    expanded: HashSet<String>,
    /// Derived from the catalog, filter and expansion; recomputed only when they
    /// change because `view` runs on every frame, including terminal output.
    rows: Vec<Row>,
    favorites: Vec<(String, String)>,
    recent: Vec<(String, String, bool)>,
    mode: Mode,
    view: View,
    tunnel_status: HashMap<String, TunnelStatus>,
    sftp: Option<SftpView>,
    workspace_name: String,
    data_message: Option<String>,
}

fn to_app(message: SessionsMessage) -> Message {
    Message::Sessions(message)
}

impl SessionsPanel {
    pub fn new() -> Self {
        Self {
            store: None,
            catalog: Catalog::default(),
            loaded: false,
            error: None,
            filter: String::new(),
            expanded: HashSet::new(),
            rows: Vec::new(),
            favorites: Vec::new(),
            recent: Vec::new(),
            mode: Mode::Browse,
            view: View::Sessions,
            tunnel_status: HashMap::new(),
            sftp: None,
            workspace_name: String::new(),
            data_message: None,
        }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// A session counts as production when a tag or its folder path says so.
    pub fn is_production(&self, session_id: &str) -> bool {
        let Some(session) = self.catalog.session(session_id) else {
            return false;
        };
        let marked = |text: &str| {
            let text = text.to_lowercase();
            ["prod", "produção", "producao"]
                .iter()
                .any(|m| text.contains(m))
        };
        session.tags.iter().any(|t| marked(t))
            || marked(&self.catalog.folder_path(session.folder_id.as_deref()))
    }

    pub fn set_tunnel_status(&mut self, session_id: String, status: Option<TunnelStatus>) {
        match status {
            Some(status) => {
                self.tunnel_status.insert(session_id, status);
            }
            None => {
                self.tunnel_status.remove(&session_id);
            }
        }
    }

    /// Shows the SFTP browser for a session whose control connection is starting.
    pub fn open_sftp(&mut self, view: SftpView) {
        if let Some(old) = &mut self.sftp {
            old.stop_all();
        }
        self.sftp = Some(view);
    }

    pub fn sftp_session(&self) -> Option<&str> {
        self.sftp.as_ref().map(|v| v.session_id.as_str())
    }

    pub fn sftp_connected(&mut self) -> Task<cosmic::Action<Message>> {
        self.sftp
            .as_mut()
            .map_or_else(Task::none, SftpView::connected)
    }

    pub fn sftp_failed(&mut self, message: String) {
        if let Some(view) = &mut self.sftp {
            view.failed(message);
        }
    }

    pub fn needs_tick(&self) -> bool {
        self.sftp
            .as_ref()
            .is_some_and(SftpView::has_active_transfers)
    }

    pub fn record_history(&mut self, entry: HistoryEntry) -> Task<cosmic::Action<Message>> {
        // History is written even if the panel was never opened.
        self.mutate(move |c| store::record_history(c, &entry))
    }

    pub fn save_workspace(
        &mut self,
        name: String,
        ids: Vec<String>,
    ) -> Task<cosmic::Action<Message>> {
        self.workspace_name.clear();
        self.mutate(move |c| store::save_workspace(c, &name, &ids))
    }

    fn import(
        &mut self,
        source: String,
        read: impl FnOnce() -> Result<interchange::ImportPlan, String> + Send + 'static,
    ) -> Task<cosmic::Action<Message>> {
        let store = self.store().clone();
        self.data_message = Some(fl!("sessions-loading"));
        cosmic::task::future(async move {
            let result = match read() {
                Ok(plan) => store
                    .run(move |c| store::import_plan(c, &source, &plan))
                    .await
                    .map_err(|e| e.to_string()),
                Err(error) => Err(error),
            };
            to_app(SessionsMessage::Imported(result))
        })
    }

    /// Opens the database and loads the catalog the first time the panel is shown.
    pub fn ensure_loaded(&mut self) -> Task<cosmic::Action<Message>> {
        if self.store.is_some() {
            return Task::none();
        }
        self.store = Some(Store::start(store::default_path()));
        self.reload()
    }

    fn store(&mut self) -> &Store {
        self.store
            .get_or_insert_with(|| Store::start(store::default_path()))
    }

    fn reload(&mut self) -> Task<cosmic::Action<Message>> {
        let work = self.store().run(|c| store::load_catalog(c));
        cosmic::task::future(async move { to_app(SessionsMessage::Loaded(work.await)) })
    }

    fn mutate<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut rusqlite::Connection) -> Result<T, StoreError> + Send + 'static,
    ) -> Task<cosmic::Action<Message>> {
        let work = self.store().run(work);
        cosmic::task::future(
            async move { to_app(SessionsMessage::Mutated(work.await.map(|_| ()))) },
        )
    }

    /// Runs a database change that returns keyring entries to remove afterwards.
    fn mutate_and_forget_secrets(
        &mut self,
        work: impl FnOnce(&mut rusqlite::Connection) -> Result<Vec<String>, StoreError> + Send + 'static,
    ) -> Task<cosmic::Action<Message>> {
        let work = self.store().run(work);
        cosmic::task::future(async move {
            let result = match work.await {
                Ok(ids) => credentials::delete(ids)
                    .await
                    .map_err(StoreError::Unavailable),
                Err(error) => Err(error),
            };
            to_app(SessionsMessage::Mutated(result))
        })
    }

    /// Shows an error that happened outside the panel, e.g. while launching.
    pub fn report_error(&mut self, error: String) {
        self.error = Some(error);
    }

    fn refresh(&mut self) {
        self.rows = self.catalog.rows(&self.filter, &self.expanded);
        self.favorites = self
            .catalog
            .favorites()
            .into_iter()
            .map(|s| (s.id.clone(), s.name.clone()))
            .collect();
        self.recent = self
            .catalog
            .recent(RECENT_LIMIT)
            .into_iter()
            .map(|s| (s.id.clone(), s.name.clone(), s.favorite))
            .collect();
    }

    /// Whether an editor or confirmation is shown instead of the tree.
    pub fn is_busy(&self) -> bool {
        !matches!(self.mode, Mode::Browse)
    }

    /// Focus target when an editor opens.
    pub fn first_field(&self) -> widget::Id {
        Field::Name.id()
    }

    /// Cancels an open editor or confirmation. Returns whether there was one.
    pub fn cancel_pending(&mut self) -> bool {
        let pending = !matches!(self.mode, Mode::Browse);
        self.mode = Mode::Browse;
        pending
    }

    fn open_specs(
        &mut self,
        sessions: Vec<Session>,
    ) -> (Task<cosmic::Action<Message>>, Vec<Request>) {
        if sessions.is_empty() {
            return (Task::none(), Vec::new());
        }
        let ids: Vec<String> = sessions.iter().map(|s| s.id.clone()).collect();
        let specs = sessions
            .iter()
            .map(|s| Request::Launch(s.launch_spec()))
            .collect();
        (self.mutate(move |c| store::record_opened(c, &ids)), specs)
    }

    pub fn update(
        &mut self,
        message: SessionsMessage,
    ) -> (Task<cosmic::Action<Message>>, Vec<Request>) {
        let task = match message {
            SessionsMessage::ViewChoice(index) => {
                if let Some(view) = VIEWS.get(index) {
                    self.view = *view;
                }
                Task::none()
            }
            SessionsMessage::StartTunnels(id) => {
                let Some(session) = self.catalog.session(&id) else {
                    return (Task::none(), Vec::new());
                };
                let Protocol::Ssh(target) = &session.protocol else {
                    return (Task::none(), Vec::new());
                };
                let request = Request::StartTunnels {
                    session_id: id.clone(),
                    name: session.name.clone(),
                    target: target.clone(),
                    credential: session.credential,
                    tunnels: session.tunnels.clone(),
                };
                self.tunnel_status.insert(id, TunnelStatus::Starting);
                return (Task::none(), vec![request]);
            }
            SessionsMessage::StopTunnels(id) => {
                return (Task::none(), vec![Request::StopTunnels(id)]);
            }
            SessionsMessage::OpenSftp(id) => {
                let Some(session) = self.catalog.session(&id) else {
                    return (Task::none(), Vec::new());
                };
                let Protocol::Ssh(target) = &session.protocol else {
                    return (Task::none(), Vec::new());
                };
                let mut requests = Vec::new();
                if let Some(old) = self.sftp_session() {
                    requests.push(Request::CloseSftp(old.to_string()));
                }
                requests.push(Request::OpenSftp {
                    session_id: id.clone(),
                    name: session.name.clone(),
                    target: target.clone(),
                    credential: session.credential,
                });
                return (Task::none(), requests);
            }
            SessionsMessage::Sftp(message) => {
                let Some(view) = &mut self.sftp else {
                    return (Task::none(), Vec::new());
                };
                let (task, request) = view.update(message);
                let requests = match request {
                    Some(SftpRequest::PickUpload) => vec![Request::Dialog(Purpose::SftpUpload)],
                    Some(SftpRequest::Close) => {
                        let id = view.session_id.clone();
                        self.sftp = None;
                        vec![Request::CloseSftp(id)]
                    }
                    None => Vec::new(),
                };
                return (task, requests);
            }
            SessionsMessage::Tick => {
                if let Some(view) = &mut self.sftp {
                    view.tick();
                }
                Task::none()
            }
            SessionsMessage::ClearHistory => self.mutate(store::clear_history),
            SessionsMessage::WorkspaceName(name) => {
                self.workspace_name = name;
                Task::none()
            }
            SessionsMessage::SaveWorkspace => {
                let name = self.workspace_name.trim().to_string();
                return (Task::none(), vec![Request::SaveWorkspace(name)]);
            }
            SessionsMessage::OpenWorkspace(id) => {
                let sessions = self
                    .catalog
                    .workspaces
                    .iter()
                    .find(|w| w.id == id)
                    .map(|w| {
                        w.session_ids
                            .iter()
                            .filter_map(|s| self.catalog.session(s).cloned())
                            .collect()
                    })
                    .unwrap_or_default();
                return self.open_specs(sessions);
            }
            SessionsMessage::DeleteWorkspace(id) => {
                self.mutate(move |c| store::delete_workspace(c, &id))
            }
            SessionsMessage::ImportOpenSsh => {
                let path = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".ssh/config"));
                self.import("OpenSSH".into(), move || {
                    let path = path.ok_or("HOME is not set")?;
                    let text = std::fs::read_to_string(&path)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    Ok(interchange::parse_openssh(&text))
                })
            }
            SessionsMessage::PickFile(purpose) => {
                return (Task::none(), vec![Request::Dialog(purpose)]);
            }
            SessionsMessage::Picked(purpose, paths) => match (purpose, paths.first().cloned()) {
                (Purpose::SftpUpload, _) => match &mut self.sftp {
                    Some(view) => view.upload(paths),
                    None => Task::none(),
                },
                (_, None) => Task::none(),
                (Purpose::Export, Some(path)) => {
                    let json = interchange::export(&self.catalog);
                    cosmic::task::future(async move {
                        to_app(SessionsMessage::Exported(
                            write_private(&path, &json).map(|()| path),
                        ))
                    })
                }
                (Purpose::ImportTermora, Some(path)) => self.import("Termora".into(), move || {
                    let text = std::fs::read_to_string(&path)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    interchange::parse_termora(&text)
                }),
                (Purpose::ImportZash, Some(path)) => {
                    self.import("Zash Terminal".into(), move || {
                        let text = std::fs::read_to_string(&path)
                            .map_err(|e| format!("{}: {e}", path.display()))?;
                        interchange::parse_zash(&text)
                    })
                }
                (Purpose::ImportSecureCrt, Some(path)) => self
                    .import("SecureCRT".into(), move || {
                        interchange::parse_securecrt(&path)
                    }),
            },
            SessionsMessage::Imported(result) => {
                self.data_message = Some(match result {
                    Ok(summary) => {
                        let mut text = fl!(
                            "data-imported",
                            count = summary.imported,
                            folder = summary.folder.as_str()
                        );
                        for reason in summary.skipped.iter().take(10) {
                            text.push_str("\n• ");
                            text.push_str(reason);
                        }
                        if summary.skipped.len() > 10 {
                            text.push_str(&format!("\n… +{}", summary.skipped.len() - 10));
                        }
                        text
                    }
                    Err(error) => error,
                });
                self.reload()
            }
            SessionsMessage::Exported(result) => {
                self.data_message = Some(match result {
                    Ok(path) => fl!("data-exported", path = path.display().to_string()),
                    Err(error) => error,
                });
                Task::none()
            }
            SessionsMessage::Loaded(result) => {
                match result {
                    Ok(catalog) => {
                        self.catalog = catalog;
                        self.loaded = true;
                        self.error = None;
                        // Forget expansion state of folders that no longer exist.
                        self.expanded.retain(|id| self.catalog.folder(id).is_some());
                        self.refresh();
                    }
                    Err(error) => self.error = Some(error.to_string()),
                }
                Task::none()
            }
            SessionsMessage::Mutated(Ok(())) => {
                if matches!(self.mode, Mode::Editing(_) | Mode::Deleting { .. }) {
                    self.mode = Mode::Browse;
                }
                self.reload()
            }
            SessionsMessage::Mutated(Err(error)) => {
                match &mut self.mode {
                    Mode::Editing(editor) => editor.error = Some(error.to_string()),
                    _ => self.error = Some(error.to_string()),
                }
                Task::none()
            }
            SessionsMessage::Filter(filter) => {
                self.filter = filter;
                self.rows = self.catalog.rows(&self.filter, &self.expanded);
                Task::none()
            }
            SessionsMessage::ToggleFolder(id) => {
                if !self.expanded.remove(&id) {
                    self.expanded.insert(id);
                }
                self.rows = self.catalog.rows(&self.filter, &self.expanded);
                Task::none()
            }
            SessionsMessage::Open(id) => {
                let sessions = self.catalog.session(&id).cloned().into_iter().collect();
                return self.open_specs(sessions);
            }
            SessionsMessage::OpenFolder(id) => {
                let sessions = self
                    .catalog
                    .sessions_in_subtree(&id)
                    .into_iter()
                    .cloned()
                    .collect();
                return self.open_specs(sessions);
            }
            SessionsMessage::NewSession(folder) => {
                self.start_editor(None, false, folder);
                Task::none()
            }
            SessionsMessage::NewFolder(parent) => {
                self.start_editor(None, true, parent);
                Task::none()
            }
            SessionsMessage::EditSession(id) => {
                self.start_editor(Some(id), false, None);
                Task::none()
            }
            SessionsMessage::EditFolder(id) => {
                self.start_editor(Some(id), true, None);
                Task::none()
            }
            SessionsMessage::Field(field, value) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    match field {
                        Field::Name => editor.name = value,
                        Field::Description => editor.description = value,
                        Field::Command => editor.command = value,
                        Field::Directory => editor.directory = value,
                        Field::Tags => editor.tags = value,
                        Field::Host => editor.host = value,
                        Field::Port => editor.port = value,
                        Field::User => editor.user = value,
                        Field::IdentityFile => editor.identity_file = value,
                        Field::ProxyJump => editor.proxy_jump = value,
                        Field::Keepalive => editor.keepalive = value,
                        Field::Timeout => editor.timeout = value,
                        Field::Tunnels => editor.tunnels = value,
                    }
                    editor.error = None;
                }
                Task::none()
            }
            SessionsMessage::Favorite(value) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.favorite = value;
                }
                Task::none()
            }
            SessionsMessage::ParentChoice(index) => {
                if let Mode::Editing(editor) = &mut self.mode
                    && index < editor.parents.len()
                {
                    editor.parent = index;
                }
                Task::none()
            }
            SessionsMessage::ProtocolChoice(index) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.ssh = index == 1;
                    editor.error = None;
                }
                Task::none()
            }
            SessionsMessage::AuthChoice(index) => {
                if let Mode::Editing(editor) = &mut self.mode
                    && index < AuthMethod::ALL.len()
                {
                    editor.auth = index;
                }
                Task::none()
            }
            SessionsMessage::Secret(secret) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.secret = secret;
                    editor.error = None;
                }
                Task::none()
            }
            SessionsMessage::ToggleSecretVisible => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.secret_visible = !editor.secret_visible;
                }
                Task::none()
            }
            SessionsMessage::RemoveSecret(remove) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.remove_secret = remove;
                }
                Task::none()
            }
            SessionsMessage::Save => self.save(),
            SessionsMessage::Cancel => {
                self.mode = Mode::Browse;
                Task::none()
            }
            SessionsMessage::Duplicate(id) => {
                self.mutate(move |c| store::duplicate_session(c, &id))
            }
            SessionsMessage::ToggleFavorite(id) => {
                let favorite = self.catalog.session(&id).is_some_and(|s| !s.favorite);
                self.mutate(move |c| store::set_favorite(c, &id, favorite))
            }
            SessionsMessage::AskDelete(target) => {
                let (label, contents) = match &target {
                    Target::Session(id) => (self.catalog.session(id).map(|s| s.name.clone()), 0),
                    Target::Folder(id) => (
                        self.catalog.folder(id).map(|f| f.name.clone()),
                        self.catalog.sessions_in_subtree(id).len(),
                    ),
                };
                if let Some(label) = label {
                    self.mode = Mode::Deleting {
                        target,
                        label,
                        contents,
                    };
                }
                Task::none()
            }
            SessionsMessage::ConfirmDelete => {
                let Mode::Deleting { target, .. } = self.mode.clone() else {
                    return (Task::none(), Vec::new());
                };
                match target {
                    Target::Session(id) => {
                        self.mutate_and_forget_secrets(move |c| store::delete_session(c, &id))
                    }
                    Target::Folder(id) => {
                        self.mutate_and_forget_secrets(move |c| store::delete_folder(c, &id))
                    }
                }
            }
            SessionsMessage::InputFocus => Task::none(),
            SessionsMessage::Surface(action) => {
                cosmic::task::message(cosmic::Action::Surface(action.map(to_app)))
            }
        };
        (task, Vec::new())
    }

    fn start_editor(&mut self, id: Option<String>, is_folder: bool, parent: Option<String>) {
        let session = id
            .as_deref()
            .and_then(|id| self.catalog.session(id))
            .cloned();
        let folder = id
            .as_deref()
            .and_then(|id| self.catalog.folder(id))
            .cloned();
        if id.is_some() && session.is_none() && folder.is_none() {
            return;
        }
        // A folder cannot become a child of itself or of its descendants.
        let excluded = match (&folder, is_folder) {
            (Some(folder), true) => self.catalog.folder_subtree(&folder.id),
            _ => HashSet::new(),
        };
        let mut options: Vec<(String, String)> = self
            .catalog
            .folders
            .iter()
            .filter(|f| !excluded.contains(&f.id))
            .map(|f| (self.catalog.folder_path(Some(&f.id)), f.id.clone()))
            .collect();
        options.sort_by(|a, b| super::name_order(&a.0, &b.0));
        let mut parents = vec![None];
        let mut parent_labels = vec![fl!("sessions-top-level")];
        for (label, id) in options {
            parent_labels.push(label);
            parents.push(Some(id));
        }
        let wanted = match (&session, &folder) {
            (Some(s), _) => s.folder_id.clone(),
            (_, Some(f)) => f.parent_id.clone(),
            _ => parent,
        };
        let selected = parents.iter().position(|p| *p == wanted).unwrap_or(0);
        let number = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
        let mut editor = Editor {
            id,
            is_folder,
            name: folder.map(|f| f.name).unwrap_or_default(),
            description: String::new(),
            command: String::new(),
            directory: String::new(),
            tags: String::new(),
            favorite: false,
            ssh: false,
            host: String::new(),
            port: String::new(),
            user: String::new(),
            auth: 0,
            identity_file: String::new(),
            proxy_jump: String::new(),
            keepalive: String::new(),
            timeout: String::new(),
            tunnels: String::new(),
            secret: SecUtf8::from(""),
            secret_visible: false,
            has_secret: false,
            remove_secret: false,
            parents,
            parent_labels,
            parent: selected,
            error: None,
        };
        if let Some(s) = session {
            editor.is_folder = false;
            editor.name = s.name;
            editor.description = s.description;
            editor.command = s.command;
            editor.directory = s.working_directory;
            editor.tags = s.tags.join(", ");
            editor.favorite = s.favorite;
            editor.has_secret = s.credential;
            editor.tunnels = s.tunnels;
            if let Protocol::Ssh(t) = s.protocol {
                editor.ssh = true;
                editor.host = t.host;
                editor.port = t.port.map(|p| p.to_string()).unwrap_or_default();
                editor.user = t.user;
                editor.auth = AuthMethod::ALL
                    .iter()
                    .position(|a| *a == t.auth)
                    .unwrap_or(0);
                editor.identity_file = t.identity_file;
                editor.proxy_jump = t.proxy_jump;
                editor.keepalive = number(t.keepalive);
                editor.timeout = number(t.connect_timeout);
            }
        }
        self.mode = Mode::Editing(Box::new(editor));
    }

    fn save(&mut self) -> Task<cosmic::Action<Message>> {
        let Mode::Editing(editor) = &mut self.mode else {
            return Task::none();
        };
        editor.error = None;
        let parent = editor.parents.get(editor.parent).cloned().flatten();
        let id = editor.id.clone();
        let name = editor.name.clone();
        if editor.is_folder {
            return match id {
                Some(id) => {
                    self.mutate(move |c| store::update_folder(c, &id, parent.as_deref(), &name))
                }
                None => self.mutate(move |c| store::create_folder(c, parent.as_deref(), &name)),
            };
        }
        let protocol = if editor.ssh {
            match ssh_target(editor) {
                Ok(target) => Protocol::Ssh(target),
                Err(error) => {
                    editor.error = Some(error);
                    return Task::none();
                }
            }
        } else {
            Protocol::Local
        };
        let new_secret = editor.ssh && !editor.secret.unsecure().is_empty();
        if new_secret && !credentials::AVAILABLE {
            editor.error = Some(fl!("sessions-secret-unavailable"));
            return Task::none();
        }
        if editor.secret.unsecure().contains(['\n', '\r']) {
            editor.error = Some(fl!("sessions-secret-invalid"));
            return Task::none();
        }
        // An SSH session without a new secret keeps the stored one unless asked
        // to remove it; a local session never keeps one.
        let drop_secret =
            editor.has_secret && (!editor.ssh || (editor.remove_secret && !new_secret));
        let secret = new_secret.then(|| editor.secret.clone());
        let draft = SessionDraft {
            folder_id: parent,
            name,
            description: editor.description.clone(),
            favorite: editor.favorite,
            command: editor.command.clone(),
            working_directory: editor.directory.clone(),
            tags: vec![editor.tags.clone()],
            protocol,
            tunnels: editor.tunnels.clone(),
        };
        let store = self.store().clone();
        cosmic::task::future(async move {
            to_app(SessionsMessage::Mutated(
                save_session(store, id, draft, secret, drop_secret).await,
            ))
        })
    }

    // ---- view ----

    pub fn view(&self, window_id: Option<window::Id>) -> Element<'_, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let body: Element<'_, SessionsMessage> = match &self.mode {
            Mode::Editing(editor) => self.editor_view(editor),
            Mode::Deleting {
                target,
                label,
                contents,
            } => self.delete_view(target, label, *contents),
            Mode::Browse => match (&self.sftp, self.view) {
                (Some(sftp), _) => sftp.view(window_id).map(SessionsMessage::Sftp),
                (None, View::Sessions) => self.browse_view(window_id),
                (None, View::Tunnels) => self.tools(self.tunnels_view()),
                (None, View::History) => self.tools(self.history_view()),
                (None, View::Workspaces) => self.tools(self.workspaces_view()),
                (None, View::Data) => self.tools(self.data_view()),
            },
        };
        widget::container(body)
            .padding(spacing.space_xs)
            .width(Length::Fixed(PANEL_WIDTH))
            .height(Length::Fill)
            .class(cosmic::theme::Container::custom(
                widget::nav_bar::nav_bar_style,
            ))
            .into()
    }

    fn view_picker(&self) -> Element<'_, SessionsMessage> {
        let labels = vec![
            fl!("sessions-title"),
            fl!("tunnels-title"),
            fl!("history-title"),
            fl!("workspaces-title"),
            fl!("data-title"),
        ];
        let selected = VIEWS.iter().position(|v| *v == self.view);
        widget::dropdown(labels, selected, SessionsMessage::ViewChoice).into()
    }

    /// Picker plus a scrollable body, for the views other than the tree.
    fn tools<'a>(&'a self, body: Element<'a, SessionsMessage>) -> Element<'a, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        widget::column::with_capacity(3)
            .push(self.view_picker())
            .push(widget::scrollable(body).height(Length::Fill))
            .spacing(spacing.space_xs)
            .into()
    }

    fn tunnels_view(&self) -> Element<'_, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let mut list = widget::column::with_capacity(8).spacing(spacing.space_xs);
        let mut sessions: Vec<&Session> = self
            .catalog
            .sessions
            .iter()
            .filter(|s| matches!(s.protocol, Protocol::Ssh(_)) && !s.tunnels.is_empty())
            .collect();
        sessions.sort_by(|a, b| super::name_order(&a.name, &b.name));
        if sessions.is_empty() {
            list = list.push(widget::text::caption(fl!("tunnels-empty")));
        }
        for session in sessions {
            let status = self.tunnel_status.get(&session.id);
            let (label, running) = match status {
                None => (fl!("tunnels-stopped"), false),
                Some(TunnelStatus::Starting) => (fl!("tunnels-starting"), true),
                Some(TunnelStatus::Running) => (fl!("tunnels-running"), true),
                Some(TunnelStatus::Failed(error)) => {
                    (fl!("tunnels-failed", error = error.as_str()), false)
                }
            };
            let exposed = crate::connections::tunnels::Tunnel::parse_list(&session.tunnels)
                .map(|list| list.iter().any(|t| !t.is_loopback()))
                .unwrap_or(false);
            let mut card = widget::column::with_capacity(5)
                .push(widget::text::heading(session.name.clone()))
                .push(widget::text::caption(session.tunnels.replace(", ", "\n")))
                .push(widget::text::caption(label))
                .spacing(2);
            if exposed {
                card = card.push(widget::text::caption(fl!("tunnels-exposed")));
            }
            card = card.push(if running {
                widget::button::standard(fl!("tunnels-stop"))
                    .on_press(SessionsMessage::StopTunnels(session.id.clone()))
            } else {
                widget::button::suggested(fl!("tunnels-start"))
                    .on_press(SessionsMessage::StartTunnels(session.id.clone()))
            });
            list = list.push(card);
        }
        list.into()
    }

    fn history_view(&self) -> Element<'_, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let mut list = widget::column::with_capacity(self.catalog.history.len() + 2).spacing(2);
        if self.catalog.history.is_empty() {
            list = list.push(widget::text::caption(fl!("history-empty")));
        } else {
            list = list.push(
                widget::button::text(fl!("history-clear")).on_press(SessionsMessage::ClearHistory),
            );
        }
        for entry in &self.catalog.history {
            let outcome = match entry.outcome.as_str() {
                "closed" => fl!("history-closed"),
                "failed" => fl!("history-failed"),
                "lost" => fl!("history-lost"),
                "cancelled" => fl!("history-cancelled"),
                other => other.to_string(),
            };
            let seconds = entry.duration_ms / 1000;
            let text = format!(
                "{}\n{} · {} · {}:{:02}:{:02} · {}",
                entry.session_name,
                entry.when,
                entry.target,
                seconds / 3600,
                seconds / 60 % 60,
                seconds % 60,
                outcome
            );
            let mut button = widget::button::custom(widget::text::caption(text))
                .class(style::Button::MenuItem)
                .padding([4, 8])
                .width(Length::Fill);
            if let Some(id) = entry
                .session_id
                .as_ref()
                .filter(|id| self.catalog.session(id).is_some())
            {
                button = button.on_press(SessionsMessage::Open(id.clone()));
            }
            list = list.push(button);
        }
        let _ = spacing;
        list.into()
    }

    fn workspaces_view(&self) -> Element<'_, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let mut list = widget::column::with_capacity(self.catalog.workspaces.len() + 4)
            .spacing(spacing.space_xs)
            .push(widget::text::caption(fl!("workspaces-help")))
            .push(
                widget::text_input(fl!("workspaces-name"), &self.workspace_name)
                    .on_input(SessionsMessage::WorkspaceName)
                    .on_submit(|_| SessionsMessage::SaveWorkspace)
                    .on_focus(SessionsMessage::InputFocus),
            )
            .push(
                widget::button::suggested(fl!("workspaces-save"))
                    .on_press(SessionsMessage::SaveWorkspace),
            );
        if let Some(error) = &self.error {
            list = list.push(widget::text::caption(error.clone()));
        }
        for workspace in &self.catalog.workspaces {
            list = list.push(
                widget::row::with_capacity(3)
                    .push(
                        widget::text::body(fl!(
                            "workspaces-item",
                            name = workspace.name.as_str(),
                            count = workspace.session_ids.len()
                        ))
                        .width(Length::Fill),
                    )
                    .push(
                        widget::button::text(fl!("workspaces-open"))
                            .on_press(SessionsMessage::OpenWorkspace(workspace.id.clone())),
                    )
                    .push(
                        widget::button::text(fl!("sessions-delete"))
                            .on_press(SessionsMessage::DeleteWorkspace(workspace.id.clone())),
                    )
                    .align_y(Alignment::Center),
            );
        }
        list.into()
    }

    fn data_view(&self) -> Element<'_, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let button = |label: String, message: SessionsMessage| {
            widget::button::standard(label)
                .on_press(message)
                .width(Length::Fill)
        };
        let mut column = widget::column::with_capacity(8)
            .spacing(spacing.space_xs)
            .push(widget::text::caption(fl!("data-help")))
            .push(widget::text::heading(fl!("data-import-from")))
            .push(button(
                fl!("data-import-openssh"),
                SessionsMessage::ImportOpenSsh,
            ))
            .push(button(
                fl!("data-import-zash"),
                SessionsMessage::PickFile(Purpose::ImportZash),
            ))
            .push(button(
                fl!("data-import-securecrt"),
                SessionsMessage::PickFile(Purpose::ImportSecureCrt),
            ))
            .push(button(
                fl!("data-import-termora"),
                SessionsMessage::PickFile(Purpose::ImportTermora),
            ))
            .push(widget::divider::horizontal::default())
            .push(button(
                fl!("data-export"),
                SessionsMessage::PickFile(Purpose::Export),
            ));
        if let Some(message) = &self.data_message {
            column = column.push(widget::text::caption(message.clone()));
        }
        column.into()
    }

    fn browse_view(&self, window_id: Option<window::Id>) -> Element<'_, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let header = widget::row::with_capacity(3)
            .push(widget::text::heading(fl!("sessions-title")).width(Length::Fill))
            .push(
                widget::button::text(fl!("sessions-new-session"))
                    .on_press(SessionsMessage::NewSession(None)),
            )
            .push(
                widget::button::text(fl!("sessions-new-folder"))
                    .on_press(SessionsMessage::NewFolder(None)),
            )
            .align_y(Alignment::Center)
            .spacing(0);

        let search = widget::search_input(fl!("sessions-search"), &self.filter)
            .on_input(SessionsMessage::Filter)
            .on_clear(SessionsMessage::Filter(String::new()))
            .on_focus(SessionsMessage::InputFocus);

        let mut list = widget::column::with_capacity(16).spacing(2);
        let filtering = !self.filter.trim().is_empty();

        if !self.loaded && self.error.is_none() {
            list = list.push(widget::text::caption(fl!("sessions-loading")));
        }
        if let Some(error) = &self.error {
            list = list.push(widget::text::caption(error.clone()));
        }

        if !filtering {
            if !self.favorites.is_empty() {
                list = list.push(widget::text::caption(fl!("sessions-favorites")));
                for (id, name) in &self.favorites {
                    list = list.push(self.session_row(id, name, true, 0, false, window_id));
                }
            }
            if !self.recent.is_empty() {
                list = list.push(widget::text::caption(fl!("sessions-recent")));
                for (id, name, favorite) in &self.recent {
                    list = list.push(self.session_row(id, name, *favorite, 0, true, window_id));
                }
            }
            if !self.favorites.is_empty() || !self.recent.is_empty() {
                list = list.push(widget::text::caption(fl!("sessions-all")));
            }
        }

        let rows = &self.rows;
        if rows.is_empty() && self.loaded {
            list = list.push(widget::text::caption(if filtering {
                fl!("sessions-no-match")
            } else {
                fl!("sessions-empty")
            }));
        }
        for row in rows {
            match row.clone() {
                Row::Folder {
                    id,
                    depth,
                    name,
                    expanded,
                    sessions,
                } => {
                    let glyph = if expanded { "\u{25BE}" } else { "\u{25B8}" };
                    let label = format!("{glyph}  {name}  ({sessions})");
                    let menu = vec![
                        (
                            fl!("sessions-new-session"),
                            SessionsMessage::NewSession(Some(id.clone())),
                        ),
                        (
                            fl!("sessions-new-folder"),
                            SessionsMessage::NewFolder(Some(id.clone())),
                        ),
                        (
                            fl!("sessions-open-all"),
                            SessionsMessage::OpenFolder(id.clone()),
                        ),
                        (
                            fl!("sessions-edit"),
                            SessionsMessage::EditFolder(id.clone()),
                        ),
                        (
                            fl!("sessions-delete"),
                            SessionsMessage::AskDelete(Target::Folder(id.clone())),
                        ),
                    ];
                    list = list.push(self.item(
                        label,
                        depth,
                        SessionsMessage::ToggleFolder(id),
                        menu,
                        window_id,
                    ));
                }
                Row::Session {
                    id,
                    depth,
                    name,
                    favorite,
                } => {
                    list =
                        list.push(self.session_row(&id, &name, favorite, depth, true, window_id));
                }
            }
        }

        widget::column::with_capacity(4)
            .push(self.view_picker())
            .push(header)
            .push(search)
            .push(widget::scrollable(list).height(Length::Fill))
            .spacing(spacing.space_xs)
            .into()
    }

    fn session_row(
        &self,
        id: &str,
        name: &str,
        favorite: bool,
        depth: usize,
        show_star: bool,
        window_id: Option<window::Id>,
    ) -> Element<'_, SessionsMessage> {
        let star = if favorite && show_star {
            "\u{2605} "
        } else {
            ""
        };
        // Markers are text, so state never depends on color alone.
        let mut label = format!("{star}{name}");
        if self.is_production(id) {
            label.push_str(" · ");
            label.push_str(&fl!("sessions-production-marker"));
        }
        if matches!(self.tunnel_status.get(id), Some(TunnelStatus::Running)) {
            label.push_str(" · ");
            label.push_str(&fl!("sessions-tunnels-marker"));
        }
        let id = id.to_string();
        let mut menu = vec![(fl!("sessions-open"), SessionsMessage::Open(id.clone()))];
        if let Some(session) = self.catalog.session(&id)
            && matches!(session.protocol, Protocol::Ssh(_))
        {
            menu.push((fl!("sftp-open"), SessionsMessage::OpenSftp(id.clone())));
            if !session.tunnels.is_empty() {
                menu.push(match self.tunnel_status.get(&id) {
                    Some(TunnelStatus::Starting | TunnelStatus::Running) => (
                        fl!("tunnels-stop"),
                        SessionsMessage::StopTunnels(id.clone()),
                    ),
                    _ => (
                        fl!("tunnels-start"),
                        SessionsMessage::StartTunnels(id.clone()),
                    ),
                });
            }
        }
        menu.extend([
            (
                if favorite {
                    fl!("sessions-unfavorite")
                } else {
                    fl!("sessions-favorite")
                },
                SessionsMessage::ToggleFavorite(id.clone()),
            ),
            (
                fl!("sessions-edit"),
                SessionsMessage::EditSession(id.clone()),
            ),
            (
                fl!("sessions-duplicate"),
                SessionsMessage::Duplicate(id.clone()),
            ),
            (
                fl!("sessions-delete"),
                SessionsMessage::AskDelete(Target::Session(id.clone())),
            ),
        ]);
        self.item(label, depth, SessionsMessage::Open(id), menu, window_id)
    }

    fn item(
        &self,
        label: String,
        depth: usize,
        on_press: SessionsMessage,
        menu: Vec<(String, SessionsMessage)>,
        window_id: Option<window::Id>,
    ) -> Element<'_, SessionsMessage> {
        let button = widget::button::custom(widget::text::body(label))
            .on_press(on_press)
            .class(style::Button::MenuItem)
            .padding([4, 8 + 14 * depth as u16])
            .width(Length::Fill);
        let items = menu
            .into_iter()
            .map(|(label, message)| {
                widget::menu::Tree::new(Element::from(
                    widget::menu::menu_button(vec![widget::text(label).into()]).on_press(message),
                ))
            })
            .collect();
        let mut context = widget::context_menu(button, Some(items))
            .item_width(widget::menu::ItemWidth::Uniform(200))
            .on_surface_action(SessionsMessage::Surface);
        if let Some(window_id) = window_id {
            context = context.window_id(window_id);
        }
        context.into()
    }

    fn editor_view<'a>(&'a self, editor: &'a Editor) -> Element<'a, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let title = match (editor.is_folder, editor.id.is_some()) {
            (true, false) => fl!("sessions-create-folder"),
            (true, true) => fl!("sessions-edit-folder"),
            (false, false) => fl!("sessions-create-session"),
            (false, true) => fl!("sessions-edit-session"),
        };
        let field = |label: String, value: &'a str, field: Field| -> Element<'a, SessionsMessage> {
            widget::column::with_capacity(2)
                .push(widget::text::caption(label))
                .push(
                    widget::text_input("", value)
                        .on_input(move |v| SessionsMessage::Field(field, v))
                        .id(field.id())
                        .on_focus(SessionsMessage::InputFocus),
                )
                .spacing(2)
                .into()
        };
        // Radio buttons: few options, all visible, and reachable with the keyboard.
        let choice = |label: String,
                      options: Vec<String>,
                      selected: usize,
                      on: fn(usize) -> SessionsMessage|
         -> Element<'a, SessionsMessage> {
            let mut column = widget::column::with_capacity(options.len() + 1)
                .push(widget::text::caption(label))
                .spacing(4);
            for (index, option) in options.into_iter().enumerate() {
                column = column.push(widget::radio(
                    widget::text::body(option),
                    index,
                    Some(selected),
                    on,
                ));
            }
            column.into()
        };

        let mut rows: Vec<Element<'a, SessionsMessage>> = Vec::with_capacity(20);
        rows.push(widget::text::heading(title).into());
        rows.push(field(fl!("sessions-name"), &editor.name, Field::Name));
        if !editor.is_folder {
            rows.push(field(
                fl!("sessions-description"),
                &editor.description,
                Field::Description,
            ));
            rows.push(choice(
                fl!("sessions-protocol"),
                vec![fl!("sessions-protocol-local"), fl!("sessions-protocol-ssh")],
                usize::from(editor.ssh),
                SessionsMessage::ProtocolChoice,
            ));
            if editor.ssh {
                rows.push(field(fl!("sessions-host"), &editor.host, Field::Host));
                rows.push(field(fl!("sessions-port"), &editor.port, Field::Port));
                rows.push(field(fl!("sessions-user"), &editor.user, Field::User));
                rows.push(choice(
                    fl!("sessions-auth"),
                    vec![
                        fl!("sessions-auth-auto"),
                        fl!("sessions-auth-key"),
                        fl!("sessions-auth-password"),
                    ],
                    editor.auth,
                    SessionsMessage::AuthChoice,
                ));
                rows.push(field(
                    fl!("sessions-identity-file"),
                    &editor.identity_file,
                    Field::IdentityFile,
                ));
                rows.push(field(
                    fl!("sessions-proxy-jump"),
                    &editor.proxy_jump,
                    Field::ProxyJump,
                ));
                rows.push(field(
                    fl!("sessions-keepalive"),
                    &editor.keepalive,
                    Field::Keepalive,
                ));
                rows.push(field(
                    fl!("sessions-timeout"),
                    &editor.timeout,
                    Field::Timeout,
                ));
                rows.push(field(
                    fl!("sessions-tunnels"),
                    &editor.tunnels,
                    Field::Tunnels,
                ));
                if credentials::AVAILABLE {
                    rows.push(
                        widget::column::with_capacity(2)
                            .push(widget::text::caption(if editor.has_secret {
                                fl!("sessions-secret-stored")
                            } else {
                                fl!("sessions-secret")
                            }))
                            .push(
                                widget::secure_input(
                                    "",
                                    editor.secret.unsecure(),
                                    Some(SessionsMessage::ToggleSecretVisible),
                                    !editor.secret_visible,
                                )
                                .on_input(|v| SessionsMessage::Secret(SecUtf8::from(v))),
                            )
                            .spacing(2)
                            .into(),
                    );
                    if editor.has_secret {
                        rows.push(
                            widget::checkbox(editor.remove_secret)
                                .label(fl!("sessions-secret-remove"))
                                .on_toggle(SessionsMessage::RemoveSecret)
                                .into(),
                        );
                    }
                }
            } else {
                rows.push(field(
                    fl!("sessions-command"),
                    &editor.command,
                    Field::Command,
                ));
                rows.push(field(
                    fl!("sessions-directory"),
                    &editor.directory,
                    Field::Directory,
                ));
            }
            rows.push(field(fl!("sessions-tags"), &editor.tags, Field::Tags));
            rows.push(
                widget::checkbox(editor.favorite)
                    .label(fl!("sessions-favorite"))
                    .on_toggle(SessionsMessage::Favorite)
                    .into(),
            );
        }
        rows.push(
            widget::column::with_capacity(2)
                .push(widget::text::caption(fl!("sessions-folder")))
                .push(widget::dropdown(
                    editor.parent_labels.clone(),
                    Some(editor.parent),
                    SessionsMessage::ParentChoice,
                ))
                .spacing(2)
                .into(),
        );
        if let Some(error) = &editor.error {
            rows.push(widget::text::caption(error.clone()).into());
        }
        rows.push(
            widget::row::with_capacity(2)
                .push(widget::button::suggested(fl!("save")).on_press(SessionsMessage::Save))
                .push(widget::button::standard(fl!("cancel")).on_press(SessionsMessage::Cancel))
                .spacing(spacing.space_xs)
                .into(),
        );
        let form = widget::column::with_children(rows)
            .spacing(spacing.space_xs)
            // Room for the scrollbar, which overlays the content.
            .padding(cosmic::iced::Padding::ZERO.right(spacing.space_s));
        widget::scrollable(form).height(Length::Fill).into()
    }

    fn delete_view<'a>(
        &'a self,
        target: &'a Target,
        label: &'a str,
        contents: usize,
    ) -> Element<'a, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let body = match target {
            Target::Session(_) => fl!("sessions-delete-session-body", name = label),
            Target::Folder(_) => fl!(
                "sessions-delete-folder-body",
                name = label,
                count = contents
            ),
        };
        widget::column::with_capacity(3)
            .push(widget::text::heading(fl!("sessions-delete")))
            .push(widget::text::body(body))
            .push(
                widget::row::with_capacity(2)
                    .push(
                        widget::button::destructive(fl!("sessions-delete"))
                            .on_press(SessionsMessage::ConfirmDelete),
                    )
                    .push(widget::button::standard(fl!("cancel")).on_press(SessionsMessage::Cancel))
                    .spacing(spacing.space_xs),
            )
            .spacing(spacing.space_xs)
            .into()
    }
}

fn optional_number<T: std::str::FromStr>(
    text: &str,
    error: impl Fn() -> String,
) -> Result<Option<T>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().map(Some).map_err(|_| error())
}

fn ssh_target(editor: &Editor) -> Result<SshTarget, String> {
    let invalid = |field: String| move || fl!("sessions-number-invalid", field = field.clone());
    Ok(SshTarget {
        host: editor.host.clone(),
        port: optional_number(&editor.port, invalid(fl!("sessions-port")))?,
        user: editor.user.clone(),
        auth: AuthMethod::ALL
            .get(editor.auth)
            .copied()
            .unwrap_or_default(),
        identity_file: editor.identity_file.clone(),
        proxy_jump: editor.proxy_jump.clone(),
        keepalive: optional_number(&editor.keepalive, invalid(fl!("sessions-keepalive")))?,
        connect_timeout: optional_number(&editor.timeout, invalid(fl!("sessions-timeout")))?,
    })
}

/// Writes a session and its keyring secret.
///
/// The keyring is written before the database records that a secret exists,
/// and a new session whose secret cannot be stored is removed again, so the
/// database never points to a secret that is not there.
async fn save_session(
    store: Store,
    id: Option<String>,
    draft: SessionDraft,
    secret: Option<SecUtf8>,
    drop_secret: bool,
) -> Result<(), StoreError> {
    let label = draft.name.trim().to_string();
    let created = id.is_none();
    let id = match id {
        Some(id) => {
            let update_id = id.clone();
            store
                .run(move |c| store::update_session(c, &update_id, &draft))
                .await?;
            id
        }
        None => store.run(move |c| store::create_session(c, &draft)).await?,
    };
    if let Some(secret) = secret {
        if let Err(error) = credentials::store(id.clone(), label, secret).await {
            if created {
                // Keep "save" all-or-nothing for new sessions.
                let id = id.clone();
                let _ = store.run(move |c| store::delete_session(c, &id)).await;
            }
            return Err(StoreError::Unavailable(error));
        }
        return store
            .run(move |c| store::set_credential(c, &id, true))
            .await;
    }
    if drop_secret {
        credentials::delete(vec![id.clone()])
            .await
            .map_err(StoreError::Unavailable)?;
        return store
            .run(move |c| store::set_credential(c, &id, false))
            .await;
    }
    Ok(())
}

/// Writes a file readable only by the user (exports describe infrastructure).
fn write_private(path: &std::path::Path, contents: &str) -> Result<(), String> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.write_all(contents.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))
}
