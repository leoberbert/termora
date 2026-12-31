// SPDX-License-Identifier: GPL-3.0-only

//! Sidebar with the session tree: state, update logic and view.

use super::export_view::{self, Export, ExportMessage, Exported};
use super::foreign_secrets;
use super::import_view::{ImportMessage, Outcome, Review, Secret, Written};
use super::{
    Catalog, HistoryEntry, LaunchSpec, Protocol, Row, Session, SessionDraft, interchange,
    sftp_view::{SftpMessage, SftpRequest, SftpView},
    store::{self, Store, StoreError},
};
use crate::{
    Message,
    access::{self, Kind as Control, TabStep, access},
    connections::{
        credentials,
        ssh::{AuthMethod, Client, SshTarget},
        ssh_config::{self, Inherited, Value},
        tunnels::{self, Kind, Tunnel},
    },
    fl, row_actions,
    tree_view::{
        self, Cursor, DOUBLE_CLICK, MenuEntry, Nav, RowStyle, SECTION_ALL, SECTION_FAVORITES,
        SECTION_RECENT, Step, chevron, empty_state, icon_action, muted_color, muted_icon,
        name_label, with_menu,
    },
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
}

impl Field {
    /// Hint for empty fields: what an empty value means or the format.
    fn placeholder(self) -> String {
        match self {
            Self::Host => fl!("editor-host-placeholder"),
            Self::Port => "22".into(),
            Self::User => fl!("editor-user-placeholder"),
            Self::IdentityFile => fl!("editor-identity-placeholder"),
            Self::Command => fl!("editor-command-placeholder"),
            Self::Directory => fl!("editor-directory-placeholder"),
            Self::ProxyJump => fl!("editor-jump-placeholder"),
            Self::Keepalive | Self::Timeout => fl!("editor-optional"),
            Self::Tags => fl!("editor-tags-placeholder"),
            Self::Name | Self::Description => String::new(),
        }
    }

    /// What `~/.ssh/config` gives this field when it is left empty. The host
    /// itself is always the session's own.
    fn inherited(self, from: &Inherited) -> &Value {
        match self {
            Self::User => &from.user,
            Self::Port => &from.port,
            Self::IdentityFile => &from.identity_file,
            Self::ProxyJump => &from.proxy_jump,
            Self::Keepalive => &from.keepalive,
            Self::Timeout => &from.connect_timeout,
            _ => &Value::Unset,
        }
    }

    /// Editor category that shows this field.
    fn page(self) -> Page {
        match self {
            Self::Name
            | Self::Command
            | Self::Directory
            | Self::Host
            | Self::Port
            | Self::User
            | Self::IdentityFile => Page::General,
            Self::ProxyJump | Self::Keepalive | Self::Timeout => Page::Connection,
            Self::Description | Self::Tags => Page::Organization,
        }
    }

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
        })
    }
}

/// Fields of the tunnel form in the session editor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TunnelField {
    BindAddress,
    BindPort,
    Host,
    Port,
}

impl TunnelField {
    fn id(self) -> widget::Id {
        widget::Id::new(match self {
            Self::BindAddress => "tunnel-field-bind-address",
            Self::BindPort => "tunnel-field-bind-port",
            Self::Host => "tunnel-field-host",
            Self::Port => "tunnel-field-port",
        })
    }
}

/// A forwarding being added or changed in the session editor.
#[derive(Clone, Debug)]
struct TunnelForm {
    /// Position in the editor's list when changing an existing one.
    index: Option<usize>,
    kind: Kind,
    bind_address: String,
    bind_port: String,
    host: String,
    port: String,
    error: Option<(TunnelField, String)>,
}

impl TunnelForm {
    /// Suggested values for a new forwarding; editable, not reserved.
    fn new(kind: Kind) -> Self {
        Self {
            index: None,
            kind,
            bind_address: "127.0.0.1".into(),
            bind_port: match kind {
                Kind::Local => "8080",
                Kind::Remote => "9000",
                Kind::Dynamic => "1080",
            }
            .into(),
            host: if kind == Kind::Dynamic {
                String::new()
            } else {
                "127.0.0.1".into()
            },
            port: String::new(),
            error: None,
        }
    }

    fn from_tunnel(index: usize, t: &Tunnel) -> Self {
        let (host, port) = t
            .target
            .as_ref()
            .map(|(h, p)| (h.clone(), p.to_string()))
            .unwrap_or_default();
        Self {
            index: Some(index),
            kind: t.kind,
            bind_address: t.bind_address.clone(),
            bind_port: t.bind_port.to_string(),
            host,
            port,
            error: None,
        }
    }

    /// The forwarding this form describes, checked against the `others` of
    /// the same session; errors name the field to focus.
    fn tunnel(&self, others: &[Tunnel]) -> Result<Tunnel, (TunnelField, String)> {
        let port = |field: TunnelField, text: &str| match text.trim().parse::<u16>() {
            Ok(port) if port > 0 => Ok(port),
            _ => Err((field, fl!("tunnel-invalid-port", value = text.trim()))),
        };
        let bind_address = self.bind_address.trim().to_string();
        if !tunnels::listen_address_ok(&bind_address) {
            return Err((
                TunnelField::BindAddress,
                fl!("tunnel-invalid-address", address = bind_address),
            ));
        }
        let bind_port = port(TunnelField::BindPort, &self.bind_port)?;
        let target = if self.kind == Kind::Dynamic {
            None
        } else {
            let host = self.host.trim().to_string();
            if !tunnels::host_ok(&host) {
                return Err((TunnelField::Host, fl!("tunnel-invalid-host", host = host)));
            }
            Some((host, port(TunnelField::Port, &self.port)?))
        };
        let tunnel = Tunnel {
            kind: self.kind,
            bind_address,
            bind_port,
            target,
        };
        // Same rule as the stored list.
        if others.iter().any(|o| tunnel.conflicts(o)) {
            return Err((
                TunnelField::BindPort,
                fl!("tunnel-duplicate-port", port = bind_port),
            ));
        }
        Ok(tunnel)
    }
}

#[derive(Clone, Debug)]
pub enum SessionsMessage {
    Loaded(Result<Catalog, StoreError>),
    /// A change made outside the dialogs finished: only the catalog changes.
    Mutated(Result<(), StoreError>),
    /// The open editor or delete question was stored.
    Saved(Result<(), StoreError>),
    /// Try to open the database again.
    Reload,
    /// The keyring refused to forget a deleted session's password.
    SecretKept(String),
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
    SecretChoice(SecretAction),
    /// Shows or hides the stored secret of the session being edited.
    ShowSecret(bool),
    SecretRead(String, Result<Option<SecUtf8>, credentials::Error>),
    Save,
    Cancel,
    Duplicate(String),
    ToggleFavorite(String),
    AskDelete(Target),
    ConfirmDelete,
    Surface(cosmic::surface::Action<SessionsMessage>),
    /// The context menu of a row, asked for with the keyboard.
    Actions(Option<widget::Id>, Vec<(String, SessionsMessage)>),
    /// A panel text field took focus; the app unfocuses the terminal so it
    /// stops receiving keystrokes.
    InputFocus,
    /// Click on a session row: selects it; a second click opens it.
    Select(&'static str, String),
    ToggleSection(&'static str),
    /// A navigation key while the tree has keyboard focus.
    Nav(Nav),
    Scrolled(cosmic::iced::widget::scrollable::Viewport),
    StartTunnels(String),
    /// Start a group whose listeners may be reachable from the network,
    /// after the user confirmed it.
    ConfirmTunnels,
    StopTunnels(String),
    /// Show a session's group in the Tunnels view.
    ManageTunnels(String),
    TunnelFilter(String),
    ToggleTunnelGroup(String),
    ToggleTunnelDetails(String),
    /// The add button of the Tunnels view: pick the session to configure.
    PickTunnelSession,
    EditTunnels(String),
    CopyText(String),
    TunnelAdd,
    TunnelEdit(usize),
    TunnelRemove(usize),
    TunnelKind(Kind),
    TunnelInput(TunnelField, String),
    TunnelApply,
    TunnelFormCancel,
    /// Drop a stored tunnel list the editor cannot represent.
    TunnelLegacyDiscard,
    /// Saving changes a running group: stop it first, then save.
    StopAndSave,
    KeepRunning,
    OpenSftp(String),
    /// `sftp` in a tab, with its own commands.
    OpenSftpTerminal(String),
    Sftp(SftpMessage),
    HistorySearch(String),
    /// Result filter: 0 is any, then the results present.
    HistoryOutcome(usize),
    HistoryClearFilters,
    HistoryMore,
    AskClearHistory,
    ClearHistory,
    WorkspaceName(String),
    SaveWorkspace,
    OpenWorkspace(String),
    DeleteWorkspace(String),
    ImportOpenSsh,
    /// `~/.ssh/config`, for the session being edited.
    SshConfigRead(Option<ssh_config::Config>),
    EditorPage(Page),
    DiscardChanges,
    KeepEditing,
    PickFile(Purpose),
    /// The app's file dialog returned.
    Picked(Purpose, Vec<PathBuf>),
    /// An import was read; the number tells it from one asked for later.
    ImportRead(u64, Result<Box<Review>, String>),
    Import(ImportMessage),
    AskExport,
    Export(ExportMessage),
    OpenExported,
    Exported(Result<Exported, String>),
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
    SftpDownloadDir,
    IdentityFile,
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
    /// Show the folder a file is in.
    OpenFolder(PathBuf),
    /// Show a session's files, in a tab connected to it.
    Browse(String),
    OpenSftp {
        /// The tab they are for.
        tab: u64,
        session_id: String,
        name: String,
        target: SshTarget,
        credential: bool,
    },
    /// Show the folder this tab's shell is in.
    TerminalFolder(u64),
    /// End the connection behind this control socket.
    CloseSftp(PathBuf),
    /// Bring the open file manager of this tab to the front.
    ShowSftp(u64),
}

/// Why a tunnel group stopped: a short explanation and OpenSSH's own lines.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TunnelError {
    pub summary: String,
    pub details: String,
}

impl TunnelError {
    pub fn new(details: String) -> Self {
        Self {
            summary: tunnels::summary(&details),
            details,
        }
    }

    /// For a group that was up: without a known cause, it says the
    /// connection ended instead of that the tunnels could not start.
    pub fn lost(details: String) -> Self {
        let mut error = Self::new(details);
        if error.summary == fl!("tunnel-error-unknown") {
            error.summary = fl!("tunnels-lost-summary");
        }
        error
    }
}

/// State of a session's tunnel group, reported by the app. No entry means
/// stopped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TunnelStatus {
    Starting,
    /// Every forwarding was confirmed by OpenSSH.
    Running,
    Stopping,
    /// Was running and ended on its own.
    Lost(TunnelError),
    /// Did not start.
    Failed(TunnelError),
}

impl TunnelStatus {
    /// A process exists for the group.
    pub fn active(&self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Stopping)
    }

    fn error(&self) -> Option<&TunnelError> {
        match self {
            Self::Lost(e) | Self::Failed(e) => Some(e),
            _ => None,
        }
    }
}

/// Side panel content, picked in the activity bar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum View {
    Sessions,
    Files,
    Tunnels,
    /// Drawn by the application, which owns the terminals.
    Broadcast,
    /// Drawn by the application, from [`crate::commands`].
    Commands,
    Workspaces,
    /// Drawn by the application: connections and [`crate::history`].
    History,
    Data,
}

impl View {
    pub const ALL: [Self; 8] = [
        Self::Sessions,
        Self::Files,
        Self::Tunnels,
        Self::Broadcast,
        Self::Commands,
        Self::Workspaces,
        Self::History,
        Self::Data,
    ];

    /// Stable name stored in the configuration.
    pub fn key(self) -> &'static str {
        match self {
            Self::Sessions => "sessions",
            Self::Files => "files",
            Self::Tunnels => "tunnels",
            Self::Broadcast => "broadcast",
            Self::Commands => "commands",
            Self::Workspaces => "workspaces",
            Self::History => "history",
            Self::Data => "data",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|v| v.key() == key)
            .unwrap_or(Self::Sessions)
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Sessions => "network-server-symbolic",
            Self::Files => "folder-open-symbolic",
            Self::Tunnels => "insert-link-symbolic",
            Self::Broadcast => "mail-send-symbolic",
            Self::Commands => "utilities-terminal-symbolic",
            Self::Workspaces => "view-grid-symbolic",
            Self::History => "document-open-recent-symbolic",
            Self::Data => "mail-send-receive-symbolic",
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::Sessions => fl!("sessions-title"),
            Self::Files => fl!("files-title"),
            Self::Tunnels => fl!("tunnels-title"),
            Self::Broadcast => fl!("broadcast-title"),
            Self::Commands => fl!("commands-title"),
            Self::Workspaces => fl!("workspaces-title"),
            Self::History => fl!("history-title"),
            Self::Data => fl!("data-title"),
        }
    }
}

const TREE_ID: &str = "sessions-tree";
const SECRET_ID: &str = "sessions-field-secret";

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
    tunnels: Vec<Tunnel>,
    /// A stored list the editor cannot represent, kept as is until the user
    /// discards it.
    tunnels_legacy: Option<String>,
    tunnel_form: Option<TunnelForm>,
    /// Saving would change a running tunnel group: ask to stop it first.
    confirm_stop: bool,
    /// Stop was asked; save once the group has stopped.
    save_after_stop: bool,
    /// New secret typed in this editor; empty keeps the stored one.
    secret: SecUtf8,
    secret_visible: bool,
    /// The session already has a keyring secret.
    has_secret: bool,
    /// What happens to a stored secret; never inferred from an empty field.
    secret_action: SecretAction,
    stored_secret: StoredSecret,
    /// `~/.ssh/config`, once read; `None` too if it could not be.
    ssh_config: Option<ssh_config::Config>,
    /// What it gives the current host.
    inherited: Inherited,
    /// Imported from an alias, which should still be in the file.
    imported_alias: Option<String>,
    parents: Vec<Option<String>>,
    parent_labels: Vec<String>,
    parent: usize,
    error: Option<String>,
    page: Page,
    /// Something changed since the editor opened.
    dirty: bool,
    /// Cancel was asked with unsaved changes; the dialog asks to confirm.
    confirm_discard: bool,
    /// Save is running (the keyring may be waiting for the user to unlock it).
    saving: bool,
}

impl Editor {
    fn find_inherited(&mut self) {
        self.inherited = self
            .ssh_config
            .as_ref()
            .map(|config| config.inherited(self.host.trim()))
            .unwrap_or_default();
    }

    /// Folders a key is likely in, best first: the one of the key in use,
    /// then OpenSSH's.
    fn key_folders(&self, home: &std::path::Path) -> Vec<PathBuf> {
        let own = self.identity_file.trim();
        let keys: Vec<&str> = if own.is_empty() {
            let inherited = self.inherited.identity_file.known().unwrap_or_default();
            inherited.split(", ").collect()
        } else {
            vec![own]
        };
        let mut folders: Vec<PathBuf> = keys
            .into_iter()
            .filter_map(|key| {
                let path = match key.strip_prefix("~/").or_else(|| key.strip_prefix("%d/")) {
                    Some(rest) => home.join(rest),
                    None => PathBuf::from(key),
                };
                let folder = path.parent()?;
                folder.is_absolute().then(|| folder.to_path_buf())
            })
            .collect();
        folders.push(home.join(".ssh"));
        folders
    }

    /// The alias this session was imported from is gone from the file.
    fn alias_missing(&self) -> bool {
        self.imported_alias.as_deref() == Some(self.host.trim())
            && !self.inherited.alias
            && self.ssh_config.as_ref().is_some_and(|c| !c.is_partial())
    }
}

/// The stored secret, which only leaves the keyring when asked to be seen.
#[derive(Clone, Debug, Default)]
enum StoredSecret {
    #[default]
    Hidden,
    Asking,
    Shown(SecUtf8),
    Failed(String),
}

/// Explicit choice for a session that already has a keyring secret.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SecretAction {
    #[default]
    Keep,
    Replace,
    Remove,
}

/// Categories of the session editor.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Page {
    #[default]
    General,
    Connection,
    Tunnels,
    Organization,
}

impl Page {
    fn pages(ssh: bool) -> &'static [Self] {
        if ssh {
            &[
                Self::General,
                Self::Connection,
                Self::Tunnels,
                Self::Organization,
            ]
        } else {
            &[Self::General, Self::Organization]
        }
    }

    /// The scrolling form of the page.
    fn id(self) -> widget::Id {
        widget::Id::new(match self {
            Self::General => "editor-general",
            Self::Connection => "editor-connection",
            Self::Tunnels => "editor-tunnels",
            Self::Organization => "editor-organization",
        })
    }

    fn title(self) -> String {
        match self {
            Self::General => fl!("editor-general"),
            Self::Connection => fl!("editor-connection"),
            Self::Tunnels => fl!("editor-tunnels"),
            Self::Organization => fl!("editor-organization"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::General => "document-properties-symbolic",
            Self::Connection => "network-wired-symbolic",
            Self::Tunnels => "insert-link-symbolic",
            Self::Organization => "starred-symbolic",
        }
    }
}

#[derive(Clone, Debug)]
enum Mode {
    Browse,
    Editing(Box<Editor>),
    Deleting {
        target: Target,
        label: String,
        contents: usize,
        /// Why the keyring did not forget the passwords.
        secret_error: Option<String>,
    },
    ClearingHistory,
    /// Choosing what to import.
    Importing(Box<Review>),
    Imported(Box<Outcome>),
    Exporting(Box<Export>),
    /// Starting a group with listeners that may be exposed.
    ConfirmTunnels(String),
}

/// The file manager of a tab.
struct Files {
    view: SftpView,
    /// Not shown; connection and transfers go on.
    hidden: bool,
    /// Below the terminal, it fills the central area.
    maximized: bool,
}

pub struct SessionsPanel {
    /// Started on first use so a hidden panel costs no thread, database or memory.
    store: Option<Store>,
    catalog: Catalog,
    /// Production sessions deleted while this window is open.
    deleted_production: HashSet<String>,
    history: ConnectionList,
    transfers: super::sftp_view::TransferSettings,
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
    tunnel_filter: String,
    /// Groups folded in the Tunnels view.
    tunnel_collapsed: HashSet<String>,
    /// Groups whose OpenSSH output is shown.
    tunnel_details: HashSet<String>,
    /// The Tunnels view lists sessions to add tunnels to.
    tunnel_pick: bool,
    /// File managers by the tab they were opened in.
    files: HashMap<u64, Files>,
    /// The focused tab, and the one whose file manager is on screen.
    focused_tab: Option<u64>,
    front: Option<u64>,
    workspace_name: String,
    /// Reading an import, and the latest one asked for.
    importing: bool,
    import_attempt: u64,
    data_error: Option<String>,
    /// Backup waiting for the place to save it, and whether it is being written.
    export: Option<Box<Export>>,
    exporting: bool,
    /// Backup saved last.
    exported: Option<Exported>,
    /// Session highlighted in the tree; independent of the active terminal.
    selected: Option<String>,
    last_click: Option<(String, std::time::Instant)>,
    /// Highlighted row, moved by clicks and arrow keys.
    cursor: Option<Cursor>,
    /// The tree takes navigation keys (set by clicking it, cleared when
    /// anything else takes focus).
    tree_focus: bool,
    /// Last scroll position and height of the tree, to keep the cursor visible.
    viewport: (f32, f32),
    /// Sessions with an established connection in some tab (set by the app).
    connected: HashSet<String>,
    collapsed: HashSet<String>,
    /// Current panel width, for truncating long names.
    width: f32,
}

fn to_app(message: SessionsMessage) -> Message {
    Message::Sessions(message)
}

impl SessionsPanel {
    pub fn new() -> Self {
        Self {
            store: None,
            deleted_production: HashSet::new(),
            history: ConnectionList::default(),
            transfers: super::sftp_view::TransferSettings::default(),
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
            tunnel_filter: String::new(),
            tunnel_collapsed: HashSet::new(),
            tunnel_details: HashSet::new(),
            tunnel_pick: false,
            files: HashMap::new(),
            focused_tab: None,
            front: None,
            workspace_name: String::new(),
            importing: false,
            import_attempt: 0,
            data_error: None,
            export: None,
            exporting: false,
            exported: None,
            selected: None,
            last_click: None,
            cursor: None,
            tree_focus: false,
            viewport: (0.0, 0.0),
            connected: HashSet::new(),
            collapsed: HashSet::new(),
            width: crate::config::PANEL_WIDTH_DEFAULT as f32,
        }
    }

    /// Restores the persisted view, expanded folders and collapsed sections.
    pub fn restore(&mut self, view: &str, expanded: &[String], collapsed: &[String]) {
        self.view = View::from_key(view);
        self.expanded = expanded.iter().cloned().collect();
        self.collapsed = collapsed.iter().cloned().collect();
    }

    pub fn current_view(&self) -> View {
        self.view
    }

    pub fn set_view(&mut self, view: View) {
        self.view = view;
    }

    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    /// Expanded folders and collapsed sections, sorted, for persistence.
    pub fn tree_state(&self) -> (Vec<String>, Vec<String>) {
        let mut expanded: Vec<String> = self.expanded.iter().cloned().collect();
        expanded.sort_unstable();
        let mut collapsed: Vec<String> = self.collapsed.iter().cloned().collect();
        collapsed.sort_unstable();
        (expanded, collapsed)
    }

    /// Updates which sessions have an established connection. Returns
    /// whether anything changed.
    pub fn set_connected(&mut self, connected: HashSet<String>) -> bool {
        if self.connected == connected {
            return false;
        }
        self.connected = connected;
        true
    }

    /// Whether navigation keys belong to the tree.
    pub fn tree_focused(&self) -> bool {
        self.tree_focus && matches!(self.mode, Mode::Browse) && self.view == View::Sessions
    }

    /// Something else (terminal, a field) took keyboard focus.
    pub fn blur_tree(&mut self) {
        self.tree_focus = false;
    }

    fn has_sections(&self) -> bool {
        self.filter.trim().is_empty() && (!self.favorites.is_empty() || !self.recent.is_empty())
    }

    /// Rows in display order, as the tree shows them.
    fn visible_items(&self) -> Vec<Cursor> {
        let session = |section, id: &String| Cursor {
            section,
            folder: false,
            id: id.clone(),
        };
        let mut items = Vec::new();
        if self.has_sections() {
            if !self.collapsed.contains(SECTION_FAVORITES) {
                items.extend(
                    self.favorites
                        .iter()
                        .map(|(id, _)| session(SECTION_FAVORITES, id)),
                );
            }
            if !self.collapsed.contains(SECTION_RECENT) {
                items.extend(
                    self.recent
                        .iter()
                        .map(|(id, _, _)| session(SECTION_RECENT, id)),
                );
            }
            if self.collapsed.contains(SECTION_ALL) {
                return items;
            }
        }
        items.extend(self.rows.iter().map(|row| match row {
            Row::Folder { id, .. } => Cursor {
                section: SECTION_ALL,
                folder: true,
                id: id.clone(),
            },
            Row::Item { id, .. } => session(SECTION_ALL, id),
        }));
        items
    }

    fn navigate(&mut self, nav: Nav) -> (Task<cosmic::Action<Message>>, Vec<Request>) {
        let items = self.visible_items();
        let step = tree_view::step(nav, &items, self.cursor.as_ref(), &self.expanded, |item| {
            if item.folder {
                self.catalog
                    .folder(&item.id)
                    .and_then(|f| f.parent_id.clone())
            } else if item.section == SECTION_ALL {
                self.catalog
                    .session(&item.id)
                    .and_then(|s| s.folder_id.clone())
            } else {
                None
            }
        });
        let (folder, id) = match (&step, &self.cursor) {
            (Step::Stay, _) => return (Task::none(), Vec::new()),
            (Step::Move(index), _) => return (self.move_cursor(&items, *index), Vec::new()),
            (_, Some(cursor)) => (cursor.folder, cursor.id.clone()),
            (_, None) => return (Task::none(), Vec::new()),
        };
        if step == Step::Toggle {
            return self.update(SessionsMessage::ToggleFolder(id));
        }
        self.tree_focus = false;
        if step == Step::Open {
            let sessions = self.catalog.session(&id).cloned().into_iter().collect();
            return self.open_specs(sessions);
        }
        self.update(if folder {
            SessionsMessage::EditFolder(id)
        } else {
            SessionsMessage::EditSession(id)
        })
    }

    fn move_cursor(&mut self, items: &[Cursor], index: usize) -> Task<cosmic::Action<Message>> {
        let item = items[index].clone();
        if !item.folder {
            self.selected = Some(item.id.clone());
        }
        self.cursor = Some(item);
        self.scroll_to(items, index)
    }

    /// Scrolls the tree just enough to show visible item `index`.
    fn scroll_to(&self, items: &[Cursor], index: usize) -> Task<cosmic::Action<Message>> {
        let section = items[index].section;
        let headers = if self.has_sections() {
            1 + usize::from(!self.favorites.is_empty() && section != SECTION_FAVORITES)
                + usize::from(!self.recent.is_empty() && section == SECTION_ALL)
        } else {
            0
        };
        let Some(y) = tree_view::scroll_offset(index, headers, self.viewport) else {
            return Task::none();
        };
        cosmic::iced::widget::scrollable::scroll_to(
            widget::Id::new(TREE_ID),
            cosmic::iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some(y),
            },
        )
    }

    fn is_cursor(&self, section: &'static str, folder: bool, id: &str) -> bool {
        self.cursor
            .as_ref()
            .is_some_and(|c| c.section == section && c.folder == folder && c.id == id)
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// A session counts as production when a tag or its folder path says so.
    pub fn is_production(&self, session_id: &str) -> bool {
        let Some(session) = self.catalog.session(session_id) else {
            return self.deleted_production.contains(session_id);
        };
        session.tags.iter().any(|t| marks_production(t))
            || marks_production(&self.catalog.folder_path(session.folder_id.as_deref()))
    }

    /// How to connect to a session as it is configured now.
    pub fn launch_spec(&self, session_id: &str) -> Option<LaunchSpec> {
        let session = self.catalog.session(session_id)?;
        let Protocol::Ssh(target) = &session.protocol else {
            return None;
        };
        Some(LaunchSpec {
            session_id: session.id.clone(),
            name: session.name.clone(),
            tab_name: None,
            files: false,
            production: false,
            kind: super::LaunchKind::Ssh {
                target: target.clone(),
                credential: session.credential,
                client: Client::Shell,
            },
        })
    }

    /// What a saved session of any kind opens.
    pub fn session_spec(&self, session_id: &str) -> Option<LaunchSpec> {
        self.catalog.session(session_id).map(Session::launch_spec)
    }

    /// Leaving now would cut tunnels or transfers short.
    pub fn work_running(&self) -> bool {
        self.tunnels_running() || self.transfers_pending() > 0
    }

    /// Stops the transfers before the window closes, without partial files.
    pub fn abort_transfers(&mut self) {
        for files in self.files.values_mut() {
            files.view.abort();
        }
    }

    pub fn tunnel_status(&self, session_id: &str) -> Option<&TunnelStatus> {
        self.tunnel_status.get(session_id)
    }

    /// Forwardings confirmed running, and the sessions they belong to.
    pub fn active_tunnels(&self) -> (usize, usize) {
        self.tunnel_status
            .iter()
            .filter(|(_, s)| **s == TunnelStatus::Running)
            .filter_map(|(id, _)| self.catalog.session(id))
            .map(|s| Tunnel::parse_list(&s.tunnels).map_or(0, |l| l.len()))
            .fold((0, 0), |(f, n), count| (f + count, n + 1))
    }

    /// Some group has a process (starting, running or stopping).
    pub fn tunnels_running(&self) -> bool {
        self.tunnel_status.values().any(TunnelStatus::active)
    }

    /// Records a group's new state. An editor waiting for the group to stop
    /// saves now.
    pub fn set_tunnel_status(
        &mut self,
        session_id: String,
        status: Option<TunnelStatus>,
    ) -> Task<cosmic::Action<Message>> {
        let stopped = status.is_none();
        match status {
            Some(status) => {
                self.tunnel_status.insert(session_id.clone(), status);
            }
            None => {
                self.tunnel_status.remove(&session_id);
            }
        }
        if stopped
            && let Mode::Editing(editor) = &mut self.mode
            && editor.save_after_stop
            && editor.id.as_deref() == Some(session_id.as_str())
        {
            editor.save_after_stop = false;
            editor.saving = false;
            return self.save();
        }
        Task::none()
    }

    /// Sessions under `target` whose tunnel group has a process.
    fn running_groups(&self, target: &Target) -> Vec<String> {
        let ids: Vec<String> = match target {
            Target::Session(id) => vec![id.clone()],
            Target::Folder(id) => self
                .catalog
                .sessions_in_subtree(id)
                .into_iter()
                .map(|s| s.id.clone())
                .collect(),
        };
        ids.into_iter()
            .filter(|id| self.tunnel_status.get(id).is_some_and(TunnelStatus::active))
            .collect()
    }

    /// Asks the app to start a session's group, once.
    fn start_tunnels(&mut self, id: String) -> Vec<Request> {
        if self
            .tunnel_status
            .get(&id)
            .is_some_and(TunnelStatus::active)
        {
            return Vec::new();
        }
        let Some(session) = self.catalog.session(&id) else {
            return Vec::new();
        };
        let Protocol::Ssh(target) = &session.protocol else {
            return Vec::new();
        };
        let request = Request::StartTunnels {
            session_id: id.clone(),
            name: session.name.clone(),
            target: target.clone(),
            credential: session.credential,
            tunnels: session.tunnels.clone(),
        };
        self.tunnel_details.remove(&id);
        self.tunnel_status.insert(id, TunnelStatus::Starting);
        vec![request]
    }

    /// The session of a tab's browser became production.
    pub fn mark_production(&mut self, tab: u64) {
        if let Some(files) = self.files.get_mut(&tab) {
            files.view.set_production(true);
        }
    }

    /// Shows a problem in a tab's browser, or in the panel without one.
    pub fn report_files(&mut self, tab: u64, error: String) {
        match self.files.get_mut(&tab) {
            Some(files) => {
                files.hidden = false;
                files.view.report(error);
            }
            None => self.error = Some(error),
        }
    }

    /// Gives a tab the browser of a server whose control connection is starting.
    pub fn open_sftp(&mut self, tab: u64, mut view: SftpView, production: bool) {
        if let Some(mut old) = self.files.remove(&tab) {
            old.view.stop_all();
            view.replace(old.view);
        }
        view.set_production(production);
        view.set_settings(self.transfers.clone());
        self.files.insert(
            tab,
            Files {
                view,
                hidden: false,
                maximized: false,
            },
        );
    }

    /// The tab has a file manager, even if hidden.
    pub fn files_open(&self, tab: u64) -> bool {
        self.files.contains_key(&tab)
    }

    /// Gives a local terminal the files of this computer, starting in the
    /// folder it is in.
    pub fn open_local_files(
        &mut self,
        tab: u64,
        dir: Option<PathBuf>,
    ) -> Task<cosmic::Action<Message>> {
        let mut view = SftpView::local(dir);
        let list = view.connected();
        self.open_sftp(tab, view, false);
        list
    }

    pub fn go_to_folder(
        &mut self,
        tab: u64,
        dir: Option<PathBuf>,
    ) -> Task<cosmic::Action<Message>> {
        let path = dir.and_then(|dir| dir.into_os_string().into_string().ok());
        match (self.files.get_mut(&tab), path) {
            (Some(files), Some(path)) => files.view.go(path),
            (Some(files), None) => {
                files.view.report(fl!("files-terminal-unknown"));
                Task::none()
            }
            (None, _) => Task::none(),
        }
    }

    /// Tells the files of a local terminal the folder its shell is in: they
    /// go along when it changes.
    pub fn follow_terminal(
        &mut self,
        tab: u64,
        dir: &std::path::Path,
    ) -> Task<cosmic::Action<Message>> {
        match (self.files.get_mut(&tab), dir.to_str()) {
            (Some(files), Some(path)) => files.view.follow(path),
            _ => Task::none(),
        }
    }

    /// The focused tab changed, or what the panes show. Its file manager comes
    /// to the front; without one, a tab still on screen in another pane keeps
    /// its own there, so that a split does not make it come and go.
    pub fn set_front(
        &mut self,
        focused: Option<u64>,
        shown: &[u64],
    ) -> Task<cosmic::Action<Message>> {
        self.focused_tab = focused;
        let visible = |tab: &u64| self.files.get(tab).is_some_and(|files| !files.hidden);
        let front = focused
            .filter(visible)
            .or(self.front.filter(|tab| shown.contains(tab) && visible(tab)))
            .or(focused);
        if front == self.front {
            return Task::none();
        }
        self.front = front;
        self.sftp()
            .map_or_else(Task::none, SftpView::restore_scroll)
    }

    fn front_files(&self) -> Option<&Files> {
        self.files.get(&self.front?)
    }

    fn front_files_mut(&mut self) -> Option<&mut Files> {
        self.files.get_mut(&self.front?)
    }

    /// The browser on screen, or that would be if it was not hidden.
    fn sftp(&self) -> Option<&SftpView> {
        self.front_files().map(|files| &files.view)
    }

    /// The browser on screen belongs to this tab.
    pub fn is_front(&self, tab: u64) -> bool {
        self.front == Some(tab)
    }

    pub fn sftp_visible(&self) -> bool {
        self.front_files().is_some_and(|files| !files.hidden)
    }

    /// Escape inside the SFTP browser closes its open form first.
    pub fn cancel_sftp_form(&mut self) -> bool {
        self.front_files_mut()
            .is_some_and(|files| files.view.cancel_form())
    }

    pub fn show_sftp(&mut self) {
        if let Some(files) = self.front_files_mut() {
            files.hidden = false;
        }
    }

    /// Shows or hides the browser.
    pub fn toggle_sftp(&mut self) {
        if let Some(files) = self.front_files_mut() {
            files.hidden = !files.hidden;
        }
    }

    /// Shows the focused tab's browser if another pane's took its place;
    /// `false` if there is nothing to do.
    pub fn raise_focused(&mut self) -> bool {
        let Some(tab) = self.focused_tab.filter(|tab| !self.is_front(*tab)) else {
            return false;
        };
        match self.files.get_mut(&tab) {
            Some(files) => {
                files.hidden = false;
                true
            }
            None => false,
        }
    }

    pub fn files_maximized(&self) -> bool {
        self.front_files()
            .is_some_and(|files| files.maximized && !files.hidden)
    }

    /// Bottom file manager for the given room.
    pub fn files_bottom(
        &self,
        window_id: Option<window::Id>,
        width: f32,
    ) -> Option<Element<'_, SessionsMessage>> {
        self.front_files().map(|files| {
            files
                .view
                .view_bottom(window_id, width, files.maximized)
                .map(files.view.addressed())
                .map(SessionsMessage::Sftp)
        })
    }

    /// Preferences for this and later file managers.
    pub fn set_transfer_settings(
        &mut self,
        settings: super::sftp_view::TransferSettings,
    ) -> Task<cosmic::Action<Message>> {
        self.transfers = settings.clone();
        for files in self.files.values_mut() {
            files.view.set_settings(settings.clone());
        }
        // More may run now; what runs already is never stopped.
        self.pump_all()
    }

    /// Shows the file manager on one of its tabs.
    pub fn show_files(&mut self, tab: super::sftp_view::FilesTab) {
        if let Some(files) = self.front_files_mut() {
            files.hidden = false;
            files.view.show_tab(tab);
        }
    }

    /// Session whose files are asked for from a tab connected to it, if the
    /// tab does not show them yet. A session edited since then would lead to
    /// another server, and leaving one mid-transfer would stop it.
    pub fn files_to_open(
        &self,
        tab: u64,
        connection: &crate::connections::Connection,
    ) -> Option<String> {
        let session = self.catalog.session(&connection.session_id)?;
        if session.protocol != Protocol::Ssh(connection.target.clone()) {
            return None;
        }
        let stays = self.files.get(&tab).is_some_and(|files| {
            let view = &files.view;
            view.target() == Some(&connection.target)
                || (view.is_alive() && view.pending_transfers() > 0)
        });
        (!stays).then(|| session.id.clone())
    }

    /// Connects a tab's file manager to a session as it is configured now.
    pub fn files_request(&mut self, tab: u64, id: &str) -> Option<Request> {
        let session = self.catalog.session(id)?;
        let Protocol::Ssh(target) = &session.protocol else {
            return None;
        };
        if let Some(old) = self.files.get(&tab).map(|files| &files.view)
            && old.is_alive()
        {
            // Already open: show it again.
            if old.session_id == id && old.target() == Some(target) {
                return Some(Request::ShowSftp(tab));
            }
            // Switching servers would stop transfers to the current one.
            if old.pending_transfers() > 0 {
                self.error = Some(fl!("sftp-busy", name = old.name.as_str()));
                return None;
            }
        }
        Some(Request::OpenSftp {
            tab,
            session_id: session.id.clone(),
            name: session.name.clone(),
            target: target.clone(),
            credential: session.credential,
        })
    }

    /// Shows a tab's own browser, however it was left.
    pub fn show_files_of(&mut self, tab: u64, page: super::sftp_view::FilesTab) {
        if let Some(files) = self.files.get_mut(&tab) {
            files.hidden = false;
            files.view.show_tab(page);
        }
    }

    pub fn has_sftp(&self) -> bool {
        self.front_files().is_some()
    }

    pub fn sftp_view(
        &self,
        window_id: Option<window::Id>,
        width: f32,
    ) -> Option<Element<'_, SessionsMessage>> {
        self.sftp().map(|view| {
            view.view(window_id, width, true)
                .map(view.addressed())
                .map(SessionsMessage::Sftp)
        })
    }

    /// Queued and running transfers of the browser on screen, if it is of a
    /// server.
    pub fn front_transfers(&self) -> Option<usize> {
        self.sftp()
            .filter(|view| !view.is_local())
            .map(SftpView::pending_transfers)
    }

    /// Queued and running transfers of a tab.
    pub fn tab_transfers(&self, tab: u64) -> usize {
        self.files
            .get(&tab)
            .map_or(0, |files| files.view.pending_transfers())
    }

    fn transfers_running(&self) -> usize {
        self.files
            .values()
            .map(|files| files.view.running_transfers())
            .sum()
    }

    /// Starts what waits in any tab: the limit of transfers at once is for
    /// all of them together.
    fn pump_all(&mut self) -> Task<cosmic::Action<Message>> {
        let mut running = self.transfers_running();
        let mut tasks = Vec::new();
        for files in self.files.values_mut() {
            let own = files.view.running_transfers();
            files.view.set_elsewhere(running - own);
            tasks.push(files.view.pump());
            running = running - own + files.view.running_transfers();
        }
        Task::batch(tasks)
    }

    pub fn transfers_pending(&self) -> usize {
        self.files
            .values()
            .map(|files| files.view.pending_transfers())
            .sum()
    }

    /// Tabs with transfers, and the names of their servers.
    pub fn busy_files(&self) -> Vec<(u64, &str)> {
        let mut busy: Vec<_> = self
            .files
            .iter()
            .filter(|(_, files)| files.view.pending_transfers() > 0)
            .map(|(tab, files)| (*tab, files.view.name.as_str()))
            .collect();
        busy.sort_unstable();
        busy
    }

    /// Control socket of the connection a tab's browser uses.
    pub fn sftp_control(&self, tab: u64) -> Option<PathBuf> {
        let control = self.files.get(&tab)?.view.control()?;
        Some(control.to_path_buf())
    }

    fn sftp_using(&mut self, control: &std::path::Path) -> Option<&mut SftpView> {
        self.files
            .values_mut()
            .map(|files| &mut files.view)
            .find(|view| view.control() == Some(control))
    }

    pub fn sftp_connected(&mut self, control: &std::path::Path) -> Task<cosmic::Action<Message>> {
        self.sftp_using(control)
            .map_or_else(Task::none, SftpView::connected)
    }

    /// The file picker could not be opened for what was just asked.
    pub fn forget_pick(&mut self) {
        self.export = None;
        for files in self.files.values_mut() {
            files.view.forget_pick();
        }
    }

    pub fn sftp_failed(&mut self, control: &std::path::Path, message: String) {
        if let Some(view) = self.sftp_using(control) {
            view.failed(message);
        }
    }

    /// The tab was closed. Returns the connection to end now, unless partial
    /// files are still being removed through it.
    pub fn close_files(&mut self, tab: u64) -> Option<PathBuf> {
        let files = self.files.get_mut(&tab)?;
        let done = files.view.close();
        let control = files.view.control().map(PathBuf::from);
        if !done {
            return None;
        }
        self.files.remove(&tab);
        control
    }

    pub fn needs_tick(&self) -> bool {
        self.files
            .values()
            .any(|files| files.view.has_active_transfers())
    }

    pub fn record_history(&mut self, entry: HistoryEntry) -> Task<cosmic::Action<Message>> {
        // History is written even if the panel was never opened.
        self.mutate(move |c| store::record_history(c, &entry))
    }

    /// Where the file picker starts, when what is asked for has a usual place.
    pub fn start_folder(&self, purpose: Purpose) -> Option<PathBuf> {
        let home = std::env::home_dir()?;
        let folders = match (purpose, &self.mode) {
            (Purpose::IdentityFile, Mode::Editing(editor)) => editor.key_folders(&home),
            (Purpose::ImportZash, _) => vec![
                // Flatpak gives the application a configuration of its own.
                std::env::var_os("HOST_XDG_CONFIG_HOME")
                    .or_else(|| {
                        crate::host::flatpak_id()
                            .is_none()
                            .then(|| std::env::var_os("XDG_CONFIG_HOME"))
                            .flatten()
                    })
                    .map_or_else(|| home.join(".config"), PathBuf::from)
                    .join("zashterminal"),
            ],
            _ => return None,
        };
        folders.into_iter().find(|folder| folder.is_dir())
    }

    pub fn save_workspace(
        &mut self,
        name: String,
        ids: Vec<String>,
    ) -> Task<cosmic::Action<Message>> {
        self.workspace_name.clear();
        self.mutate(move |c| store::save_workspace(c, &name, &ids))
    }

    /// Reads what could be imported; nothing is written before the user chose.
    fn import(
        &mut self,
        source: String,
        origin: PathBuf,
        read: impl FnOnce(&std::path::Path) -> Result<interchange::ImportPlan, String> + Send + 'static,
    ) -> Task<cosmic::Action<Message>> {
        self.import_attempt += 1;
        self.importing = true;
        self.data_error = None;
        self.exported = None;
        let attempt = self.import_attempt;
        let (done, review) = cosmic::iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let review = read(&origin)
                .map(|plan| Box::new(Review::new(source, origin.display().to_string(), plan)));
            let _ = done.send(review);
        });
        cosmic::task::future(async move {
            let review = review
                .await
                .unwrap_or_else(|_| Err(fl!("import-unreadable")));
            to_app(SessionsMessage::ImportRead(attempt, review))
        })
    }

    /// Writes a backup, with the passwords if they were asked for. If the
    /// keyring does not give them, nothing is written: a backup without what
    /// was chosen would only be noticed when restoring it.
    fn write_backup(&mut self, export: &Export, path: PathBuf) -> Task<cosmic::Action<Message>> {
        self.exporting = true;
        self.data_error = None;
        self.exported = None;
        let catalog = self.catalog.clone();
        let passphrase = export.passphrase().cloned();
        cosmic::task::future(async move {
            let result = async {
                let mut missing = Vec::new();
                let mut passwords = None;
                if let Some(passphrase) = passphrase {
                    let (ids, names): (Vec<String>, Vec<String>) = catalog
                        .sessions
                        .iter()
                        .filter(|s| s.credential)
                        .map(|s| (s.id.clone(), s.name.clone()))
                        .unzip();
                    let found = credentials::load_all(&ids)
                        .await
                        .map_err(|e| e.to_string())?;
                    let named = credentials::load_named().await.map_err(|e| e.to_string())?;
                    let mut by_session = HashMap::with_capacity(ids.len());
                    for ((id, name), secret) in ids.into_iter().zip(names).zip(found) {
                        match secret {
                            Some(secret) => {
                                by_session.insert(id, secret);
                            }
                            None => missing.push(name),
                        }
                    }
                    passwords = Some(interchange::Passwords {
                        by_session,
                        named,
                        passphrase,
                    });
                }
                let (done, written) = cosmic::iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || {
                    let written = interchange::export(&catalog, passwords.as_ref())
                        .and_then(|json| write_private(&path, &json))
                        .map(|()| Exported {
                            path,
                            passwords: passwords.map_or(0, |p| p.by_session.len() + p.named.len()),
                            missing,
                        });
                    let _ = done.send(written);
                });
                written
                    .await
                    .unwrap_or_else(|_| Err(fl!("data-export-not-closed")))
            };
            to_app(SessionsMessage::Exported(result.await))
        })
    }

    /// Hands imported passwords to the keyring and marks their sessions.
    fn keep_secrets(&mut self, mut secrets: Vec<Secret>) -> Task<cosmic::Action<Message>> {
        if secrets.is_empty() {
            return Task::none();
        }
        let store = self.store().clone();
        cosmic::task::future(async move {
            let (mut stored, error) = credentials::store_all(&secrets).await;
            let mut error = error.map(|e| e.to_string());
            let ids: Vec<String> = secrets[..stored].iter().map(|s| s.0.clone()).collect();
            let marked = store.run(move |c| {
                ids.iter()
                    .try_for_each(|id| store::set_credential(c, id, true))
            });
            if let Err(e) = marked.await {
                // Unmarked, they would not be used: all of them again.
                stored = 0;
                error = Some(e.to_string());
            }
            to_app(SessionsMessage::Import(ImportMessage::Kept(
                stored,
                secrets.split_off(stored),
                error,
            )))
        })
    }

    /// Hands the entries of a backup to the Passwords menu.
    fn keep_named(&mut self, named: Vec<(String, SecUtf8)>) -> Task<cosmic::Action<Message>> {
        if named.is_empty() {
            return Task::none();
        }
        cosmic::task::future(async move {
            let result = credentials::store_named(&named).await;
            to_app(SessionsMessage::Import(ImportMessage::NamedKept(
                result.map_err(|e| e.to_string()),
            )))
        })
    }

    fn update_import(&mut self, message: ImportMessage) -> Task<cosmic::Action<Message>> {
        match (&mut self.mode, message) {
            (Mode::Importing(review), ImportMessage::Confirm) => {
                let Some(plan) = review.chosen().filter(|_| !review.writing) else {
                    return Task::none();
                };
                review.writing = true;
                review.error = None;
                let mut check = review.clone();
                let store = self.store().clone();
                cosmic::task::future(async move {
                    // Before anything is written: a wrong passphrase only
                    // needs to be typed again.
                    let opened = foreign_secrets::open(
                        &plan.sessions,
                        plan.backup.as_ref(),
                        &check.passphrase(),
                    )
                    .await;
                    if opened.wrong_passphrase {
                        check.writing = false;
                        check.wrong_passphrase();
                        return to_app(SessionsMessage::Import(ImportMessage::Changed(check)));
                    }
                    let work = store.run(move |c| {
                        // Another window may have changed the sessions.
                        if check.compare(&store::load_catalog(c)?) {
                            check.writing = false;
                            check.error = Some(fl!("import-changed"));
                            return Ok(Err(check));
                        }
                        let summary = if plan.sessions.is_empty() {
                            store::ImportSummary::default()
                        } else {
                            store::import_plan(c, &check.source, &plan)?
                        };
                        let secrets = (summary.ids.iter().zip(opened.secrets).zip(plan.sessions))
                            .filter_map(|((id, secret), session)| {
                                Some((id.clone()?, session.draft.name, secret?))
                            })
                            .collect();
                        Ok(Ok(Box::new(Written {
                            summary,
                            secrets,
                            named: opened.named,
                            unread: opened.unread,
                        })))
                    });
                    to_app(SessionsMessage::Import(match work.await {
                        Ok(Ok(written)) => ImportMessage::Written(Ok(written)),
                        Ok(Err(review)) => ImportMessage::Changed(review),
                        Err(error) => ImportMessage::Written(Err(error.to_string())),
                    }))
                })
            }
            (Mode::Importing(review), ImportMessage::Changed(now)) => {
                *review = now;
                self.reload()
            }
            (Mode::Importing(review), ImportMessage::Written(result)) => {
                review.writing = false;
                match result {
                    Ok(written) => {
                        let mut outcome = Box::new(review.outcome(*written));
                        let secrets = outcome.take_secrets();
                        let named = outcome.take_named();
                        self.mode = Mode::Imported(outcome);
                        return Task::batch([
                            self.reload(),
                            self.keep_secrets(secrets),
                            self.keep_named(named),
                        ]);
                    }
                    // One transaction: it was undone as a whole.
                    Err(error) => {
                        review.error = Some(format!("{}\n{error}", fl!("import-failed")));
                    }
                }
                self.reload()
            }
            (Mode::Imported(outcome), ImportMessage::Kept(count, left, error)) => {
                outcome.kept(count, left, error);
                self.reload()
            }
            (Mode::Imported(outcome), ImportMessage::NamedKept(result)) => {
                outcome.named_kept(result);
                Task::none()
            }
            (Mode::Imported(outcome), ImportMessage::RetryPasswords) => {
                let secrets = outcome.take_secrets();
                let named = outcome.take_named();
                Task::batch([self.keep_secrets(secrets), self.keep_named(named)])
            }
            // The dialog was closed; the sessions are there all the same.
            (_, ImportMessage::Written(_) | ImportMessage::Kept(..)) => self.reload(),
            (Mode::Importing(review), message) => {
                review.update(&message);
                Task::none()
            }
            (Mode::Imported(outcome), ImportMessage::ShowSkipped(on)) => {
                outcome.show_skipped(on);
                Task::none()
            }
            (Mode::Imported(outcome), ImportMessage::Reveal) => {
                let folder = outcome.summary.folder_id.clone();
                self.mode = Mode::Browse;
                self.view = View::Sessions;
                self.filter.clear();
                self.collapsed.remove(SECTION_ALL);
                self.expanded.insert(folder.clone());
                self.selected = Some(folder);
                self.refresh();
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Opens the database and loads the catalog the first time the panel is shown.
    pub fn ensure_loaded(&mut self) -> Task<cosmic::Action<Message>> {
        if self.store.is_some() {
            return Task::none();
        }
        self.store = Some(Store::start(store::default_path()));
        self.reload()
    }

    /// The database, shared with the saved commands.
    pub fn store(&mut self) -> &Store {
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

    /// Deletes a session or folder. Its passwords go first: once the rows are
    /// gone nothing would lead to them. `keep_secrets` deletes the rows even
    /// though the keyring refused.
    fn delete(&mut self, target: Target, keep_secrets: bool) -> Task<cosmic::Action<Message>> {
        let store = self.store().clone();
        cosmic::task::future(async move {
            if !keep_secrets {
                let of = target.clone();
                let ids = store
                    .run(move |c| match of {
                        Target::Session(id) => store::session_credentials(c, &id),
                        Target::Folder(id) => store::folder_credentials(c, &id),
                    })
                    .await;
                match ids {
                    Ok(ids) => {
                        if let Err(error) = credentials::delete(ids).await {
                            return to_app(SessionsMessage::SecretKept(error.to_string()));
                        }
                    }
                    Err(error) => return to_app(SessionsMessage::Saved(Err(error))),
                }
            }
            let result = store
                .run(move |c| match target {
                    Target::Session(id) => store::delete_session(c, &id),
                    Target::Folder(id) => store::delete_folder(c, &id),
                })
                .await;
            to_app(SessionsMessage::Saved(result))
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
        !matches!(self.mode, Mode::Browse) || self.sftp().is_some_and(SftpView::confirming_delete)
    }

    /// Tells apart dialogs that take each other's place.
    pub fn dialog_name(&self) -> &'static str {
        match &self.mode {
            Mode::Editing(editor) if editor.confirm_stop => "session-stop",
            Mode::Editing(editor) if editor.confirm_discard => "session-discard",
            Mode::Editing(editor) if editor.tunnel_form.is_some() => "session-tunnel",
            Mode::Editing(_) => "session-editor",
            Mode::Importing(_) => "session-import",
            Mode::Imported(_) => "session-imported",
            // Asking for the passwords leads to their passphrase.
            Mode::Exporting(export) if export.passphrase().is_some() => "session-export",
            _ => "session",
        }
    }

    /// Focus target when an editor opens.
    pub fn first_field(&self) -> widget::Id {
        match self.mode {
            Mode::Exporting(_) => widget::Id::new(export_view::FIELD_ID),
            _ => Field::Name.id(),
        }
    }

    /// Cancels an open editor or confirmation. Returns whether there was
    /// one. An editor with unsaved changes asks first; cancelling that
    /// question returns to the editor.
    pub fn cancel_pending(&mut self) -> bool {
        match &mut self.mode {
            Mode::Browse => return false,
            // It cannot be taken back halfway.
            Mode::Importing(review) if review.writing => return true,
            // Inner questions and forms close first.
            Mode::Editing(editor) if editor.confirm_stop => {
                editor.confirm_stop = false;
                return true;
            }
            Mode::Editing(editor) if editor.tunnel_form.is_some() => {
                editor.tunnel_form = None;
                return true;
            }
            Mode::Editing(editor) if editor.dirty => {
                editor.confirm_discard = !editor.confirm_discard;
                return true;
            }
            _ => {}
        }
        self.mode = Mode::Browse;
        true
    }

    /// A session was opened from outside the lists.
    pub fn record_opened(&mut self, id: String) -> Task<cosmic::Action<Message>> {
        self.mutate(move |c| store::record_opened(c, &[id]))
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
            SessionsMessage::Select(section, id) => {
                let now = std::time::Instant::now();
                let double = self.last_click.as_ref().is_some_and(|(last, at)| {
                    *last == id && now.duration_since(*at) < DOUBLE_CLICK
                });
                self.selected = Some(id.clone());
                self.cursor = Some(Cursor {
                    section,
                    folder: false,
                    id: id.clone(),
                });
                if double {
                    self.last_click = None;
                    self.tree_focus = false;
                    let sessions = self.catalog.session(&id).cloned().into_iter().collect();
                    return self.open_specs(sessions);
                }
                self.tree_focus = true;
                self.last_click = Some((id, now));
                Task::none()
            }
            SessionsMessage::Nav(nav) => return self.navigate(nav),
            SessionsMessage::Scrolled(viewport) => {
                self.viewport = (viewport.absolute_offset().y, viewport.bounds().height);
                Task::none()
            }
            SessionsMessage::ToggleSection(section) => {
                if !self.collapsed.remove(section) {
                    self.collapsed.insert(section.to_string());
                }
                Task::none()
            }
            SessionsMessage::StartTunnels(id) => {
                // Listeners that other machines may reach need a yes first.
                // A remote one always may: the server's GatewayPorts can widen
                // a loopback request, and that cannot be checked from here.
                let exposed = self
                    .catalog
                    .session(&id)
                    .and_then(|s| Tunnel::parse_list(&s.tunnels).ok())
                    .is_some_and(|list| list.iter().any(may_be_exposed));
                if exposed {
                    self.mode = Mode::ConfirmTunnels(id);
                    return (Task::none(), Vec::new());
                }
                return (Task::none(), self.start_tunnels(id));
            }
            SessionsMessage::ConfirmTunnels => {
                let Mode::ConfirmTunnels(id) = std::mem::replace(&mut self.mode, Mode::Browse)
                else {
                    return (Task::none(), Vec::new());
                };
                return (Task::none(), self.start_tunnels(id));
            }
            SessionsMessage::StopTunnels(id) => {
                if !self
                    .tunnel_status
                    .get(&id)
                    .is_some_and(TunnelStatus::active)
                {
                    return (Task::none(), Vec::new());
                }
                self.tunnel_status
                    .insert(id.clone(), TunnelStatus::Stopping);
                return (Task::none(), vec![Request::StopTunnels(id)]);
            }
            SessionsMessage::ManageTunnels(id) => {
                self.set_view(View::Tunnels);
                self.tunnel_collapsed.remove(&id);
                Task::none()
            }
            SessionsMessage::TunnelFilter(text) => {
                self.tunnel_filter = text;
                Task::none()
            }
            SessionsMessage::ToggleTunnelGroup(id) => {
                if !self.tunnel_collapsed.remove(&id) {
                    self.tunnel_collapsed.insert(id);
                }
                Task::none()
            }
            SessionsMessage::ToggleTunnelDetails(id) => {
                if !self.tunnel_details.remove(&id) {
                    self.tunnel_details.insert(id);
                }
                Task::none()
            }
            SessionsMessage::PickTunnelSession => {
                self.tunnel_pick = !self.tunnel_pick;
                Task::none()
            }
            SessionsMessage::EditTunnels(id) => {
                self.tunnel_pick = false;
                let task = self.start_editor(Some(id), false, None);
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.page = Page::Tunnels;
                }
                task
            }
            SessionsMessage::CopyText(text) => cosmic::iced::clipboard::write(text),
            SessionsMessage::TunnelAdd => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.tunnel_form = Some(TunnelForm::new(Kind::Local));
                    return (
                        widget::text_input::focus(TunnelField::BindPort.id()),
                        Vec::new(),
                    );
                }
                Task::none()
            }
            SessionsMessage::TunnelEdit(index) => {
                if let Mode::Editing(editor) = &mut self.mode
                    && let Some(tunnel) = editor.tunnels.get(index)
                {
                    editor.tunnel_form = Some(TunnelForm::from_tunnel(index, tunnel));
                }
                Task::none()
            }
            SessionsMessage::TunnelRemove(index) => {
                if let Mode::Editing(editor) = &mut self.mode
                    && index < editor.tunnels.len()
                {
                    editor.tunnels.remove(index);
                    editor.dirty = true;
                }
                Task::none()
            }
            SessionsMessage::TunnelKind(kind) => {
                if let Mode::Editing(editor) = &mut self.mode
                    && let Some(form) = &mut editor.tunnel_form
                    && form.kind != kind
                {
                    // A new forwarding takes the suggestions of its kind; one
                    // being changed keeps what was typed.
                    if form.index.is_none() {
                        *form = TunnelForm::new(kind);
                    } else {
                        form.kind = kind;
                        if kind == Kind::Dynamic {
                            form.host.clear();
                            form.port.clear();
                        }
                    }
                    form.error = None;
                }
                Task::none()
            }
            SessionsMessage::TunnelInput(field, value) => {
                if let Mode::Editing(editor) = &mut self.mode
                    && let Some(form) = &mut editor.tunnel_form
                {
                    match field {
                        TunnelField::BindAddress => form.bind_address = value,
                        TunnelField::BindPort => form.bind_port = value,
                        TunnelField::Host => form.host = value,
                        TunnelField::Port => form.port = value,
                    }
                    form.error = None;
                }
                Task::none()
            }
            SessionsMessage::TunnelApply => {
                if let Mode::Editing(editor) = &mut self.mode
                    && let Some(form) = &mut editor.tunnel_form
                {
                    let others: Vec<Tunnel> = editor
                        .tunnels
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| Some(*i) != form.index)
                        .map(|(_, t)| t.clone())
                        .collect();
                    match form.tunnel(&others) {
                        Ok(tunnel) => {
                            match form.index {
                                Some(i) if i < editor.tunnels.len() => editor.tunnels[i] = tunnel,
                                _ => editor.tunnels.push(tunnel),
                            }
                            editor.tunnel_form = None;
                            editor.dirty = true;
                        }
                        Err((field, error)) => {
                            form.error = Some((field, error));
                            return (widget::text_input::focus(field.id()), Vec::new());
                        }
                    }
                }
                Task::none()
            }
            SessionsMessage::TunnelFormCancel => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.tunnel_form = None;
                }
                Task::none()
            }
            SessionsMessage::TunnelLegacyDiscard => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.tunnels_legacy = None;
                    editor.dirty = true;
                }
                Task::none()
            }
            SessionsMessage::StopAndSave => {
                let Mode::Editing(editor) = &mut self.mode else {
                    return (Task::none(), Vec::new());
                };
                editor.confirm_stop = false;
                editor.save_after_stop = true;
                editor.saving = true;
                let Some(id) = editor.id.clone() else {
                    return (Task::none(), Vec::new());
                };
                self.tunnel_status
                    .insert(id.clone(), TunnelStatus::Stopping);
                return (Task::none(), vec![Request::StopTunnels(id)]);
            }
            SessionsMessage::KeepRunning => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.confirm_stop = false;
                }
                Task::none()
            }
            SessionsMessage::OpenSftpTerminal(id) => {
                let requests = self
                    .launch_spec(&id)
                    .map(|spec| Request::Launch(spec.with_client(Client::Sftp)))
                    .into_iter()
                    .collect();
                return (Task::none(), requests);
            }
            SessionsMessage::OpenSftp(id) => {
                return (Task::none(), vec![Request::Browse(id)]);
            }
            SessionsMessage::Sftp(message) => {
                let tab = match &message {
                    SftpMessage::For(epoch, _) => self
                        .files
                        .iter()
                        .find(|(_, files)| files.view.epoch() == *epoch)
                        .map(|(tab, _)| *tab),
                    _ => self.front,
                };
                let running = self.transfers_running();
                let Some((tab, files)) = tab.and_then(|tab| Some((tab, self.files.get_mut(&tab)?)))
                else {
                    return (Task::none(), Vec::new());
                };
                let elsewhere = running - files.view.running_transfers();
                files.view.set_elsewhere(elsewhere);
                let (task, request) = files.view.update(message);
                let requests = match request {
                    Some(SftpRequest::PickUpload) => vec![Request::Dialog(Purpose::SftpUpload)],
                    Some(SftpRequest::PickDownloadDir) => {
                        vec![Request::Dialog(Purpose::SftpDownloadDir)]
                    }
                    Some(SftpRequest::TerminalFolder) => vec![Request::TerminalFolder(tab)],
                    Some(SftpRequest::Hide) => {
                        files.hidden = true;
                        files.maximized = false;
                        Vec::new()
                    }
                    Some(SftpRequest::ToggleMaximize) => {
                        files.maximized = !files.maximized;
                        Vec::new()
                    }
                    Some(SftpRequest::Reconnect) => {
                        let id = files.view.session_id.clone();
                        self.files_request(tab, &id).into_iter().collect()
                    }
                    Some(SftpRequest::Close) => {
                        let control = files.view.control().map(PathBuf::from);
                        self.files.remove(&tab);
                        control.map(Request::CloseSftp).into_iter().collect()
                    }
                    None => Vec::new(),
                };
                return (Task::batch([task, self.pump_all()]), requests);
            }
            SessionsMessage::Tick => {
                for files in self.files.values_mut() {
                    files.view.tick();
                }
                Task::none()
            }
            SessionsMessage::HistorySearch(text) => {
                self.history.text = text;
                self.history.apply(&self.catalog.history);
                Task::none()
            }
            SessionsMessage::HistoryOutcome(index) => {
                self.history.outcome = index
                    .checked_sub(1)
                    .and_then(|i| self.history.outcomes.get(i).cloned());
                self.history.apply(&self.catalog.history);
                Task::none()
            }
            SessionsMessage::HistoryClearFilters => {
                self.history.text.clear();
                self.history.outcome = None;
                self.history.apply(&self.catalog.history);
                Task::none()
            }
            SessionsMessage::HistoryMore => {
                self.history.limit += HISTORY_PAGE;
                Task::none()
            }
            SessionsMessage::AskClearHistory => {
                self.mode = Mode::ClearingHistory;
                Task::none()
            }
            SessionsMessage::ClearHistory => {
                self.mode = Mode::Browse;
                self.mutate(store::clear_history)
            }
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
                let Some(home) = std::env::home_dir() else {
                    return (Task::none(), Vec::new());
                };
                self.import("OpenSSH".into(), home.join(".ssh/config"), |path| {
                    read_text(path).map(|text| interchange::parse_openssh(&text))
                })
            }
            SessionsMessage::ImportRead(attempt, result) => {
                if attempt != self.import_attempt || !self.importing {
                    return (Task::none(), Vec::new());
                }
                self.importing = false;
                match result {
                    // Another dialog was opened meanwhile.
                    Ok(_) if self.is_busy() => {}
                    Ok(mut review) => {
                        review.compare(&self.catalog);
                        self.mode = Mode::Importing(review);
                    }
                    Err(error) => self.data_error = Some(error),
                }
                Task::none()
            }
            SessionsMessage::Import(message) => self.update_import(message),
            SessionsMessage::AskExport => {
                self.data_error = None;
                self.exported = None;
                self.mode = Mode::Exporting(Box::new(Export::new(&self.catalog)));
                cosmic::task::future(async move {
                    let count = credentials::count_named().await.unwrap_or(0);
                    to_app(SessionsMessage::Export(ExportMessage::Named(count)))
                })
            }
            SessionsMessage::Export(message) => {
                if let Mode::Exporting(export) = &mut self.mode {
                    export.update(message);
                }
                Task::none()
            }
            SessionsMessage::OpenExported => {
                let request = self.exported.as_ref().map(|e| e.path.clone());
                let request = request.map(Request::OpenFolder);
                return (Task::none(), request.into_iter().collect());
            }
            SessionsMessage::PickFile(purpose) => {
                if let Mode::Exporting(export) = &self.mode {
                    self.export = Some(export.clone());
                    self.mode = Mode::Browse;
                }
                // A reading that goes on would open its dialog over this.
                self.importing = false;
                return (Task::none(), vec![Request::Dialog(purpose)]);
            }
            SessionsMessage::Picked(purpose, paths) => match (purpose, paths.first().cloned()) {
                (Purpose::SftpUpload | Purpose::SftpDownloadDir, _) => {
                    // The picker does not block the window: what it was opened
                    // for may be gone or show another folder by now.
                    let view = self
                        .files
                        .values_mut()
                        .map(|files| &mut files.view)
                        .find(|view| view.picking());
                    let Some(view) = view else {
                        if !paths.is_empty() {
                            self.error = Some(fl!("sftp-pick-stale"));
                        }
                        return (Task::none(), Vec::new());
                    };
                    let task = match (purpose, paths.first()) {
                        (Purpose::SftpUpload, _) => view.upload_picked(&paths),
                        (_, Some(dir)) => view.download_to(dir),
                        (_, None) => {
                            view.forget_pick();
                            return (Task::none(), Vec::new());
                        }
                    };
                    if task.is_none() && !paths.is_empty() {
                        view.report(fl!("sftp-pick-stale"));
                    }
                    task.unwrap_or_else(Task::none)
                }
                (Purpose::Export, None) => {
                    self.export = None;
                    Task::none()
                }
                (_, None) => Task::none(),
                (Purpose::IdentityFile, Some(path)) => {
                    if let Mode::Editing(editor) = &mut self.mode {
                        editor.identity_file = path.display().to_string();
                        editor.dirty = true;
                        editor.error = None;
                    }
                    Task::none()
                }
                (Purpose::Export, Some(path)) => match self.export.take() {
                    Some(export) => self.write_backup(&export, path),
                    None => Task::none(),
                },
                (Purpose::ImportTermora, Some(path)) => {
                    self.import(fl!("data-termora-source"), path, |path| {
                        interchange::parse_termora(&read_text(path)?)
                    })
                }
                (Purpose::ImportZash, Some(path)) => {
                    self.import("Zashterminal".into(), path, |path| {
                        interchange::parse_zash(&read_text(path)?)
                    })
                }
                (Purpose::ImportSecureCrt, Some(path)) => {
                    self.import("SecureCRT".into(), path, interchange::parse_securecrt)
                }
            },
            SessionsMessage::Exported(result) => {
                self.exporting = false;
                match result {
                    Ok(exported) => self.exported = Some(exported),
                    Err(error) => {
                        self.data_error = Some(format!("{}\n{error}", fl!("data-export-failed")));
                    }
                }
                Task::none()
            }
            SessionsMessage::Loaded(result) => {
                match result {
                    Ok(catalog) => {
                        // Terminals of a deleted production session stay
                        // protected for as long as they are open.
                        let gone: Vec<String> = self
                            .catalog
                            .sessions
                            .iter()
                            .filter(|s| {
                                catalog.session(&s.id).is_none() && self.is_production(&s.id)
                            })
                            .map(|s| s.id.clone())
                            .collect();
                        self.deleted_production.extend(gone);
                        self.catalog = catalog;
                        self.history.refresh(&self.catalog.history);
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
            SessionsMessage::Mutated(Ok(())) => self.reload(),
            SessionsMessage::Mutated(Err(error)) => {
                self.error = Some(error.to_string());
                Task::none()
            }
            SessionsMessage::Reload => {
                self.error = None;
                self.reload()
            }
            SessionsMessage::SecretKept(error) => {
                if let Mode::Deleting { secret_error, .. } = &mut self.mode {
                    *secret_error = Some(error);
                }
                Task::none()
            }
            SessionsMessage::Saved(Ok(())) => {
                let done = match &self.mode {
                    Mode::Editing(editor) => editor.saving,
                    Mode::Deleting { .. } => true,
                    _ => false,
                };
                if done {
                    self.mode = Mode::Browse;
                }
                self.reload()
            }
            SessionsMessage::Saved(Err(error)) => {
                match &mut self.mode {
                    Mode::Editing(editor) => {
                        editor.saving = false;
                        editor.error = Some(error.to_string());
                    }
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
                self.cursor = Some(Cursor {
                    section: SECTION_ALL,
                    folder: true,
                    id: id.clone(),
                });
                self.tree_focus = true;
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
            SessionsMessage::NewSession(folder) => self.start_editor(None, false, folder),
            SessionsMessage::NewFolder(parent) => self.start_editor(None, true, parent),
            SessionsMessage::EditSession(id) => self.start_editor(Some(id), false, None),
            SessionsMessage::EditFolder(id) => self.start_editor(Some(id), true, None),
            SessionsMessage::SshConfigRead(config) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.ssh_config = config;
                    editor.find_inherited();
                }
                Task::none()
            }
            SessionsMessage::Field(field, value) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.dirty = true;
                    match field {
                        Field::Name => editor.name = value,
                        Field::Description => editor.description = value,
                        Field::Command => editor.command = value,
                        Field::Directory => editor.directory = value,
                        Field::Tags => editor.tags = value,
                        Field::Host => {
                            editor.host = value;
                            editor.find_inherited();
                        }
                        Field::Port => editor.port = value,
                        Field::User => editor.user = value,
                        Field::IdentityFile => editor.identity_file = value,
                        Field::ProxyJump => editor.proxy_jump = value,
                        Field::Keepalive => editor.keepalive = value,
                        Field::Timeout => editor.timeout = value,
                    }
                    editor.error = None;
                }
                Task::none()
            }
            SessionsMessage::Favorite(value) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.dirty = true;
                    editor.favorite = value;
                }
                Task::none()
            }
            SessionsMessage::ParentChoice(index) => {
                if let Mode::Editing(editor) = &mut self.mode
                    && index < editor.parents.len()
                {
                    editor.dirty = true;
                    editor.parent = index;
                }
                Task::none()
            }
            SessionsMessage::ProtocolChoice(index) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.dirty = true;
                    editor.ssh = index == 1;
                    editor.stored_secret = StoredSecret::Hidden;
                    editor.error = None;
                }
                Task::none()
            }
            SessionsMessage::AuthChoice(index) => {
                if let Mode::Editing(editor) = &mut self.mode
                    && index < AuthMethod::ALL.len()
                {
                    editor.dirty = true;
                    editor.auth = index;
                    editor.stored_secret = StoredSecret::Hidden;
                }
                Task::none()
            }
            SessionsMessage::Secret(secret) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.dirty = true;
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
            SessionsMessage::SecretChoice(action) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.dirty = true;
                    editor.secret_action = action;
                    editor.stored_secret = StoredSecret::Hidden;
                    if action == SecretAction::Replace {
                        return (
                            widget::text_input::focus(widget::Id::new(SECRET_ID)),
                            Vec::new(),
                        );
                    }
                    editor.secret = SecUtf8::from("");
                }
                Task::none()
            }
            SessionsMessage::Save => match &self.mode {
                Mode::Editing(editor) if editor.saving => Task::none(),
                _ => self.save(),
            },
            SessionsMessage::Cancel => {
                self.cancel_pending();
                Task::none()
            }
            SessionsMessage::DiscardChanges => {
                self.mode = Mode::Browse;
                Task::none()
            }
            SessionsMessage::KeepEditing => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.confirm_discard = false;
                }
                Task::none()
            }
            SessionsMessage::EditorPage(page) => {
                if let Mode::Editing(editor) = &mut self.mode {
                    editor.page = page;
                    editor.stored_secret = StoredSecret::Hidden;
                }
                Task::none()
            }
            SessionsMessage::ShowSecret(show) => {
                let Mode::Editing(editor) = &mut self.mode else {
                    return (Task::none(), Vec::new());
                };
                editor.stored_secret = StoredSecret::Hidden;
                match editor.id.clone().filter(|_| show && editor.has_secret) {
                    Some(id) => {
                        editor.stored_secret = StoredSecret::Asking;
                        cosmic::task::future(async move {
                            let secret = credentials::load(id.clone()).await;
                            to_app(SessionsMessage::SecretRead(id, secret))
                        })
                    }
                    None => Task::none(),
                }
            }
            SessionsMessage::SecretRead(id, secret) => {
                // Only while this very session still waits for it.
                if let Mode::Editing(editor) = &mut self.mode
                    && editor.id.as_ref() == Some(&id)
                    && matches!(editor.stored_secret, StoredSecret::Asking)
                {
                    editor.stored_secret = match secret {
                        Ok(Some(secret)) => StoredSecret::Shown(secret),
                        Ok(None) => StoredSecret::Failed(credentials::Error::NotFound.to_string()),
                        Err(error) => StoredSecret::Failed(error.to_string()),
                    };
                    // The answer comes under the buttons, at the end of the page.
                    return (
                        cosmic::iced::runtime::widget::operation::snap_to_end(editor.page.id()),
                        Vec::new(),
                    );
                }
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
                        secret_error: None,
                    };
                }
                Task::none()
            }
            SessionsMessage::ConfirmDelete => {
                let Mode::Deleting {
                    target,
                    secret_error,
                    ..
                } = self.mode.clone()
                else {
                    return (Task::none(), Vec::new());
                };
                // Deleted sessions take their running tunnel groups with them.
                let stops: Vec<Request> = self
                    .running_groups(&target)
                    .into_iter()
                    .map(|id| {
                        self.tunnel_status
                            .insert(id.clone(), TunnelStatus::Stopping);
                        Request::StopTunnels(id)
                    })
                    .collect();
                let task = self.delete(target, secret_error.is_some());
                return (task, stops);
            }
            SessionsMessage::InputFocus => Task::none(),
            SessionsMessage::Actions(row, actions) => row_actions(row, actions, to_app),
            SessionsMessage::Surface(action) => {
                cosmic::task::message(cosmic::Action::Surface(action.map(to_app)))
            }
        };
        (task, Vec::new())
    }

    fn start_editor(
        &mut self,
        id: Option<String>,
        is_folder: bool,
        parent: Option<String>,
    ) -> Task<cosmic::Action<Message>> {
        let session = id
            .as_deref()
            .and_then(|id| self.catalog.session(id))
            .cloned();
        let folder = id
            .as_deref()
            .and_then(|id| self.catalog.folder(id))
            .cloned();
        if id.is_some() && session.is_none() && folder.is_none() {
            return Task::none();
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
            // Saved sessions are mostly remote; local terminals open from the tab bar.
            ssh: !is_folder,
            host: String::new(),
            port: String::new(),
            user: String::new(),
            auth: AuthMethod::ALL
                .iter()
                .position(|a| *a == AuthMethod::Password)
                .unwrap_or(0),
            identity_file: String::new(),
            proxy_jump: String::new(),
            keepalive: String::new(),
            timeout: String::new(),
            tunnels: Vec::new(),
            tunnels_legacy: None,
            tunnel_form: None,
            confirm_stop: false,
            save_after_stop: false,
            secret: SecUtf8::from(""),
            secret_visible: false,
            has_secret: false,
            secret_action: SecretAction::Keep,
            stored_secret: StoredSecret::Hidden,
            ssh_config: None,
            inherited: Inherited::default(),
            imported_alias: None,
            parents,
            parent_labels,
            parent: selected,
            error: None,
            page: Page::General,
            dirty: false,
            confirm_discard: false,
            saving: false,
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
            match Tunnel::parse_list(&s.tunnels) {
                Ok(list) => editor.tunnels = list,
                Err(_) => editor.tunnels_legacy = Some(s.tunnels),
            }
            editor.ssh = false;
            if let Protocol::Ssh(t) = s.protocol {
                editor.ssh = true;
                editor.imported_alias = editor
                    .description
                    .starts_with(interchange::OPENSSH_ORIGIN)
                    .then(|| t.host.clone());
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
        if is_folder {
            return Task::none();
        }
        let (done, config) = cosmic::iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let text = std::env::home_dir()
                .map(|home| std::fs::read_to_string(home.join(".ssh/config")))
                .unwrap_or_else(|| Err(std::io::ErrorKind::NotFound.into()));
            let _ = done.send(match text {
                Ok(text) => Some(ssh_config::Config::parse(&text)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Default::default()),
                Err(_) => None,
            });
        });
        cosmic::task::future(async move {
            to_app(SessionsMessage::SshConfigRead(config.await.ok().flatten()))
        })
    }

    fn save(&mut self) -> Task<cosmic::Action<Message>> {
        let Mode::Editing(editor) = &mut self.mode else {
            return Task::none();
        };
        editor.error = None;
        editor.stored_secret = StoredSecret::Hidden;
        let parent = editor.parents.get(editor.parent).cloned().flatten();
        let id = editor.id.clone();
        let name = editor.name.clone();
        if editor.is_folder {
            editor.saving = true;
            let work = self.store().run(move |c| match id {
                Some(id) => store::update_folder(c, &id, parent.as_deref(), &name),
                None => store::create_folder(c, parent.as_deref(), &name).map(|_| ()),
            });
            return cosmic::task::future(async move { to_app(SessionsMessage::Saved(work.await)) });
        }
        let protocol = if editor.ssh {
            match ssh_target(editor) {
                Ok(target) => Protocol::Ssh(target),
                Err((field, error)) => {
                    // Show where the problem is, even from another category.
                    editor.error = Some(error);
                    editor.page = field.page();
                    return cosmic::iced::runtime::task::effect(
                        cosmic::iced::runtime::Action::widget(TabStep::to(field.id())),
                    );
                }
            }
        } else {
            Protocol::Local
        };
        let tunnels = editor
            .tunnels_legacy
            .clone()
            .unwrap_or_else(|| tunnels::canonical(&editor.tunnels));
        // A running group keeps the settings it started with; changing them
        // under it would make the view lie about what is listening.
        if let Some(stored) = id.as_deref().and_then(|id| self.catalog.session(id))
            && self
                .tunnel_status
                .get(&stored.id)
                .is_some_and(TunnelStatus::active)
            && (stored.protocol != protocol
                || Tunnel::parse_list(&stored.tunnels)
                    .map_or_else(|_| stored.tunnels.clone(), |l| tunnels::canonical(&l))
                    != tunnels)
        {
            editor.confirm_stop = true;
            return Task::none();
        }
        let replacing = !editor.has_secret || editor.secret_action == SecretAction::Replace;
        let new_secret = editor.ssh && replacing && !editor.secret.unsecure().is_empty();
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
        let drop_secret = editor.has_secret
            && (!editor.ssh || (editor.secret_action == SecretAction::Remove && !new_secret));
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
            tunnels,
        };
        editor.saving = true;
        let store = self.store().clone();
        cosmic::task::future(async move {
            to_app(SessionsMessage::Saved(
                save_session(store, id, draft, secret, drop_secret).await,
            ))
        })
    }

    // ---- view ----

    /// `sftp_docked`: the SFTP browser is shown on the right of the window,
    /// so the Files view only points to it.
    pub fn view(
        &self,
        window_id: Option<window::Id>,
        sftp_docked: bool,
    ) -> Element<'_, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        // Editors and confirmations are dialogs; the panel keeps its view.
        let body: Element<'_, SessionsMessage> = {
            match self.view {
                View::Sessions => self.browse_view(window_id),
                View::Files => match self.sftp() {
                    Some(sftp) if sftp_docked => {
                        self.tools(View::Files, Vec::new(), self.files_docked(sftp))
                    }
                    Some(sftp) => sftp
                        .view(window_id, self.width, false)
                        .map(sftp.addressed())
                        .map(SessionsMessage::Sftp),
                    None => self.tools(View::Files, Vec::new(), self.files_empty()),
                },
                View::Tunnels => self.tunnels_view(window_id),
                View::Broadcast | View::Commands | View::History => widget::Space::new().into(),
                View::Workspaces => {
                    self.tools(View::Workspaces, Vec::new(), self.workspaces_view())
                }
                View::Data => self.tools(View::Data, Vec::new(), self.data_view()),
            }
        };
        widget::container(body)
            .padding([spacing.space_xs, spacing.space_xs, 0, spacing.space_xs])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Title row of a panel view with its icon actions on the right.
    fn header<'a>(
        &self,
        view: View,
        actions: Vec<Element<'a, SessionsMessage>>,
    ) -> Element<'a, SessionsMessage> {
        let mut row = widget::row::with_capacity(actions.len() + 1)
            .push(widget::text::heading(view.title()).width(Length::Fill))
            .align_y(Alignment::Center)
            .height(Length::Fixed(32.0));
        for action in actions {
            row = row.push(action);
        }
        row.into()
    }

    /// Header plus a scrollable body, for the views other than the tree.
    fn tools<'a>(
        &'a self,
        view: View,
        actions: Vec<Element<'a, SessionsMessage>>,
        body: Element<'a, SessionsMessage>,
    ) -> Element<'a, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        widget::column::with_capacity(2)
            .push(self.header(view, actions))
            .push(widget::scrollable(body).height(Length::Fill))
            .spacing(spacing.space_xs)
            .into()
    }

    fn files_docked<'a>(&'a self, sftp: &'a SftpView) -> Element<'a, SessionsMessage> {
        empty_state(
            "folder-open-symbolic",
            if sftp.is_local() {
                fl!("files-docked-local")
            } else {
                fl!("files-docked", name = sftp.name.as_str())
            },
        )
    }

    fn files_empty(&self) -> Element<'_, SessionsMessage> {
        empty_state("folder-remote-symbolic", fl!("files-empty"))
    }

    /// Tunnels view: every session with forwardings, grouped, with the
    /// group's state and its start/stop control.
    fn tunnels_view(&self, window_id: Option<window::Id>) -> Element<'_, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let header = self.header(
            View::Tunnels,
            vec![icon_action(
                "list-add-symbolic",
                fl!("tunnels-add"),
                SessionsMessage::PickTunnelSession,
            )],
        );
        let mut groups: Vec<(&Session, Vec<Tunnel>, Option<&TunnelStatus>)> = self
            .catalog
            .sessions
            .iter()
            .filter(|s| matches!(s.protocol, Protocol::Ssh(_)) && !s.tunnels.is_empty())
            .map(|s| {
                (
                    s,
                    Tunnel::parse_list(&s.tunnels).unwrap_or_default(),
                    self.tunnel_status.get(&s.id),
                )
            })
            .collect();
        // Running groups first, then the ones that need attention.
        let rank = |status: Option<&TunnelStatus>| match status {
            Some(s) if s.active() => 0,
            Some(_) => 1,
            None => 2,
        };
        groups.sort_by(|a, b| {
            rank(a.2)
                .cmp(&rank(b.2))
                .then_with(|| super::name_order(&a.0.name, &b.0.name))
        });

        let mut column = widget::column::with_capacity(5)
            .push(header)
            .spacing(spacing.space_xs);
        if self.tunnel_pick {
            return column
                .push(widget::scrollable(self.tunnel_picker()).height(Length::Fill))
                .into();
        }
        if groups.is_empty() {
            return column
                .push(
                    widget::column::with_capacity(3)
                        .push(empty_state(
                            View::Tunnels.icon(),
                            format!(
                                "{}\n{}",
                                fl!("tunnels-empty-title"),
                                fl!("tunnels-empty-body")
                            ),
                        ))
                        .push(
                            widget::button::suggested(fl!("tunnels-add"))
                                .on_press(SessionsMessage::PickTunnelSession),
                        )
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                )
                .into();
        }

        // Forwardings by state; transitions are counted too, so the parts
        // always add up to what is configured.
        let (mut running, mut changing, mut stopped, mut failed) = (0, 0, 0, 0);
        for (_, list, status) in &groups {
            match status {
                Some(TunnelStatus::Running) => running += list.len(),
                Some(TunnelStatus::Lost(_) | TunnelStatus::Failed(_)) => failed += list.len(),
                Some(TunnelStatus::Starting | TunnelStatus::Stopping) => changing += list.len(),
                None => stopped += list.len(),
            }
        }
        let mut summary = fl!(
            "tunnels-summary",
            running = running,
            stopped = stopped,
            failed = failed
        );
        if changing > 0 {
            summary = format!(
                "{} · {summary}",
                fl!("tunnels-summary-changing", count = changing)
            );
        }
        // Always one line: the list below must not move while a group starts,
        // or the button to cancel it slips from under the pointer.
        column = column.push(
            widget::container(
                widget::text::caption(summary)
                    .wrapping(cosmic::iced::widget::text::Wrapping::None)
                    .class(cosmic::theme::Text::Color(muted_color())),
            )
            .width(Length::Fill)
            .clip(true),
        );
        let mut search = widget::search_input(fl!("tunnels-search"), &self.tunnel_filter)
            .on_input(SessionsMessage::TunnelFilter)
            .on_focus(SessionsMessage::InputFocus);
        // The clear button only appears once there is something to clear.
        if !self.tunnel_filter.is_empty() {
            search = search.on_clear(SessionsMessage::TunnelFilter(String::new()));
        }
        column = column.push(search);

        let needle = self.tunnel_filter.trim().to_lowercase();
        let mut list = widget::column::with_capacity(groups.len() + 1).spacing(spacing.space_s);
        let mut shown = 0;
        for (session, tunnels, status) in groups {
            if !needle.is_empty()
                && !session.name.to_lowercase().contains(&needle)
                && !session.tunnels.to_lowercase().contains(&needle)
            {
                continue;
            }
            shown += 1;
            list = list.push(self.tunnel_group(session, tunnels, status, window_id));
        }
        if shown == 0 {
            list = list.push(
                widget::column::with_capacity(2)
                    .push(empty_state(
                        "edit-find-symbolic",
                        format!(
                            "{}\n{}",
                            fl!("tunnels-no-match-title"),
                            fl!("tunnels-no-match-body")
                        ),
                    ))
                    .push(
                        widget::button::standard(fl!("tunnels-clear-search"))
                            .on_press(SessionsMessage::TunnelFilter(String::new())),
                    )
                    .align_x(Alignment::Center)
                    .width(Length::Fill),
            );
        }
        column
            .push(
                widget::scrollable(list.padding(cosmic::iced::Padding::ZERO.right(10)))
                    .height(Length::Fill),
            )
            .into()
    }

    /// SSH sessions to add forwardings to, from the add button.
    fn tunnel_picker(&self) -> Element<'_, SessionsMessage> {
        let mut sessions: Vec<&Session> = self
            .catalog
            .sessions
            .iter()
            .filter(|s| matches!(s.protocol, Protocol::Ssh(_)))
            .collect();
        sessions.sort_by(|a, b| super::name_order(&a.name, &b.name));
        let mut column = widget::column::with_capacity(sessions.len() + 2)
            .push(
                widget::text::caption(fl!("tunnels-pick-session"))
                    .class(cosmic::theme::Text::Color(muted_color())),
            )
            .spacing(2);
        let fit = self.fit(0, 40.0);
        for session in sessions {
            let name = crate::design::truncate_middle(&session.name, fit)
                .unwrap_or_else(|| session.name.clone());
            let mut row = widget::row::with_capacity(3)
                .push(muted_icon("network-server-symbolic"))
                .push(widget::text::body(name).width(Length::Fill))
                .spacing(8)
                .align_y(Alignment::Center);
            if self.is_production(&session.id) {
                row = row.push(production_badge());
            }
            column = column.push(
                widget::button::custom(row)
                    .on_press(SessionsMessage::EditTunnels(session.id.clone()))
                    .class(crate::design::list_row(false))
                    .padding([4, 8])
                    .width(Length::Fill),
            );
        }
        column = column
            .push(widget::button::text(fl!("cancel")).on_press(SessionsMessage::PickTunnelSession));
        column.into()
    }

    /// One session's forwardings: they start and stop together, since one
    /// `ssh` process carries them all.
    fn tunnel_group<'a>(
        &'a self,
        session: &'a Session,
        tunnels: Vec<Tunnel>,
        status: Option<&'a TunnelStatus>,
        window_id: Option<window::Id>,
    ) -> Element<'a, SessionsMessage> {
        let id = session.id.clone();
        let collapsed = self.tunnel_collapsed.contains(&id);
        let (state, color) = match status {
            None => (fl!("tunnels-stopped"), muted_color()),
            Some(TunnelStatus::Starting) => {
                (fl!("tunnels-starting"), crate::design::warning_text())
            }
            Some(TunnelStatus::Running) => (fl!("tunnels-running"), crate::design::success_text()),
            Some(TunnelStatus::Stopping) => (fl!("tunnels-stopping"), muted_color()),
            Some(TunnelStatus::Lost(_)) => (fl!("tunnels-lost"), crate::design::warning_text()),
            Some(TunnelStatus::Failed(_)) => (fl!("tunnels-failed"), crate::design::error_text()),
        };
        let (action_icon, action_label, action) = match status {
            Some(TunnelStatus::Starting) => (
                "process-stop-symbolic",
                fl!("tunnels-cancel"),
                Some(SessionsMessage::StopTunnels(id.clone())),
            ),
            Some(TunnelStatus::Running) => (
                "media-playback-stop-symbolic",
                fl!("tunnels-stop"),
                Some(SessionsMessage::StopTunnels(id.clone())),
            ),
            Some(TunnelStatus::Stopping) => (
                "media-playback-stop-symbolic",
                fl!("tunnels-stopping"),
                None,
            ),
            Some(TunnelStatus::Lost(_)) => (
                "view-refresh-symbolic",
                fl!("tunnels-reconnect"),
                Some(SessionsMessage::StartTunnels(id.clone())),
            ),
            Some(TunnelStatus::Failed(_)) => (
                "view-refresh-symbolic",
                fl!("tunnels-retry"),
                Some(SessionsMessage::StartTunnels(id.clone())),
            ),
            None => (
                "media-playback-start-symbolic",
                fl!("tunnels-start"),
                Some(SessionsMessage::StartTunnels(id.clone())),
            ),
        };
        // Name, badge and count never overlap: the name takes what the fixed
        // parts leave (chevron, icon, PROD, count, paddings ≈ 128 px), and
        // the action sits on the state line below it.
        let production = self.is_production(&id);
        // Below 230 px "PROD" becomes "P", like in the session tree.
        let short = self.width < 230.0;
        let fixed = match (production, short) {
            (false, _) => 88.0,
            (true, true) => 108.0,
            (true, false) => 128.0,
        };
        let fit = (((self.width - 24.0 - fixed) / 8.4).floor() as usize).max(6);
        let name = crate::design::truncate_middle(&session.name, fit);
        let truncated = name.is_some();
        let name = name.unwrap_or_else(|| session.name.clone());
        let mut title = widget::row::with_capacity(5)
            .push(muted_icon("network-server-symbolic"))
            .push(
                widget::container(
                    widget::text::heading(name)
                        .wrapping(cosmic::iced::widget::text::Wrapping::None),
                )
                .width(Length::Fill)
                .clip(true),
            )
            .spacing(8)
            .align_y(Alignment::Center);
        if production {
            title = title.push(
                widget::container(
                    widget::text::caption_heading(if short {
                        fl!("sessions-production-badge-short")
                    } else {
                        fl!("sessions-production-badge")
                    })
                    .size(10),
                )
                .padding([0, 5])
                .class(cosmic::theme::Container::custom(crate::design::badge_style)),
            );
        }
        title = title.push(
            widget::text::caption(tunnels.len().to_string())
                .class(cosmic::theme::Text::Color(muted_color())),
        );
        let title: Element<'a, SessionsMessage> = widget::tooltip(
            title,
            widget::text::caption(if truncated {
                format!(
                    "{}\n{}",
                    session.name,
                    fl!("tunnels-count", count = tunnels.len())
                )
            } else {
                fl!("tunnels-count", count = tunnels.len())
            }),
            widget::tooltip::Position::Bottom,
        )
        .into();
        let head = widget::button::custom(
            widget::row::with_capacity(2)
                .push(muted_icon(chevron(!collapsed)))
                .push(widget::container(title).width(Length::Fill))
                .spacing(4)
                .align_y(Alignment::Center),
        )
        .on_press(SessionsMessage::ToggleTunnelGroup(id.clone()))
        .class(crate::design::list_row(false))
        .padding([6, 4])
        .width(Length::Fill);

        let mut menu: Vec<MenuEntry<SessionsMessage>> = vec![Some((
            action_icon,
            action_label.clone(),
            action
                .clone()
                .unwrap_or(SessionsMessage::ManageTunnels(id.clone())),
        ))];
        menu.push(Some((
            "edit-symbolic",
            fl!("tunnels-edit"),
            SessionsMessage::EditTunnels(id.clone()),
        )));
        menu.push(Some((
            "edit-copy-symbolic",
            fl!("tunnels-copy-config"),
            SessionsMessage::CopyText(session.tunnels.clone()),
        )));
        if status.and_then(TunnelStatus::error).is_some() {
            menu.push(Some((
                "dialog-information-symbolic",
                fl!("tunnels-details"),
                SessionsMessage::ToggleTunnelDetails(id.clone()),
            )));
        }
        // State line under the name: the group's state and its one action.
        // After a failure the notice below carries the actions instead.
        let mut state_row = widget::row::with_capacity(4)
            .push(widget::text::caption("●").class(cosmic::theme::Text::Color(color)))
            .push(
                widget::text::caption(state)
                    .class(cosmic::theme::Text::Color(color))
                    .width(Length::Fill),
            )
            .height(Length::Fixed(28.0))
            .spacing(6)
            .padding([0, 0, 0, 24])
            .align_y(Alignment::Center);
        if status.and_then(TunnelStatus::error).is_none() {
            let mut action_button =
                widget::button::icon(crate::icon_cache::from_name(action_icon).size(16)).padding(6);
            if let Some(action) = action {
                action_button = action_button.on_press(action);
            }
            state_row = state_row.push(widget::tooltip(
                action_button,
                widget::text::caption(action_label),
                widget::tooltip::Position::Bottom,
            ));
        }

        let mut group = widget::column::with_capacity(tunnels.len() + 4)
            .push(with_menu(
                head.into(),
                false,
                menu,
                window_id,
                SessionsMessage::Surface,
                SessionsMessage::Actions,
            ))
            .push(state_row)
            .spacing(4);
        if let Some(error) = status.and_then(TunnelStatus::error) {
            let lost = matches!(status, Some(TunnelStatus::Lost(_)));
            group = group.push(self.tunnel_error(&id, error, lost));
        }
        if !collapsed {
            for tunnel in &tunnels {
                group = group.push(tunnel_card(tunnel, self.width < 230.0));
            }
        }
        group.into()
    }

    /// What went wrong, OpenSSH's own words on request, and the way out.
    fn tunnel_error<'a>(
        &'a self,
        id: &str,
        error: &'a TunnelError,
        lost: bool,
    ) -> Element<'a, SessionsMessage> {
        let open = self.tunnel_details.contains(id);
        // Amber for a connection that dropped, red for one that never came up.
        let color = if lost {
            crate::design::warning_text()
        } else {
            crate::design::error_text()
        };
        let mut column = widget::column::with_capacity(4)
            .push(
                widget::text::body(error.summary.clone()).class(cosmic::theme::Text::Color(color)),
            )
            .spacing(6);
        if !error.details.is_empty() {
            column = column.push(
                widget::button::text(if open {
                    fl!("tunnels-details-hide")
                } else {
                    fl!("tunnels-details")
                })
                .on_press(SessionsMessage::ToggleTunnelDetails(id.to_string()))
                .padding([2, 0]),
            );
            if open {
                column = column.push(
                    widget::column::with_capacity(2)
                        .push(
                            widget::text::monotext(error.details.clone())
                                .size(12)
                                .wrapping(cosmic::iced::widget::text::Wrapping::WordOrGlyph),
                        )
                        .push(
                            widget::button::text(fl!("tunnels-copy-details"))
                                .on_press(SessionsMessage::CopyText(error.details.clone()))
                                .padding([2, 0]),
                        )
                        .spacing(4),
                );
            }
        }
        // Recovery first; wraps instead of clipping in a narrow panel.
        let label = if lost {
            fl!("tunnels-reconnect")
        } else {
            fl!("tunnels-retry")
        };
        // A filled button does not fit a narrow panel without wrapping.
        let retry = if self.width < 230.0 {
            widget::button::text(label).padding([4, 0])
        } else {
            widget::button::standard(label)
        };
        column = column.push(
            widget::flex_row(vec![
                retry
                    .on_press(SessionsMessage::StartTunnels(id.to_string()))
                    .into(),
                widget::button::text(fl!("tunnels-edit"))
                    .on_press(SessionsMessage::EditTunnels(id.to_string()))
                    .into(),
            ])
            .row_spacing(6)
            .column_spacing(8),
        );
        widget::container(column)
            .padding(8)
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(
                crate::design::notice_style(lost),
            ))
            .into()
    }

    /// Finished SSH connections, one of the lists of the History view; laid
    /// out like the sent commands.
    pub fn connection_history(&self, width: f32) -> Element<'_, SessionsMessage> {
        let muted = |text: String| {
            widget::text::caption(text).class(cosmic::theme::Text::Color(muted_color()))
        };
        let entries = &self.catalog.history;
        if entries.is_empty() {
            return muted(fl!("history-empty")).into();
        }
        let mut search =
            widget::search_input(fl!("history-search-connections"), &self.history.text)
                .on_input(SessionsMessage::HistorySearch)
                .on_focus(SessionsMessage::InputFocus);
        if !self.history.text.is_empty() {
            search = search.on_clear(SessionsMessage::HistorySearch(String::new()));
        }
        let outcomes: Vec<String> = std::iter::once(fl!("history-filter-outcome"))
            .chain(self.history.outcomes.iter().map(|o| outcome_style(o).0))
            .collect();
        let selected = self
            .history
            .outcome
            .as_ref()
            .and_then(|o| self.history.outcomes.iter().position(|x| x == o))
            .map_or(0, |i| i + 1);
        let mut column = widget::column::with_capacity(5)
            .push(search)
            .push(access::dropdown(
                outcomes,
                Some(selected),
                Length::Fill,
                SessionsMessage::HistoryOutcome,
            ))
            .spacing(8);
        if self.history.filtering() {
            column = column.push(
                widget::button::text(fl!("history-clear-filters"))
                    .on_press(SessionsMessage::HistoryClearFilters)
                    .padding([0, 8]),
            );
        }
        let mut list = widget::column::with_capacity(self.history.limit.min(entries.len()) + 8);
        let mut day = "";
        for entry in self
            .history
            .shown
            .iter()
            .take(self.history.limit)
            .filter_map(|i| entries.get(*i))
        {
            let (date, time) = entry.when.split_once(' ').unwrap_or((&entry.when, ""));
            if date != day {
                day = date;
                list = list.push(
                    widget::container(
                        widget::text::caption_heading(crate::history::panel::day_label(
                            date,
                            &self.catalog.today,
                            &self.catalog.yesterday,
                        ))
                        .class(cosmic::theme::Text::Color(muted_color())),
                    )
                    .padding([6, 6, 2, 6]),
                );
            }
            list = list.push(self.connection_row(entry, time, width));
        }
        if self.history.shown.is_empty() {
            list = list.push(muted(fl!("history-no-connection")));
        }
        if self.history.shown.len() > self.history.limit {
            list = list.push(
                widget::button::text(fl!("history-more")).on_press(SessionsMessage::HistoryMore),
            );
        }
        let count = if self.history.filtering() {
            fl!(
                "history-count-filtered",
                shown = self.history.shown.len(),
                count = entries.len()
            )
        } else {
            fl!("history-count", count = entries.len())
        };
        column
            .push(widget::scrollable(list.padding([0, 10, 0, 0])).height(Length::Fill))
            .push(
                widget::row::with_capacity(2)
                    .push(widget::container(muted(count)).width(Length::Fill))
                    .push(widget::tooltip(
                        widget::button::custom(
                            crate::icon_cache::from_name("edit-delete-symbolic").size(16),
                        )
                        .on_press(SessionsMessage::AskClearHistory)
                        .padding(8)
                        .class(style::Button::Icon),
                        widget::text::caption(fl!("history-clear-connections")),
                        widget::tooltip::Position::Top,
                    ))
                    .align_y(Alignment::Center)
                    .padding([0, 0, 4, 0]),
            )
            .into()
    }

    /// One connection. Whether it was production is not known: the history
    /// does not store it, and the session may have changed since.
    fn connection_row<'a>(
        &self,
        entry: &'a HistoryEntry,
        time: &str,
        width: f32,
    ) -> Element<'a, SessionsMessage> {
        let caption = |text: String, color| {
            widget::text::caption(text)
                .wrapping(cosmic::iced::widget::text::Wrapping::None)
                .class(cosmic::theme::Text::Color(color))
        };
        // Only what was up has a duration worth telling.
        let when = if entry.connected_ms.is_some() {
            format!("{time} · {}", duration(entry.duration_ms / 1000))
        } else {
            time.to_string()
        };
        let (outcome, color) = outcome_style(&entry.outcome);
        let mut content = widget::column::with_capacity(3)
            .push(
                widget::container(
                    widget::text::body(entry.session_name.as_str())
                        .font(cosmic::font::semibold())
                        .wrapping(cosmic::iced::widget::text::Wrapping::None),
                )
                .width(Length::Fill)
                .clip(true),
            )
            .spacing(2);
        content = if width < 260.0 {
            content
                .push(caption(when, muted_color()))
                .push(caption(outcome.clone(), color))
        } else {
            content.push(
                widget::row::with_capacity(2)
                    .push(widget::container(caption(when, muted_color())).width(Length::Fill))
                    .push(caption(outcome.clone(), color)),
            )
        };
        let mut button = widget::button::custom(content)
            .class(crate::design::list_row(false))
            .padding([6, 8])
            .width(Length::Fill);
        let mut tip = format!("{}\n{} · {outcome}", entry.session_name, entry.target);
        if let Some(id) = entry
            .session_id
            .as_ref()
            .filter(|id| self.catalog.session(id).is_some())
        {
            button = button.on_press(SessionsMessage::Open(id.clone()));
            tip = format!("{tip}\n{}", fl!("history-reopen"));
        }
        widget::tooltip(
            button,
            widget::text::caption(tip),
            widget::tooltip::Position::Right,
        )
        .into()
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

    /// Where sessions come from and go to. Choosing one never writes anything
    /// by itself: a dialog shows what would happen first.
    fn data_view(&self) -> Element<'_, SessionsMessage> {
        let muted = muted_color();
        let caption =
            |text: String| widget::text::caption(text).class(cosmic::theme::Text::Color(muted));
        let row = |icon: &'static str, title: String, about: String, message: SessionsMessage| {
            widget::button::custom(
                widget::row::with_capacity(3)
                    .push(muted_icon(icon))
                    .push(
                        widget::column::with_capacity(2)
                            .push(widget::text::body(title))
                            .push(caption(about))
                            .width(Length::Fill),
                    )
                    .push(muted_icon("go-next-symbolic"))
                    .spacing(10)
                    .align_y(Alignment::Center),
            )
            .on_press(message)
            .padding([8, 10])
            .width(Length::Fill)
            .class(crate::design::list_row(false))
        };
        let group = |rows: Vec<Element<'static, SessionsMessage>>| {
            widget::container(widget::column::with_children(rows).spacing(2))
                .padding(4)
                .width(Length::Fill)
                .class(cosmic::theme::Container::Card)
        };
        let mut column = widget::column::with_capacity(9)
            .spacing(8)
            .push(caption(fl!("data-help")))
            .push(widget::text::caption_heading(
                fl!("data-import-from").to_uppercase(),
            ))
            .push(group(vec![
                row(
                    "utilities-terminal-symbolic",
                    "OpenSSH".into(),
                    fl!("data-openssh-about"),
                    SessionsMessage::ImportOpenSsh,
                )
                .into(),
                row(
                    "network-server-symbolic",
                    "Zashterminal".into(),
                    fl!("data-zash-about"),
                    SessionsMessage::PickFile(Purpose::ImportZash),
                )
                .into(),
                row(
                    "folder-symbolic",
                    "SecureCRT".into(),
                    fl!("data-securecrt-about"),
                    SessionsMessage::PickFile(Purpose::ImportSecureCrt),
                )
                .into(),
                row(
                    "document-revert-symbolic",
                    fl!("data-termora-source"),
                    fl!("data-termora-about"),
                    SessionsMessage::PickFile(Purpose::ImportTermora),
                )
                .into(),
            ]))
            .push(widget::text::caption_heading(
                fl!("data-export-title").to_uppercase(),
            ))
            .push(group(vec![
                row(
                    "document-save-symbolic",
                    fl!("data-export"),
                    fl!("data-export-about"),
                    SessionsMessage::AskExport,
                )
                .into(),
            ]))
            .push(caption(fl!("data-passwords")));
        if self.exporting {
            column = column.push(widget::text::body(fl!("data-export-writing")));
        }
        if self.importing {
            column = column.push(widget::text::body(fl!("import-reading")));
        }
        if let Some(error) = &self.data_error {
            column = column.push(
                widget::text::body(error.clone())
                    .class(cosmic::theme::Text::Color(crate::design::error_text())),
            );
        }
        if let Some(exported) = &self.exported {
            column = column.push(widget::text::body(fl!(
                "data-exported",
                path = exported.path.display().to_string()
            )));
            if exported.passwords > 0 {
                column = column.push(widget::text::body(fl!(
                    "data-exported-passwords",
                    count = exported.passwords
                )));
            }
            if !exported.missing.is_empty() {
                column = column.push(
                    widget::text::body(fl!(
                        "data-exported-missing",
                        names = exported.missing.join(", ")
                    ))
                    .class(cosmic::theme::Text::Color(crate::design::warning_text())),
                );
            }
            column = column.push(
                widget::button::text(fl!("data-open-folder"))
                    .on_press(SessionsMessage::OpenExported),
            );
        }
        column.into()
    }

    fn browse_view(&self, window_id: Option<window::Id>) -> Element<'_, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let actions = vec![
            icon_action(
                "document-new-symbolic",
                fl!("sessions-new-session-tooltip"),
                SessionsMessage::NewSession(self.selected_folder()),
            ),
            icon_action(
                "folder-new-symbolic",
                fl!("sessions-new-folder-tooltip"),
                SessionsMessage::NewFolder(self.selected_folder()),
            ),
        ];
        let mut search = widget::search_input(fl!("sessions-search"), &self.filter)
            .on_input(SessionsMessage::Filter)
            .on_focus(SessionsMessage::InputFocus);
        if !self.filter.is_empty() {
            search = search.on_clear(SessionsMessage::Filter(String::new()));
        }

        let mut list = widget::column::with_capacity(16).spacing(1);
        let filtering = !self.filter.trim().is_empty();

        if !self.loaded && self.error.is_none() {
            list = list.push(widget::text::caption(fl!("sessions-loading")));
        }
        if let Some(error) = &self.error {
            let muted = |text: String| {
                widget::text::caption(text).class(cosmic::theme::Text::Color(muted_color()))
            };
            list = list.push(if self.loaded {
                widget::column::with_children(vec![widget::text::caption(error.clone()).into()])
            } else {
                // Nothing could be read: which file, and what to do.
                let path = store::default_path()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                widget::column::with_children(vec![
                    widget::text::body(fl!("sessions-db-error")).into(),
                    muted(path).into(),
                    muted(error.clone()).into(),
                    muted(fl!("sessions-db-hint")).into(),
                    widget::button::standard(fl!("tunnels-retry"))
                        .on_press(SessionsMessage::Reload)
                        .into(),
                ])
                .spacing(8)
            });
        }

        let sections = !filtering && (!self.favorites.is_empty() || !self.recent.is_empty());
        if sections {
            if !self.favorites.is_empty() {
                list = list.push(self.section(
                    SECTION_FAVORITES,
                    fl!("sessions-favorites"),
                    self.favorites.len(),
                ));
                if !self.collapsed.contains(SECTION_FAVORITES) {
                    for (id, name) in &self.favorites {
                        list = list.push(self.session_row(
                            SECTION_FAVORITES,
                            id,
                            name,
                            false,
                            0,
                            window_id,
                        ));
                    }
                }
            }
            if !self.recent.is_empty() {
                list = list.push(self.section(
                    SECTION_RECENT,
                    fl!("sessions-recent"),
                    self.recent.len(),
                ));
                if !self.collapsed.contains(SECTION_RECENT) {
                    for (id, name, _) in &self.recent {
                        list = list.push(self.session_row(
                            SECTION_RECENT,
                            id,
                            name,
                            false,
                            0,
                            window_id,
                        ));
                    }
                }
            }
            list = list.push(self.section(
                SECTION_ALL,
                fl!("sessions-all"),
                self.catalog.sessions.len(),
            ));
        }

        let rows = &self.rows;
        if rows.is_empty() && self.loaded {
            list = list.push(if filtering {
                Element::from(widget::text::caption(fl!("sessions-no-match")))
            } else {
                empty_state("network-server-symbolic", fl!("sessions-empty"))
            });
        }
        if !sections || !self.collapsed.contains(SECTION_ALL) {
            for row in rows {
                match row.clone() {
                    Row::Folder {
                        id,
                        depth,
                        name,
                        expanded,
                        items,
                    } => {
                        list =
                            list.push(self.folder_row(id, depth, name, expanded, items, window_id))
                    }
                    Row::Item {
                        id,
                        depth,
                        name,
                        favorite,
                    } => {
                        list = list.push(self.session_row(
                            SECTION_ALL,
                            &id,
                            &name,
                            favorite,
                            depth,
                            window_id,
                        ));
                    }
                }
            }
        }

        widget::column::with_capacity(3)
            .push(self.header(View::Sessions, actions))
            .push(search)
            // Room on the right so the overlay scrollbar never covers counts.
            .push(
                widget::scrollable(list.padding([0, 10, 0, 0]))
                    .id(widget::Id::new(TREE_ID))
                    .on_scroll(SessionsMessage::Scrolled)
                    .height(Length::Fill),
            )
            .spacing(spacing.space_xs)
            .into()
    }

    /// Folder of the selected session, as the default parent for new items.
    fn selected_folder(&self) -> Option<String> {
        self.selected
            .as_deref()
            .and_then(|id| self.catalog.session(id))
            .and_then(|s| s.folder_id.clone())
    }

    fn section(
        &self,
        key: &'static str,
        label: String,
        count: usize,
    ) -> Element<'_, SessionsMessage> {
        tree_view::section(
            &label,
            count,
            self.collapsed.contains(key),
            SessionsMessage::ToggleSection(key),
        )
    }

    fn fit(&self, depth: usize, trailing: f32) -> usize {
        tree_view::fit(self.width, depth, trailing)
    }

    fn folder_row(
        &self,
        id: String,
        depth: usize,
        name: String,
        expanded: bool,
        sessions: usize,
        window_id: Option<window::Id>,
    ) -> Element<'_, SessionsMessage> {
        let menu = vec![
            Some((
                "media-playback-start-symbolic",
                fl!("sessions-open-all"),
                SessionsMessage::OpenFolder(id.clone()),
            )),
            None,
            Some((
                "document-new-symbolic",
                fl!("sessions-new-session"),
                SessionsMessage::NewSession(Some(id.clone())),
            )),
            Some((
                "folder-new-symbolic",
                fl!("sessions-new-folder"),
                SessionsMessage::NewFolder(Some(id.clone())),
            )),
            Some((
                "edit-symbolic",
                fl!("sessions-edit"),
                SessionsMessage::EditFolder(id.clone()),
            )),
            None,
            Some((
                "edit-delete-symbolic",
                fl!("sessions-delete"),
                SessionsMessage::AskDelete(Target::Folder(id.clone())),
            )),
        ];
        let (content, cut) = tree_view::folder_content(
            &name,
            depth,
            expanded,
            sessions,
            self.width,
            self.is_cursor(SECTION_ALL, true, &id),
        );
        self.item(
            content,
            cut.then_some(name),
            depth,
            self.is_cursor(SECTION_ALL, true, &id),
            SessionsMessage::ToggleFolder(id),
            menu,
            window_id,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn session_row(
        &self,
        section: &'static str,
        id: &str,
        name: &str,
        favorite: bool,
        depth: usize,
        window_id: Option<window::Id>,
    ) -> Element<'_, SessionsMessage> {
        let session = self.catalog.session(id);
        let ssh = session.is_some_and(|s| matches!(s.protocol, Protocol::Ssh(_)));
        let production = self.is_production(id);
        let tunnels = matches!(self.tunnel_status.get(id), Some(TunnelStatus::Running));
        let connected = self.connected.contains(id);

        // Badges carry text or a tooltip, so state never depends on color alone.
        let mut trailing: Vec<Element<'_, SessionsMessage>> = Vec::new();
        let mut trailing_width = 0.0;
        if favorite {
            trailing.push(
                crate::icon_cache::from_name("starred-symbolic")
                    .size(12)
                    .into(),
            );
            trailing_width += 18.0;
        }
        // Explained in the row's tooltip: a tooltip of its own would show
        // next to the row's one.
        if tunnels {
            trailing.push(
                crate::icon_cache::from_name(View::Tunnels.icon())
                    .size(14)
                    .into(),
            );
            trailing_width += 20.0;
        }
        // The connection dot has a fixed column so badges line up.
        // Widths include the 6 px row spacing before each item.
        const DOT: f32 = 14.0;
        const PROD_FULL: f32 = 48.0;
        const PROD_SHORT: f32 = 26.0;
        if production {
            // "PROD" unless it would leave the name too little room; "P"
            // keeps the marker textual either way.
            let short = self.fit(depth, trailing_width + PROD_FULL + DOT) < 10
                && name.chars().count() > self.fit(depth, trailing_width + PROD_FULL + DOT);
            trailing.push(
                widget::container(
                    widget::text::caption_heading(if short {
                        fl!("sessions-production-badge-short")
                    } else {
                        fl!("sessions-production-badge")
                    })
                    .size(10),
                )
                .padding([0, 5])
                .class(cosmic::theme::Container::custom(crate::design::badge_style))
                .into(),
            );
            trailing_width += if short { PROD_SHORT } else { PROD_FULL };
        }
        let dot: Element<'_, SessionsMessage> = if connected {
            widget::container(widget::Space::new().width(8).height(8))
                .class(cosmic::theme::Container::custom(crate::design::dot_style))
                .into()
        } else {
            widget::Space::new().width(8).height(8).into()
        };
        trailing.push(dot);
        trailing_width += DOT;

        let shown = crate::design::truncate_middle(name, self.fit(depth, trailing_width));
        let selected = self.is_cursor(section, false, id);
        let mut content = widget::row::with_capacity(4 + trailing.len())
            .push(widget::Space::new().width(16).height(16))
            .push(muted_icon(if ssh {
                "network-server-symbolic"
            } else {
                "utilities-terminal-symbolic"
            }))
            .push(name_label(
                shown.clone().unwrap_or_else(|| name.to_string()),
                selected,
            ))
            .spacing(6)
            .align_y(Alignment::Center);
        for badge in trailing {
            content = content.push(badge);
        }

        let id = id.to_string();
        // Connection actions, organisation, then the destructive one apart.
        let mut menu = vec![Some((
            "media-playback-start-symbolic",
            fl!("sessions-open"),
            SessionsMessage::Open(id.clone()),
        ))];
        if ssh {
            menu.push(Some((
                "folder-open-symbolic",
                fl!("sftp-open"),
                SessionsMessage::OpenSftp(id.clone()),
            )));
            menu.push(Some((
                "utilities-terminal-symbolic",
                fl!("sftp-terminal"),
                SessionsMessage::OpenSftpTerminal(id.clone()),
            )));
            if session.is_some_and(|s| !s.tunnels.is_empty()) {
                menu.push(Some(
                    if self
                        .tunnel_status
                        .get(&id)
                        .is_some_and(TunnelStatus::active)
                    {
                        (
                            "media-playback-stop-symbolic",
                            fl!("tunnels-stop"),
                            SessionsMessage::StopTunnels(id.clone()),
                        )
                    } else {
                        (
                            "media-playback-start-symbolic",
                            fl!("tunnels-start"),
                            SessionsMessage::StartTunnels(id.clone()),
                        )
                    },
                ));
            }
            menu.push(Some((
                View::Tunnels.icon(),
                fl!("tunnels-manage"),
                if session.is_some_and(|s| !s.tunnels.is_empty()) {
                    SessionsMessage::ManageTunnels(id.clone())
                } else {
                    SessionsMessage::EditTunnels(id.clone())
                },
            )));
        }
        let is_favorite = session.is_some_and(|s| s.favorite);
        menu.extend([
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
                    fl!("sessions-favorite")
                },
                SessionsMessage::ToggleFavorite(id.clone()),
            )),
            Some((
                "edit-symbolic",
                fl!("sessions-edit"),
                SessionsMessage::EditSession(id.clone()),
            )),
            Some((
                "edit-copy-symbolic",
                fl!("sessions-duplicate"),
                SessionsMessage::Duplicate(id.clone()),
            )),
            None,
            Some((
                "edit-delete-symbolic",
                fl!("sessions-delete"),
                SessionsMessage::AskDelete(Target::Session(id.clone())),
            )),
        ]);
        // Full name, environment and folder: also for names that fit, since
        // the badges are abbreviated.
        let details = session.map(|s| {
            let mut text = s.name.clone();
            if production {
                text.push_str(" · ");
                text.push_str(&fl!("sessions-production-marker"));
            }
            let path = self.catalog.folder_path(s.folder_id.as_deref());
            if !path.is_empty() {
                text.push('\n');
                text.push_str(&path);
            }
            if connected {
                text.push('\n');
                text.push_str(&fl!("sessions-connected-marker"));
            }
            if tunnels {
                let count = Tunnel::parse_list(&s.tunnels).map_or(0, |l| l.len());
                text.push('\n');
                text.push_str(&fl!("tunnels-tree-marker", count = count));
            }
            text
        });
        let _ = shown;
        self.item(
            content.into(),
            details,
            depth,
            selected,
            SessionsMessage::Select(section, id),
            menu,
            window_id,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn item<'a>(
        &'a self,
        content: Element<'a, SessionsMessage>,
        full_name: Option<String>,
        depth: usize,
        selected: bool,
        on_press: SessionsMessage,
        menu: Vec<MenuEntry<SessionsMessage>>,
        window_id: Option<window::Id>,
    ) -> Element<'a, SessionsMessage> {
        tree_view::item(
            content,
            full_name,
            RowStyle {
                depth,
                selected,
                keyboard: self.tree_focused(),
                width: self.width,
                window_id,
            },
            on_press,
            menu,
            SessionsMessage::Surface,
            SessionsMessage::Actions,
        )
    }
}

impl SessionsPanel {
    /// The modal for the current editor or confirmation, if any.
    /// `max_height` is the room the window leaves for it.
    pub fn dialog(&self, max_height: f32) -> Option<Element<'_, SessionsMessage>> {
        match &self.mode {
            Mode::Browse => self.sftp().and_then(|view| {
                let dialog = view.delete_dialog()?;
                Some(dialog.map(view.addressed()).map(SessionsMessage::Sftp))
            }),
            Mode::Editing(editor) => Some(self.editor_dialog(editor, max_height)),
            Mode::Deleting {
                target,
                label,
                contents,
                secret_error,
            } => Some(self.delete_dialog(target, label, *contents, secret_error.as_deref())),
            Mode::Importing(review) => {
                let production = |item: &interchange::ImportedSession| {
                    item.draft.tags.iter().any(|tag| marks_production(tag))
                        || marks_production(&item.folder.join("/"))
                };
                Some(
                    widget::dialog()
                        .title(fl!("import-title"))
                        .control(
                            review
                                .view(max_height, production)
                                .map(SessionsMessage::Import),
                        )
                        .width(Length::Fixed(620.0))
                        .primary_action(review.confirm().map(SessionsMessage::Import))
                        .secondary_action(
                            widget::button::standard(fl!("cancel")).on_press_maybe(
                                (!review.writing).then_some(SessionsMessage::Cancel),
                            ),
                        )
                        .into(),
                )
            }
            Mode::Imported(outcome) => {
                let mut dialog = widget::dialog()
                    .title(fl!("import-done"))
                    .control(outcome.view().map(SessionsMessage::Import))
                    .secondary_action(
                        widget::button::standard(fl!("settings-close"))
                            .on_press(SessionsMessage::Cancel),
                    );
                if outcome.has_sessions() {
                    dialog = dialog.primary_action(
                        widget::button::suggested(fl!("import-reveal"))
                            .on_press(SessionsMessage::Import(ImportMessage::Reveal)),
                    );
                }
                Some(dialog.into())
            }
            Mode::Exporting(export) => Some(
                widget::dialog()
                    .title(fl!("data-export"))
                    .control(export.view().map(SessionsMessage::Export))
                    .secondary_action(
                        widget::button::standard(fl!("cancel")).on_press(SessionsMessage::Cancel),
                    )
                    .primary_action(
                        widget::button::suggested(fl!("data-export-go")).on_press_maybe(
                            export
                                .ready()
                                .then_some(SessionsMessage::PickFile(Purpose::Export)),
                        ),
                    )
                    .into(),
            ),
            Mode::ClearingHistory => Some(
                widget::dialog()
                    .title(fl!("history-clear-connections-title"))
                    .body(fl!(
                        "history-clear-connections-body",
                        count = self.catalog.history.len()
                    ))
                    .secondary_action(
                        widget::button::standard(fl!("cancel")).on_press(SessionsMessage::Cancel),
                    )
                    .primary_action(
                        widget::button::destructive(fl!("history-clear"))
                            .on_press(SessionsMessage::ClearHistory),
                    )
                    .into(),
            ),
            Mode::ConfirmTunnels(id) => Some(self.exposure_dialog(id)),
        }
    }

    fn editor_dialog<'a>(
        &'a self,
        editor: &'a Editor,
        max_height: f32,
    ) -> Element<'a, SessionsMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let title = match (editor.is_folder, editor.id.is_some()) {
            (true, false) => fl!("sessions-create-folder"),
            (true, true) => fl!("sessions-edit-folder"),
            (false, false) => fl!("sessions-create-session"),
            (false, true) => fl!("sessions-edit-session"),
        };
        let hint = |text: String| {
            widget::text::caption(text).class(cosmic::theme::Text::Color(muted_color()))
        };
        let from = &editor.inherited;
        let field_with = |label: String,
                          value: &'a str,
                          field: Field,
                          beside: Option<Element<'a, SessionsMessage>>|
         -> Element<'a, SessionsMessage> {
            // An empty field shows what the connection will really use.
            let (placeholder, origin) = match field.inherited(from) {
                Value::Unset => (field.placeholder(), None),
                Value::Unknown => (fl!("editor-openssh-decides"), None),
                Value::Known(theirs) if value.trim().is_empty() => {
                    (theirs.clone(), Some(fl!("editor-inherited")))
                }
                Value::Known(theirs) => (
                    theirs.clone(),
                    Some(fl!("editor-overridden", value = theirs.as_str())),
                ),
            };
            let origin = match (field, &from.host_name) {
                (Field::Host, Value::Known(server)) => {
                    Some(fl!("editor-alias-server", server = server.as_str()))
                }
                (Field::Host, _) if from.alias => Some(fl!("editor-alias")),
                _ => origin,
            };
            widget::column::with_capacity(3)
                .push(widget::text::caption(label))
                .push(
                    widget::row::with_capacity(2)
                        .push(
                            widget::text_input(placeholder, value)
                                .on_input(move |v| SessionsMessage::Field(field, v))
                                .id(field.id())
                                .on_focus(SessionsMessage::InputFocus),
                        )
                        .push_maybe(beside)
                        .spacing(spacing.space_xs)
                        .align_y(Alignment::Center),
                )
                .push_maybe(origin.map(hint))
                .spacing(4)
                .width(Length::Fill)
                .into()
        };
        let field = |label: String, value: &'a str, field: Field| -> Element<'a, SessionsMessage> {
            field_with(label, value, field, None)
        };
        let choice = |label: String,
                      options: Vec<String>,
                      selected: usize,
                      on: fn(usize) -> SessionsMessage|
         -> Element<'a, SessionsMessage> {
            widget::column::with_capacity(2)
                .push(widget::text::caption(label))
                .push(access::dropdown(options, Some(selected), Length::Fill, on))
                .spacing(4)
                .into()
        };
        let folder = || {
            choice(
                fl!("sessions-folder"),
                editor.parent_labels.clone(),
                editor.parent,
                SessionsMessage::ParentChoice,
            )
        };

        let mut rows: Vec<Element<'a, SessionsMessage>> = Vec::with_capacity(12);
        if editor.is_folder {
            rows.push(field(fl!("sessions-name"), &editor.name, Field::Name));
            rows.push(folder());
        } else {
            match editor.page {
                Page::General => {
                    rows.push(
                        widget::row::with_capacity(2)
                            .push(
                                widget::container(field(
                                    fl!("sessions-name"),
                                    &editor.name,
                                    Field::Name,
                                ))
                                .width(Length::FillPortion(3)),
                            )
                            .push(widget::container(folder()).width(Length::FillPortion(2)))
                            .spacing(spacing.space_s)
                            .into(),
                    );
                    rows.push(choice(
                        fl!("sessions-protocol"),
                        vec![fl!("editor-protocol-local"), fl!("editor-protocol-ssh")],
                        usize::from(editor.ssh),
                        SessionsMessage::ProtocolChoice,
                    ));
                    if editor.ssh {
                        rows.push(form_section(fl!("editor-server").to_uppercase()));
                        rows.push(
                            widget::row::with_capacity(2)
                                .push(field(fl!("editor-host"), &editor.host, Field::Host))
                                .push(
                                    widget::container(field(
                                        fl!("editor-port"),
                                        &editor.port,
                                        Field::Port,
                                    ))
                                    .width(Length::Fixed(140.0)),
                                )
                                .spacing(spacing.space_s)
                                .into(),
                        );
                        if editor.alias_missing() {
                            rows.push(widget::text::caption(fl!("editor-alias-missing")).into());
                        }
                        rows.push(field(fl!("editor-user"), &editor.user, Field::User));
                        rows.push(form_section(fl!("sessions-auth").to_uppercase()));
                        rows.push(choice(
                            fl!("editor-auth-method"),
                            vec![
                                fl!("sessions-auth-auto"),
                                fl!("sessions-auth-key"),
                                fl!("sessions-auth-password"),
                            ],
                            editor.auth,
                            SessionsMessage::AuthChoice,
                        ));
                        // A key plays no part when only the password is offered.
                        if AuthMethod::ALL.get(editor.auth) != Some(&AuthMethod::Password) {
                            rows.push(field_with(
                                fl!("editor-identity-file"),
                                &editor.identity_file,
                                Field::IdentityFile,
                                Some(
                                    widget::button::standard(fl!("editor-browse"))
                                        .on_press(SessionsMessage::PickFile(Purpose::IdentityFile))
                                        .into(),
                                ),
                            ));
                        }
                        rows.push(credential_view(editor));
                    } else {
                        rows.push(field(
                            fl!("editor-command"),
                            &editor.command,
                            Field::Command,
                        ));
                        rows.push(field(
                            fl!("sessions-directory"),
                            &editor.directory,
                            Field::Directory,
                        ));
                    }
                }
                Page::Connection => {
                    rows.push(field(
                        fl!("editor-jump"),
                        &editor.proxy_jump,
                        Field::ProxyJump,
                    ));
                    rows.push(
                        widget::row::with_capacity(2)
                            .push(field(
                                fl!("editor-keepalive"),
                                &editor.keepalive,
                                Field::Keepalive,
                            ))
                            .push(field(
                                fl!("editor-timeout"),
                                &editor.timeout,
                                Field::Timeout,
                            ))
                            .spacing(spacing.space_s)
                            .into(),
                    );
                    if !from.others.is_empty() {
                        rows.push(
                            hint(fl!(
                                "editor-openssh-others",
                                options = from.others.join(", ")
                            ))
                            .into(),
                        );
                    }
                }
                Page::Tunnels => rows.extend(match &editor.tunnel_form {
                    Some(form) => tunnel_form_view(form, &form_others(editor, form)),
                    None => tunnel_list_view(editor),
                }),
                Page::Organization => {
                    rows.push(field(
                        fl!("sessions-description"),
                        &editor.description,
                        Field::Description,
                    ));
                    rows.push(field(fl!("editor-tags"), &editor.tags, Field::Tags));
                    rows.push(
                        access(
                            widget::checkbox(editor.favorite)
                                .label(fl!("editor-favorite"))
                                .on_toggle(SessionsMessage::Favorite),
                            Control::Click,
                        )
                        .into(),
                    );
                }
            }
        }

        let form = widget::column::with_children(rows)
            .spacing(spacing.space_s)
            // Room for the scrollbar, which overlays the content.
            .padding(cosmic::iced::Padding::ZERO.right(spacing.space_s));
        // Dialog chrome (title, identity, actions, padding) takes about
        // 230 px; 24 more keep a margin from the window edges. The tallest
        // page fits whole in 600 px.
        let body_height = (max_height - 254.0).clamp(160.0, 600.0);
        let mut content = widget::column::with_capacity(2).spacing(spacing.space_s);
        if let Some(error) = &editor.error {
            content = content.push(
                widget::container(
                    widget::row::with_capacity(2)
                        .push(crate::icon_cache::from_name("dialog-error-symbolic").size(16))
                        .push(widget::text::body(error.clone()).width(Length::Fill))
                        .spacing(spacing.space_xs)
                        .align_y(Alignment::Center),
                )
                .padding([6, 10])
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(
                    crate::design::error_banner_style,
                )),
            );
        }
        // The banner takes its room from the form, so the dialog keeps its
        // size and the buttons stay put.
        let form_height = if editor.error.is_some() {
            body_height - 44.0
        } else {
            body_height
        };
        content = content.push(
            widget::scrollable(form)
                // Named by page, so each one starts at its top.
                .id(editor.page.id())
                .height(if editor.is_folder {
                    Length::Shrink
                } else {
                    Length::Fixed(form_height)
                })
                .width(Length::Fill),
        );
        let control: Element<'a, SessionsMessage> = if editor.is_folder {
            content.into()
        } else {
            // Which session is being edited stays visible on every category.
            let mut identity = widget::row::with_capacity(4)
                .spacing(8)
                .align_y(Alignment::Center);
            if !editor.name.trim().is_empty() {
                identity = identity.push(widget::text::heading(editor.name.clone()));
            }
            if editor
                .id
                .as_deref()
                .is_some_and(|id| self.is_production(id))
            {
                identity = identity.push(
                    widget::container(
                        widget::text::caption_heading(fl!("sessions-production-badge")).size(10),
                    )
                    .padding([0, 5])
                    .class(cosmic::theme::Container::custom(crate::design::badge_style)),
                );
            }
            identity = identity.push(
                widget::text::caption(if editor.ssh && editor.inherited.alias {
                    fl!("editor-linked")
                } else if editor.ssh {
                    fl!("editor-protocol-ssh")
                } else {
                    fl!("editor-protocol-local")
                })
                .class(cosmic::theme::Text::Color(muted_color())),
            );
            let mut nav = widget::column::with_capacity(5).spacing(2);
            for &page in Page::pages(editor.ssh) {
                let active = editor.page == page;
                let label = widget::text::body(page.title());
                nav = nav.push(
                    widget::button::custom(
                        widget::row::with_capacity(2)
                            .push(
                                crate::icon_cache::from_name(page.icon())
                                    .size(16)
                                    .icon()
                                    .opacity(0.7),
                            )
                            .push(if active {
                                label.font(cosmic::font::semibold())
                            } else {
                                label
                            })
                            .spacing(8)
                            .align_y(Alignment::Center),
                    )
                    .on_press(SessionsMessage::EditorPage(page))
                    .class(crate::design::list_row(active))
                    .padding([6, 8])
                    .width(Length::Fill),
                );
            }
            let body = widget::row::with_capacity(3)
                .push(widget::container(nav).width(Length::Fixed(150.0)))
                .push(
                    widget::container(widget::Space::new().width(1).height(body_height)).class(
                        cosmic::theme::Container::custom(|t| {
                            cosmic::iced::widget::container::Style {
                                background: Some(
                                    cosmic::iced::Color::from(t.cosmic().background(false).divider)
                                        .into(),
                                ),
                                ..Default::default()
                            }
                        }),
                    ),
                )
                .push(content)
                .spacing(spacing.space_m);
            widget::column::with_capacity(2)
                .push(identity)
                .push(body)
                .spacing(spacing.space_s)
                .into()
        };

        let dialog = widget::dialog()
            .title(title)
            .control(control)
            .width(Length::Fixed(if editor.is_folder { 460.0 } else { 720.0 }));
        if editor.confirm_stop {
            dialog
                .tertiary_action(
                    widget::text::body(fl!("tunnels-edit-running")).width(Length::Fixed(330.0)),
                )
                .secondary_action(
                    widget::button::standard(fl!("cancel")).on_press(SessionsMessage::KeepRunning),
                )
                .primary_action(
                    widget::button::destructive(fl!("tunnels-stop-and-save"))
                        .on_press(SessionsMessage::StopAndSave),
                )
                .into()
        } else if let Some(form) = &editor.tunnel_form {
            let mut apply = widget::button::suggested(if form.index.is_some() {
                fl!("tunnels-form-apply")
            } else {
                fl!("tunnels-add")
            });
            if form.tunnel(&form_others(editor, form)).is_ok() {
                apply = apply.on_press(SessionsMessage::TunnelApply);
            }
            dialog
                .secondary_action(
                    widget::button::standard(fl!("tunnels-form-back"))
                        .on_press(SessionsMessage::TunnelFormCancel),
                )
                .primary_action(apply)
                .into()
        } else if editor.confirm_discard {
            dialog
                .tertiary_action(widget::text::body(fl!("editor-discard-question")))
                .secondary_action(
                    widget::button::standard(fl!("editor-keep-editing"))
                        .on_press(SessionsMessage::KeepEditing),
                )
                .primary_action(
                    widget::button::destructive(fl!("editor-discard"))
                        .on_press(SessionsMessage::DiscardChanges),
                )
                .into()
        } else {
            dialog
                .secondary_action(
                    widget::button::standard(fl!("cancel")).on_press(SessionsMessage::Cancel),
                )
                .primary_action(if editor.saving {
                    widget::button::suggested(fl!("editor-saving"))
                } else if editor.tunnel_form.is_some() {
                    // The open forwarding form is applied or cancelled first.
                    widget::button::suggested(fl!("save"))
                } else {
                    widget::button::suggested(fl!("save")).on_press(SessionsMessage::Save)
                })
                .into()
        }
    }

    /// Asks before starting a group whose listeners may be reachable from
    /// other machines.
    fn exposure_dialog<'a>(&'a self, id: &'a str) -> Element<'a, SessionsMessage> {
        let session = self.catalog.session(id);
        let name = session.map(|s| s.name.clone()).unwrap_or_default();
        let list = session
            .and_then(|s| Tunnel::parse_list(&s.tunnels).ok())
            .unwrap_or_default();
        let mut identity = widget::row::with_capacity(2)
            .push(widget::text::heading(name))
            .spacing(8)
            .align_y(Alignment::Center);
        if self.is_production(id) {
            identity = identity.push(production_badge());
        }
        let mut body = widget::column::with_capacity(list.len() + 3)
            .push(identity)
            .spacing(8);
        for tunnel in list.iter().filter(|t| may_be_exposed(t)) {
            body = body.push(
                widget::container(
                    widget::column::with_capacity(2)
                        .push(widget::text::body(format!(
                            "{} · {}",
                            kind_label(tunnel.kind),
                            listen_label(tunnel.kind)
                        )))
                        .push(widget::text::monotext(endpoint(
                            &tunnel.bind_address,
                            tunnel.bind_port,
                        )))
                        .spacing(2),
                )
                .padding([6, 10])
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(
                    crate::design::table_header_style,
                )),
            );
        }
        if list.iter().any(|t| !t.is_loopback()) {
            body = body.push(widget::text::body(fl!("tunnels-exposed-risk")));
        }
        if list.iter().any(|t| t.kind == Kind::Remote) {
            body = body.push(widget::text::body(fl!("tunnels-remote-unverified")));
        }
        if list
            .iter()
            .any(|t| !t.is_loopback() && t.kind == Kind::Dynamic)
        {
            body = body.push(widget::text::body(fl!("tunnels-socks-open")));
        }
        widget::dialog()
            .title(fl!("tunnels-exposed-title"))
            .control(body)
            .secondary_action(
                widget::button::standard(fl!("cancel")).on_press(SessionsMessage::Cancel),
            )
            .primary_action(
                widget::button::destructive(fl!("tunnels-start"))
                    .on_press(SessionsMessage::ConfirmTunnels),
            )
            .into()
    }

    fn delete_dialog<'a>(
        &'a self,
        target: &'a Target,
        label: &'a str,
        contents: usize,
        secret_error: Option<&str>,
    ) -> Element<'a, SessionsMessage> {
        let mut body = match target {
            Target::Session(_) => fl!("sessions-delete-session-body", name = label),
            Target::Folder(_) => fl!(
                "sessions-delete-folder-body",
                name = label,
                count = contents
            ),
        };
        if !self.running_groups(target).is_empty() {
            body = format!("{body}\n\n{}", fl!("tunnels-delete-running"));
        }
        let confirm = match secret_error {
            Some(error) => {
                body = fl!("sessions-delete-secret-kept", error = error);
                fl!("sessions-delete-anyway")
            }
            None => fl!("sessions-delete"),
        };
        widget::dialog()
            .title(fl!("sessions-delete"))
            .body(body)
            .secondary_action(
                widget::button::standard(fl!("cancel")).on_press(SessionsMessage::Cancel),
            )
            .primary_action(
                widget::button::destructive(confirm).on_press(SessionsMessage::ConfirmDelete),
            )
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

/// The editor's target, checked like a connection would check it. Errors
/// name the field so the editor can show it.
fn ssh_target(editor: &Editor) -> Result<SshTarget, (Field, String)> {
    fn number<T: std::str::FromStr>(
        field: Field,
        text: &str,
        label: String,
    ) -> Result<Option<T>, (Field, String)> {
        optional_number(text, || {
            fl!("sessions-number-invalid", field = label.clone())
        })
        .map_err(|e| (field, e))
    }
    let target = SshTarget {
        host: editor.host.clone(),
        port: number(Field::Port, &editor.port, fl!("editor-port"))?,
        user: editor.user.clone(),
        auth: AuthMethod::ALL
            .get(editor.auth)
            .copied()
            .unwrap_or_default(),
        identity_file: editor.identity_file.clone(),
        proxy_jump: editor.proxy_jump.clone(),
        keepalive: number(
            Field::Keepalive,
            &editor.keepalive,
            fl!("sessions-keepalive"),
        )?,
        connect_timeout: number(Field::Timeout, &editor.timeout, fl!("sessions-timeout"))?,
    };
    target.validated().map(|_| target).map_err(|e| {
        use crate::connections::ssh::TargetField;
        let field = match e.field {
            TargetField::Host => Field::Host,
            TargetField::User => Field::User,
            TargetField::Port => Field::Port,
            TargetField::IdentityFile => Field::IdentityFile,
            TargetField::ProxyJump => Field::ProxyJump,
            TargetField::Keepalive => Field::Keepalive,
            TargetField::Timeout => Field::Timeout,
        };
        (field, e.message)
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
            return Err(StoreError::Unavailable(error.to_string()));
        }
        return store
            .run(move |c| store::set_credential(c, &id, true))
            .await;
    }
    if drop_secret {
        credentials::delete(vec![id.clone()])
            .await
            .map_err(|e| StoreError::Unavailable(e.to_string()))?;
        return store
            .run(move |c| store::set_credential(c, &id, false))
            .await;
    }
    Ok(())
}

/// Writes a file readable only by the user (exports describe infrastructure).
/// Writes next to the destination, then takes its place: a failure leaves the
/// file there was.
fn write_private(path: &std::path::Path, contents: &str) -> Result<(), String> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let part = path.with_file_name(crate::connections::sftp::part_name());
    let write = || {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&part)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&part, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&part);
        fail(e)
    })
}

fn read_text(path: &std::path::Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            fl!("import-missing", path = path.display().to_string())
        }
        std::io::ErrorKind::PermissionDenied => fl!("import-denied"),
        _ => fl!("import-unreadable"),
    })
}

/// A tag or folder name that stands for production.
fn marks_production(text: &str) -> bool {
    let text = text.to_lowercase();
    ["prod", "produção", "producao"]
        .iter()
        .any(|m| text.contains(m))
}

fn production_badge<'a>() -> Element<'a, SessionsMessage> {
    widget::container(widget::text::caption_heading(fl!("sessions-production-badge")).size(10))
        .padding([0, 5])
        .class(cosmic::theme::Container::custom(crate::design::badge_style))
        .into()
}

/// Listens somewhere other machines may reach: off loopback, or on the
/// server, whose GatewayPorts setting may widen even a loopback request.
fn may_be_exposed(tunnel: &Tunnel) -> bool {
    !tunnel.is_loopback() || tunnel.kind == Kind::Remote
}

fn kind_label(kind: Kind) -> String {
    match kind {
        Kind::Local => fl!("tunnel-kind-local"),
        Kind::Remote => fl!("tunnel-kind-remote"),
        Kind::Dynamic => fl!("tunnel-kind-dynamic"),
    }
}

/// Which machine opens the port.
fn listen_label(kind: Kind) -> String {
    match kind {
        Kind::Local | Kind::Dynamic => fl!("tunnel-listen-local"),
        Kind::Remote => fl!("tunnel-listen-remote"),
    }
}

/// Which machine reaches the destination.
fn target_label(kind: Kind) -> String {
    match kind {
        Kind::Local => fl!("tunnel-target-via-server"),
        Kind::Remote | Kind::Dynamic => fl!("tunnel-target-via-local"),
    }
}

/// `host:port`, with IPv6 addresses in brackets.
fn endpoint(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Listen line, destination line (or the SOCKS note) of a forwarding.
fn tunnel_lines(tunnel: &Tunnel) -> (String, String) {
    let target = match &tunnel.target {
        Some((host, port)) => format!("→ {}", endpoint(host, *port)),
        None => fl!("tunnel-socks"),
    };
    (endpoint(&tunnel.bind_address, tunnel.bind_port), target)
}

/// One forwarding in the Tunnels view: kind, where it listens, where it
/// leads. The group's state applies to all of them.
fn tunnel_card<'a>(tunnel: &Tunnel, narrow: bool) -> Element<'a, SessionsMessage> {
    let (listen, target) = tunnel_lines(tunnel);
    // Two or three lines: kind and side, where it listens, where it leads.
    // The full explanation is in the tooltip and in the editor.
    let side = match tunnel.kind {
        Kind::Local => fl!("tunnel-side-local"),
        Kind::Remote => fl!("tunnel-side-remote"),
        Kind::Dynamic => fl!("tunnel-socks"),
    };
    // A narrow panel keeps the kind only; the side is in the tooltip.
    let mut kind = widget::row::with_capacity(2)
        .push(widget::text::body(kind_label(tunnel.kind)).font(cosmic::font::semibold()))
        .spacing(6)
        .align_y(Alignment::Center);
    if !narrow {
        kind = kind.push(
            widget::text::caption(format!("· {side}"))
                .class(cosmic::theme::Text::Color(muted_color())),
        );
    }
    let mut column = widget::column::with_capacity(4)
        .push(kind)
        .push(widget::text::monotext(listen.clone()).size(13))
        .spacing(2);
    if tunnel.kind != Kind::Dynamic {
        column = column.push(
            widget::text::monotext(target.clone())
                .size(13)
                .class(cosmic::theme::Text::Color(muted_color())),
        );
    }
    if !tunnel.is_loopback() {
        column = column.push(warning_line(fl!("tunnels-exposed-short")));
    }
    let mut details = format!("{}: {listen}", listen_label(tunnel.kind));
    if tunnel.kind != Kind::Dynamic {
        details.push_str(&format!(
            "\n{}: {}",
            target_label(tunnel.kind),
            target.trim_start_matches("→ ")
        ));
    }
    details.push('\n');
    details.push_str(&tunnel.spec());
    widget::tooltip(
        widget::container(column)
            .padding(8)
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(
                crate::design::table_header_style,
            )),
        widget::text::caption(details),
        widget::tooltip::Position::Bottom,
    )
    .into()
}

fn warning_line<'a>(text: String) -> Element<'a, SessionsMessage> {
    widget::row::with_capacity(2)
        .push(
            crate::icon_cache::from_name("dialog-warning-symbolic")
                .size(14)
                .icon()
                .class(cosmic::theme::Svg::Custom(std::rc::Rc::new(|t| {
                    cosmic::iced::widget::svg::Style {
                        color: Some(t.cosmic().warning_text_color().into()),
                    }
                }))),
        )
        .push(
            widget::text::caption(text)
                .class(cosmic::theme::Text::Color(crate::design::warning_text()))
                .width(Length::Fill),
        )
        .spacing(6)
        .into()
}

/// Title of a group of fields.
fn form_section(text: String) -> Element<'static, SessionsMessage> {
    widget::text::caption_heading(text)
        .class(cosmic::theme::Text::Color(muted_color()))
        .into()
}

/// The stored password or passphrase of the session and what can be done to it.
fn credential_view(editor: &Editor) -> Element<'_, SessionsMessage> {
    if !credentials::AVAILABLE {
        return widget::text::caption(fl!("sessions-secret-unavailable")).into();
    }
    // One stored secret: its label follows the method so it never looks like
    // two independent credentials.
    let label = match AuthMethod::ALL.get(editor.auth) {
        Some(AuthMethod::Password) => fl!("editor-secret-password"),
        Some(AuthMethod::PublicKey) => fl!("editor-secret-passphrase"),
        _ => fl!("editor-secret-any"),
    };
    let (state, actions) = match (editor.secret_action, editor.has_secret) {
        (SecretAction::Replace, _) => (None, vec![(SecretAction::Keep, fl!("cancel"))]),
        (SecretAction::Remove, _) => (
            Some(fl!("editor-secret-removing")),
            vec![(SecretAction::Keep, fl!("editor-secret-undo"))],
        ),
        (SecretAction::Keep, true) => (
            Some(fl!("editor-secret-saved")),
            vec![
                (SecretAction::Replace, fl!("editor-secret-replace")),
                (SecretAction::Remove, fl!("editor-secret-remove")),
            ],
        ),
        (SecretAction::Keep, false) => (
            Some(fl!("editor-secret-none")),
            vec![(SecretAction::Replace, fl!("editor-secret-add"))],
        ),
    };
    let mut row = widget::row::with_capacity(4)
        .spacing(cosmic::theme::active().cosmic().spacing.space_xs)
        .align_y(Alignment::Center);
    row = match state {
        Some(text) => row.push(widget::text::body(text).width(Length::Fill)),
        None => row.push(
            widget::secure_input(
                "",
                editor.secret.unsecure(),
                Some(SessionsMessage::ToggleSecretVisible),
                !editor.secret_visible,
            )
            .id(widget::Id::new(SECRET_ID))
            .on_input(|v| SessionsMessage::Secret(SecUtf8::from(v))),
        ),
    };
    if editor.has_secret && editor.secret_action == SecretAction::Keep {
        let shown = !matches!(
            editor.stored_secret,
            StoredSecret::Hidden | StoredSecret::Failed(_)
        );
        row = row.push(
            widget::button::standard(if shown {
                fl!("editor-secret-hide")
            } else {
                fl!("editor-secret-show")
            })
            .on_press(SessionsMessage::ShowSecret(!shown)),
        );
    }
    for (action, text) in actions {
        row = row
            .push(widget::button::standard(text).on_press(SessionsMessage::SecretChoice(action)));
    }
    widget::column::with_capacity(4)
        .push(widget::text::caption(label))
        .push(row)
        .push_maybe(match &editor.stored_secret {
            StoredSecret::Hidden => None,
            StoredSecret::Asking => Some(widget::text::body(fl!("keyring-waiting"))),
            StoredSecret::Shown(secret) => Some(
                widget::text::monotext(secret.unsecure())
                    .wrapping(cosmic::iced::widget::text::Wrapping::Glyph),
            ),
            StoredSecret::Failed(error) => Some(
                widget::text::body(error.as_str())
                    .class(cosmic::theme::Text::Color(crate::design::warning_text())),
            ),
        })
        .push(
            widget::text::caption(fl!("editor-secret-keyring"))
                .class(cosmic::theme::Text::Color(muted_color())),
        )
        .spacing(6)
        .into()
}

/// The Tunnels category of the session editor: the configured forwardings.
fn tunnel_list_view(editor: &Editor) -> Vec<Element<'_, SessionsMessage>> {
    let mut rows: Vec<Element<'_, SessionsMessage>> = vec![
        widget::column::with_capacity(2)
            .push(widget::text::heading(fl!("tunnels-forwardings")))
            .push(
                widget::text::caption(fl!("tunnels-forwardings-help"))
                    .class(cosmic::theme::Text::Color(muted_color())),
            )
            .spacing(2)
            .into(),
    ];
    if let Some(legacy) = &editor.tunnels_legacy {
        rows.push(warning_line(fl!("tunnels-legacy", text = legacy.as_str())));
        rows.push(
            widget::button::standard(fl!("tunnels-legacy-discard"))
                .on_press(SessionsMessage::TunnelLegacyDiscard)
                .into(),
        );
        return rows;
    }
    if editor.tunnels.is_empty() {
        rows.push(
            widget::text::body(fl!("tunnels-none"))
                .class(cosmic::theme::Text::Color(muted_color()))
                .into(),
        );
    }
    for (index, tunnel) in editor.tunnels.iter().enumerate() {
        let (listen, target) = tunnel_lines(tunnel);
        let mut info = widget::column::with_capacity(4)
            .push(
                widget::row::with_capacity(2)
                    .push(
                        widget::text::body(kind_label(tunnel.kind)).font(cosmic::font::semibold()),
                    )
                    .push(
                        widget::text::caption(format!("· {}", listen_label(tunnel.kind)))
                            .class(cosmic::theme::Text::Color(muted_color())),
                    )
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .push(widget::text::monotext(listen))
            .push(widget::text::caption(target).class(cosmic::theme::Text::Color(muted_color())))
            .spacing(2)
            .width(Length::Fill);
        if !tunnel.is_loopback() {
            info = info.push(warning_line(fl!("tunnels-exposed-warning")));
        }
        rows.push(
            widget::container(
                widget::row::with_capacity(3)
                    .push(info)
                    .push(icon_action(
                        "edit-symbolic",
                        fl!("tunnels-edit-one"),
                        SessionsMessage::TunnelEdit(index),
                    ))
                    .push(icon_action(
                        "edit-delete-symbolic",
                        fl!("tunnels-remove-one"),
                        SessionsMessage::TunnelRemove(index),
                    ))
                    .spacing(4)
                    .align_y(Alignment::Center),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(
                crate::design::table_header_style,
            ))
            .into(),
        );
    }
    rows.push(
        widget::button::standard(fl!("tunnels-add"))
            .leading_icon(crate::icon_cache::from_name("list-add-symbolic").size(16))
            .on_press(SessionsMessage::TunnelAdd)
            .into(),
    );
    rows.push(
        widget::text::caption(fl!("tunnels-group-note"))
            .class(cosmic::theme::Text::Color(muted_color()))
            .into(),
    );
    rows
}

/// The forwardings a form must not collide with: all but the one it edits.
fn form_others(editor: &Editor, form: &TunnelForm) -> Vec<Tunnel> {
    editor
        .tunnels
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != form.index)
        .map(|(_, t)| t.clone())
        .collect()
}

/// Adding or changing one forwarding, in place of the list. Its actions are
/// the dialog's footer, so they stay visible however long the form is.
fn tunnel_form_view<'a>(
    form: &'a TunnelForm,
    others: &[Tunnel],
) -> Vec<Element<'a, SessionsMessage>> {
    let input = |label: String,
                 placeholder: &'static str,
                 value: &str,
                 field: TunnelField|
     -> Element<'_, SessionsMessage> {
        widget::column::with_capacity(2)
            .push(widget::text::caption(label))
            .push(
                widget::text_input(placeholder, value.to_string())
                    .on_input(move |v| SessionsMessage::TunnelInput(field, v))
                    .on_submit(|_| SessionsMessage::TunnelApply)
                    .id(field.id())
                    .on_focus(SessionsMessage::InputFocus),
            )
            .spacing(4)
            .width(Length::Fill)
            .into()
    };
    let pair = |address: Element<'static, SessionsMessage>,
                port: Element<'static, SessionsMessage>| {
        widget::row::with_capacity(2)
            .push(address)
            .push(widget::container(port).width(Length::Fixed(120.0)))
            .spacing(12)
    };
    let mut kinds = widget::row::with_capacity(3).spacing(16);
    for kind in [Kind::Local, Kind::Remote, Kind::Dynamic] {
        kinds = kinds.push(access(
            widget::radio(
                widget::text::body(kind_label(kind)),
                kind,
                Some(form.kind),
                SessionsMessage::TunnelKind,
            ),
            Control::Click,
        ));
    }
    let mut rows: Vec<Element<'_, SessionsMessage>> = vec![
        widget::text::heading(if form.index.is_some() {
            fl!("tunnels-form-edit")
        } else {
            fl!("tunnels-form-add")
        })
        .into(),
        widget::column::with_capacity(2)
            .push(widget::text::caption(fl!("tunnels-form-kind")))
            .push(kinds)
            .spacing(6)
            .into(),
        widget::text::body(match form.kind {
            Kind::Local => fl!("tunnel-explain-local"),
            Kind::Remote => fl!("tunnel-explain-remote"),
            Kind::Dynamic => fl!("tunnel-explain-dynamic"),
        })
        .into(),
        form_section(listen_label(form.kind)),
        pair(
            input(
                fl!("tunnels-form-address"),
                "127.0.0.1",
                &form.bind_address,
                TunnelField::BindAddress,
            ),
            input(
                fl!("editor-port"),
                "",
                &form.bind_port,
                TunnelField::BindPort,
            ),
        )
        .into(),
    ];
    // Notes on the listener sit under it and follow what is typed.
    let exposed = Tunnel {
        kind: form.kind,
        bind_address: form.bind_address.trim().to_string(),
        bind_port: 1,
        target: None,
    };
    let open = tunnels::listen_address_ok(exposed.bind_address.as_str()) && !exposed.is_loopback();
    let muted_note = |text: String| -> Element<'static, SessionsMessage> {
        widget::text::caption(text)
            .class(cosmic::theme::Text::Color(muted_color()))
            .into()
    };
    // One note per situation: never two saying the same thing.
    rows.push(match (form.kind, open) {
        (Kind::Dynamic, true) => warning_line(fl!("tunnels-socks-exposed")),
        (_, true) => warning_line(fl!("tunnels-exposed-warning")),
        // The server's GatewayPorts may widen what is asked for: the
        // requested address is all that can be stated.
        (Kind::Remote, false) => muted_note(fl!(
            "tunnels-remote-requested",
            address = exposed.bind_address.clone()
        )),
        (Kind::Dynamic, false) => muted_note(fl!("tunnels-socks-no-auth")),
        (Kind::Local, false) => muted_note(fl!("tunnels-loopback-local")),
    });
    if form.kind == Kind::Remote && open {
        rows.push(muted_note(fl!("tunnels-gateway-ports")));
    }
    if form.kind != Kind::Dynamic {
        rows.push(form_section(target_label(form.kind)));
        rows.push(
            pair(
                input(
                    fl!("tunnels-form-host"),
                    "localhost",
                    &form.host,
                    TunnelField::Host,
                ),
                input(fl!("editor-port"), "", &form.port, TunnelField::Port),
            )
            .into(),
        );
    }
    // Checked as it is typed; the apply button stays off while invalid.
    // Empty ports are not reported yet: they are still being filled in.
    let filled = !form.bind_port.trim().is_empty()
        && (form.kind == Kind::Dynamic || !form.port.trim().is_empty());
    match form.tunnel(others) {
        Ok(tunnel) => rows.push(
            widget::column::with_capacity(2)
                .push(
                    widget::text::caption(fl!("tunnels-form-saved-as"))
                        .class(cosmic::theme::Text::Color(muted_color())),
                )
                .push(widget::text::monotext(tunnel.spec()))
                .spacing(2)
                .into(),
        ),
        Err((_, error)) if filled || form.error.is_some() => rows.push(
            widget::text::body(error)
                .class(cosmic::theme::Text::Color(crate::design::error_text()))
                .into(),
        ),
        Err(_) => {}
    }
    rows
}

const HISTORY_PAGE: usize = 100;

/// Filters of the connection history and what they leave.
struct ConnectionList {
    text: String,
    outcome: Option<String>,
    /// Results present in the history.
    outcomes: Vec<String>,
    /// Indexes into the catalog's history.
    shown: Vec<usize>,
    limit: usize,
}

impl Default for ConnectionList {
    fn default() -> Self {
        Self {
            text: String::new(),
            outcome: None,
            outcomes: Vec::new(),
            shown: Vec::new(),
            limit: HISTORY_PAGE,
        }
    }
}

impl ConnectionList {
    fn filtering(&self) -> bool {
        !self.text.is_empty() || self.outcome.is_some()
    }

    fn refresh(&mut self, entries: &[HistoryEntry]) {
        self.outcomes = ["closed", "lost", "failed", "cancelled", "killed"]
            .into_iter()
            .filter(|o| entries.iter().any(|e| e.outcome == *o))
            .map(str::to_string)
            .collect();
        if self
            .outcome
            .as_ref()
            .is_some_and(|o| !self.outcomes.contains(o))
        {
            self.outcome = None;
        }
        self.apply(entries);
    }

    /// The target holds the user, host and port.
    fn apply(&mut self, entries: &[HistoryEntry]) {
        let needle = self.text.trim().to_lowercase();
        let contains = |text: &str| text.to_lowercase().contains(&needle);
        self.limit = HISTORY_PAGE;
        self.shown = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                self.outcome.as_ref().is_none_or(|o| e.outcome == *o)
                    && (needle.is_empty() || contains(&e.session_name) || contains(&e.target))
            })
            .map(|(i, _)| i)
            .collect();
    }
}

fn outcome_style(outcome: &str) -> (String, cosmic::iced::Color) {
    match outcome {
        "closed" => (fl!("history-closed"), muted_color()),
        "failed" => (fl!("history-failed"), crate::design::error_text()),
        "lost" => (fl!("history-lost"), crate::design::warning_text()),
        "cancelled" => (fl!("history-cancelled"), muted_color()),
        "killed" => (fl!("history-killed"), crate::design::warning_text()),
        other => (other.to_string(), muted_color()),
    }
}

/// `6 s`, `15 min`, `1 h 05 min`.
fn duration(seconds: i64) -> String {
    match seconds {
        ..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        _ => format!("{} h {:02} min", seconds / 3600, seconds / 60 % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_secret_is_only_shown_to_the_editor_that_asked() {
        let mut panel = panel();
        let _ = panel.start_editor(Some("s1".into()), false, None);
        let editor = |panel: &mut SessionsPanel| match &mut panel.mode {
            Mode::Editing(editor) => editor.as_ref().clone(),
            _ => unreachable!(),
        };
        let answer = |id: &str| SessionsMessage::SecretRead(id.into(), Ok(Some("hunter2".into())));
        // Nobody asked.
        let _ = panel.update(answer("s1"));
        assert!(matches!(
            editor(&mut panel).stored_secret,
            StoredSecret::Hidden
        ));
        if let Mode::Editing(editor) = &mut panel.mode {
            editor.has_secret = true;
        }
        let _ = panel.update(SessionsMessage::ShowSecret(true));
        let _ = panel.update(answer("another"));
        assert!(matches!(
            editor(&mut panel).stored_secret,
            StoredSecret::Asking
        ));
        let _ = panel.update(answer("s1"));
        let shown = editor(&mut panel);
        assert!(matches!(shown.stored_secret, StoredSecret::Shown(_)));
        assert!(!format!("{shown:?}").contains("hunter2"));
        assert!(!shown.dirty, "looking changes nothing");
        // Leaving the page hides it.
        let _ = panel.update(SessionsMessage::EditorPage(Page::Connection));
        assert!(matches!(
            editor(&mut panel).stored_secret,
            StoredSecret::Hidden
        ));
    }

    #[test]
    fn the_key_picker_starts_where_the_key_in_use_is() {
        let mut panel = panel();
        let _ = panel.start_editor(Some("s1".into()), false, None);
        let Mode::Editing(editor) = &mut panel.mode else {
            unreachable!()
        };
        let mut first = |own: &str, inherited: Value| {
            editor.identity_file = own.into();
            editor.inherited.identity_file = inherited;
            editor.key_folders("/home/u".as_ref()).remove(0)
        };
        let inherited = Value::Known("~/OCI/server.key, /srv/b".into());
        assert_eq!(first("", Value::Unset), PathBuf::from("/home/u/.ssh"));
        assert_eq!(first("", Value::Unknown), PathBuf::from("/home/u/.ssh"));
        assert_eq!(first("", inherited.clone()), PathBuf::from("/home/u/OCI"));
        assert_eq!(first("/srv/keys/a", inherited), PathBuf::from("/srv/keys"));
        assert_eq!(first("a.key", Value::Unset), PathBuf::from("/home/u/.ssh"));
    }

    #[test]
    fn a_new_session_starts_with_password_only_and_saved_ones_keep_theirs() {
        let mut panel = panel();
        let auth = |panel: &SessionsPanel| match &panel.mode {
            Mode::Editing(editor) => AuthMethod::ALL[editor.auth],
            _ => unreachable!(),
        };
        let _ = panel.start_editor(None, false, None);
        assert_eq!(auth(&panel), AuthMethod::Password);
        for session in &mut panel.catalog.sessions {
            session.protocol = Protocol::Ssh(SshTarget {
                host: "h".into(),
                ..SshTarget::default()
            });
        }
        let _ = panel.start_editor(Some("s1".into()), false, None);
        assert_eq!(auth(&panel), AuthMethod::Auto);
    }

    #[test]
    fn a_cancelled_backup_forgets_its_passphrase() {
        let mut panel = panel();
        let _ = panel.update(SessionsMessage::AskExport);
        let phrase = |p: &str| SessionsMessage::Export(ExportMessage::Passphrase(p.into()));
        let _ = panel.update(phrase("frase longa"));
        let _ = panel.update(SessionsMessage::PickFile(Purpose::Export));
        assert!(panel.export.is_some() && !panel.is_busy());
        let _ = panel.update(SessionsMessage::Picked(Purpose::Export, Vec::new()));
        assert!(panel.export.is_none() && !panel.exporting);
    }

    #[test]
    fn a_background_write_leaves_the_open_editor_alone() {
        let mut panel = panel();
        let _ = panel.start_editor(Some("s1".into()), false, None);
        let _ = panel.update(SessionsMessage::Mutated(Ok(())));
        assert!(matches!(panel.mode, Mode::Editing(_)));
        // Nor does the answer to an earlier editor close this one.
        let _ = panel.update(SessionsMessage::Saved(Ok(())));
        assert!(matches!(panel.mode, Mode::Editing(_)));
        if let Mode::Editing(editor) = &mut panel.mode {
            editor.saving = true;
        }
        let _ = panel.update(SessionsMessage::Saved(Ok(())));
        assert!(matches!(panel.mode, Mode::Browse));
    }

    #[test]
    fn connection_history_filters_by_result_and_address() {
        let entry = |name: &str, target: &str, outcome: &str| HistoryEntry {
            session_id: None,
            session_name: name.into(),
            target: target.into(),
            started_at: 0,
            duration_ms: 0,
            connected_ms: None,
            outcome: outcome.into(),
            exit_code: None,
            when: String::new(),
        };
        let entries = [
            entry("web-01", "deploy@10.0.0.1", "closed"),
            entry("web-02", "root@10.0.0.2", "failed"),
        ];
        let mut list = ConnectionList::default();
        list.refresh(&entries);
        assert_eq!(list.outcomes, ["closed", "failed"]);
        assert_eq!(list.shown, [0, 1]);
        list.text = " ROOT@ ".into();
        list.apply(&entries);
        assert_eq!(list.shown, [1]);
        list.outcome = Some("closed".into());
        list.apply(&entries);
        assert!(list.shown.is_empty());
        // A result that is gone does not keep the list empty.
        list.text.clear();
        list.refresh(&entries[1..]);
        assert_eq!(list.shown, [0]);
        assert_eq!(duration(65), "1 min");
        assert_eq!(duration(3_900), "1 h 05 min");
    }

    #[test]
    fn a_deleted_production_session_stays_production() {
        let mut panel = panel();
        assert!(panel.is_production("s1") && !panel.is_production("s2"));
        let _ = panel.update(SessionsMessage::Loaded(Ok(Catalog::default())));
        assert!(panel.is_production("s1") && !panel.is_production("s2"));
    }

    #[test]
    fn deleting_waits_for_the_keyring_or_a_second_confirmation() {
        let mut panel = panel();
        let _ = panel.update(SessionsMessage::AskDelete(Target::Session("s1".into())));
        let _ = panel.update(SessionsMessage::SecretKept("locked".into()));
        assert!(matches!(
            &panel.mode,
            Mode::Deleting { secret_error: Some(e), .. } if e == "locked"
        ));
    }

    fn panel() -> SessionsPanel {
        let session = |id: &str, folder: Option<&str>| Session {
            id: id.into(),
            folder_id: folder.map(Into::into),
            name: id.into(),
            description: String::new(),
            favorite: false,
            command: String::new(),
            working_directory: String::new(),
            tags: Vec::new(),
            last_opened_at: None,
            protocol: Protocol::Local,
            credential: false,
            tunnels: String::new(),
        };
        let mut panel = SessionsPanel::new();
        panel.catalog = Catalog {
            folders: vec![
                crate::sessions::Folder {
                    id: "a".into(),
                    parent_id: None,
                    name: "Production".into(),
                },
                crate::sessions::Folder {
                    id: "b".into(),
                    parent_id: Some("a".into()),
                    name: "Databases".into(),
                },
            ],
            sessions: vec![session("s1", Some("a")), session("s2", None)],
            ..Catalog::default()
        };
        panel.loaded = true;
        panel.refresh();
        panel
    }

    fn cursor(panel: &SessionsPanel) -> (bool, &str) {
        let c = panel.cursor.as_ref().expect("a highlighted row");
        (c.folder, c.id.as_str())
    }

    #[test]
    fn arrows_walk_visible_rows_and_fold_folders() {
        let mut p = panel();
        let _ = p.update(SessionsMessage::Nav(Nav::Down));
        assert_eq!(cursor(&p), (true, "a"));
        // Right expands, then enters the folder.
        let _ = p.update(SessionsMessage::Nav(Nav::Right));
        assert!(p.expanded.contains("a"));
        assert_eq!(cursor(&p), (true, "a"));
        let _ = p.update(SessionsMessage::Nav(Nav::Right));
        assert_eq!(cursor(&p), (true, "b"));
        // Left on a collapsed folder goes to its parent, then collapses it.
        let _ = p.update(SessionsMessage::Nav(Nav::Left));
        assert_eq!(cursor(&p), (true, "a"));
        let _ = p.update(SessionsMessage::Nav(Nav::Left));
        assert!(!p.expanded.contains("a"));
        // Only visible rows: s1 is hidden inside the collapsed folder.
        let _ = p.update(SessionsMessage::Nav(Nav::End));
        assert_eq!(cursor(&p), (false, "s2"));
        assert_eq!(p.selected.as_deref(), Some("s2"));
        let _ = p.update(SessionsMessage::Nav(Nav::Up));
        assert_eq!(cursor(&p), (true, "a"));
        // Enter on a folder toggles it instead of opening anything.
        let (_, requests) = p.update(SessionsMessage::Nav(Nav::Enter));
        assert!(requests.is_empty());
        assert!(p.expanded.contains("a"));
    }

    #[test]
    fn tree_keeps_keys_only_while_focused_and_browsing() {
        let mut p = panel();
        assert!(!p.tree_focused());
        let _ = p.update(SessionsMessage::Select(SECTION_ALL, "s2".into()));
        assert!(p.tree_focused());
        p.set_view(View::History);
        assert!(!p.tree_focused());
        p.set_view(View::Sessions);
        let _ = p.update(SessionsMessage::EditSession("s2".into()));
        assert!(!p.tree_focused(), "an open editor owns the keyboard");
        assert!(p.cancel_pending());
        p.blur_tree();
        assert!(!p.tree_focused());
    }

    fn files_of(session: &str) -> SftpView {
        let control = format!("/{session}");
        SftpView::new(
            session.into(),
            session.into(),
            SshTarget::default(),
            control.into(),
        )
    }

    #[test]
    fn sftp_target_does_not_switch_while_transfers_run() {
        let mut p = panel();
        let mut ssh = p.catalog.session("s2").cloned().expect("fixture session");
        ssh.id = "remote".into();
        ssh.protocol = Protocol::Ssh(SshTarget::default());
        p.catalog.sessions.push(ssh);
        let mut view = files_of("s1");
        view.queue_for_test();
        p.open_sftp(1, view, false);
        assert!(p.files_request(1, "remote").is_none());
        assert!(p.error.is_some());
        let other = p.files_request(2, "remote");
        assert!(matches!(other, Some(Request::OpenSftp { tab: 2, .. })));
    }

    #[test]
    fn each_tab_has_its_own_files() {
        let mut p = panel();
        let _ = p.set_front(Some(1), &[1]);
        p.open_sftp(1, files_of("s1"), false);
        assert!(p.sftp_visible());
        // Another tab of the same pane has none, then its own.
        let _ = p.set_front(Some(2), &[2]);
        assert!(!p.has_sftp());
        p.open_sftp(2, files_of("s2"), false);
        assert_eq!(p.sftp().unwrap().session_id, "s2");
        p.toggle_sftp();
        assert!(!p.sftp_visible());
        let _ = p.set_front(Some(1), &[1]);
        assert!(p.sftp_visible(), "hidden in the other tab only");
        assert_eq!(p.sftp().unwrap().session_id, "s1");
        // Messages reach their own view, whichever is on screen.
        let hide = files_message(
            &p,
            2,
            SftpMessage::ShowTab(super::super::sftp_view::FilesTab::Transfers),
        );
        let _ = p.update(hide);
        assert_eq!(p.sftp().unwrap().session_id, "s1");
        assert_eq!(p.close_files(1), Some(PathBuf::from("/s1")));
        assert!(!p.has_sftp());
        let _ = p.set_front(Some(2), &[2]);
        assert!(p.has_sftp() && !p.sftp_visible());
    }

    #[test]
    fn a_local_terminal_has_the_files_of_this_computer() {
        let mut p = panel();
        let _ = p.set_front(Some(1), &[1]);
        assert!(!p.files_open(1));
        let _ = p.open_local_files(1, Some("/srv".into()));
        assert!(p.files_open(1) && p.sftp_visible() && p.sftp().unwrap().is_local());
        assert_eq!(p.front_transfers(), None);
        // Nothing to disconnect when closed.
        let close = files_message(&p, 1, SftpMessage::Close);
        let (_, requests) = p.update(close);
        assert!(requests.is_empty() && !p.has_sftp());
        let _ = p.open_local_files(1, None);
        assert_eq!(p.close_files(1), None);
        assert!(!p.has_sftp());
    }

    #[test]
    fn files_stay_while_their_tab_is_on_screen_in_another_pane() {
        let mut p = panel();
        p.open_sftp(1, files_of("s1"), false);
        let _ = p.set_front(Some(1), &[1, 2]);
        let _ = p.set_front(Some(2), &[1, 2]);
        assert!(p.is_front(1) && p.sftp_visible());
        p.open_sftp(2, files_of("s2"), false);
        p.toggle_sftp();
        let _ = p.set_front(Some(2), &[1, 2]);
        let _ = p.set_front(Some(1), &[1, 2]);
        assert!(p.is_front(2), "the focused tab's are hidden");
        assert!(p.raise_focused());
        let _ = p.set_front(Some(1), &[1, 2]);
        assert!(p.is_front(1) && p.sftp_visible());
        // Its pane went to another tab.
        let _ = p.set_front(Some(3), &[3, 4]);
        assert!(!p.has_sftp());
    }

    fn files_message(p: &SessionsPanel, tab: u64, message: SftpMessage) -> SessionsMessage {
        SessionsMessage::Sftp(p.files[&tab].view.addressed()(message))
    }

    /// `panel()` plus an SSH session `t` with the given tunnels.
    fn with_tunnels(tunnels: &str) -> SessionsPanel {
        let mut p = panel();
        let mut s = p.catalog.session("s2").cloned().expect("fixture session");
        s.id = "t".into();
        s.name = "t".into();
        s.protocol = Protocol::Ssh(SshTarget {
            host: "h".into(),
            ..SshTarget::default()
        });
        s.tunnels = tunnels.into();
        p.catalog.sessions.push(s);
        p
    }

    #[test]
    fn tunnel_form_validates_and_rejects_same_side_ports() {
        let others = Tunnel::parse_list("L 127.0.0.1:8080:db:5432").unwrap();
        let mut form = TunnelForm::new(Kind::Local);
        assert_eq!(form.bind_port, "8080", "suggested port");
        form.port = "80".into();
        let error = form.tunnel(&others).unwrap_err();
        assert_eq!(error.0, TunnelField::BindPort, "same local port twice");
        form.bind_port = "9090".into();
        form.host = "-oProxyCommand=x".into();
        assert_eq!(form.tunnel(&others).unwrap_err().0, TunnelField::Host);
        form.host = "web".into();
        form.port = "0".into();
        assert_eq!(form.tunnel(&others).unwrap_err().0, TunnelField::Port);
        form.port = "80".into();
        form.bind_address = "not an ip".into();
        assert_eq!(
            form.tunnel(&others).unwrap_err().0,
            TunnelField::BindAddress
        );
        form.bind_address = "127.0.0.1".into();
        assert_eq!(
            form.tunnel(&others).unwrap().spec(),
            "L 127.0.0.1:9090:web:80"
        );
        // The same port on the server side does not collide with a local one.
        let mut remote = TunnelForm::new(Kind::Remote);
        remote.bind_port = "8080".into();
        remote.port = "3000".into();
        assert!(remote.tunnel(&others).is_ok());
    }

    #[test]
    fn editor_keeps_unreadable_tunnels_and_saves_canonical_ones() {
        let mut p = with_tunnels("L 8080:db:5432, D 1080");
        let _ = p.update(SessionsMessage::EditSession("t".into()));
        let Mode::Editing(editor) = &p.mode else {
            panic!("editor open")
        };
        assert_eq!(editor.tunnels.len(), 2);
        assert_eq!(
            tunnels::canonical(&editor.tunnels),
            "L 127.0.0.1:8080:db:5432, D 127.0.0.1:1080"
        );
        let mut p = with_tunnels("L 8080 db 5432");
        let _ = p.update(SessionsMessage::EditSession("t".into()));
        let Mode::Editing(editor) = &p.mode else {
            panic!("editor open")
        };
        assert!(editor.tunnels.is_empty());
        assert_eq!(editor.tunnels_legacy.as_deref(), Some("L 8080 db 5432"));
    }

    #[test]
    fn exposed_tunnels_ask_before_starting_and_start_once() {
        let mut p = with_tunnels("D 0.0.0.0:1080");
        let (_, requests) = p.update(SessionsMessage::StartTunnels("t".into()));
        assert!(requests.is_empty(), "nothing starts before the answer");
        assert!(matches!(p.mode, Mode::ConfirmTunnels(_)));
        let (_, requests) = p.update(SessionsMessage::ConfirmTunnels);
        assert_eq!(requests.len(), 1);
        assert_eq!(p.tunnel_status("t"), Some(&TunnelStatus::Starting));
        let (_, requests) = p.update(SessionsMessage::StartTunnels("t".into()));
        assert!(requests.is_empty(), "one process per group");
        let mut p = with_tunnels("D 1080");
        let (_, requests) = p.update(SessionsMessage::StartTunnels("t".into()));
        assert_eq!(requests.len(), 1, "loopback starts without asking");
        // The server decides where a remote forwarding really listens.
        let mut p = with_tunnels("R 127.0.0.1:9000:localhost:3000");
        let (_, requests) = p.update(SessionsMessage::StartTunnels("t".into()));
        assert!(requests.is_empty());
        assert!(matches!(p.mode, Mode::ConfirmTunnels(_)));
    }

    #[test]
    fn changing_a_running_group_asks_to_stop_it_first() {
        let mut p = with_tunnels("D 1080");
        let _ = p.set_tunnel_status("t".into(), Some(TunnelStatus::Running));
        let _ = p.update(SessionsMessage::EditSession("t".into()));
        let _ = p.update(SessionsMessage::TunnelRemove(0));
        let _ = p.update(SessionsMessage::Save);
        let Mode::Editing(editor) = &p.mode else {
            panic!("still editing")
        };
        assert!(
            editor.confirm_stop,
            "the running group is not changed silently"
        );
        let (_, requests) = p.update(SessionsMessage::StopAndSave);
        assert!(matches!(requests.as_slice(), [Request::StopTunnels(id)] if id == "t"));
        assert_eq!(p.tunnel_status("t"), Some(&TunnelStatus::Stopping));
    }

    #[test]
    fn cancelling_a_changed_editor_asks_first() {
        let mut p = panel();
        let _ = p.update(SessionsMessage::EditSession("s2".into()));
        let _ = p.update(SessionsMessage::Field(Field::Name, "renamed".into()));
        assert!(p.cancel_pending());
        assert!(p.is_busy(), "unsaved changes keep the editor open");
        let _ = p.update(SessionsMessage::DiscardChanges);
        assert!(!p.is_busy());
        assert_eq!(p.catalog.session("s2").map(|s| s.name.as_str()), Some("s2"));
    }
}
