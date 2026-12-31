// SPDX-License-Identifier: GPL-3.0-only

//! File browser, docked on the right of the window (or in the side panel when
//! the window is too narrow). Each tab has its own: of the server it is
//! connected to, or of this computer (see `local_files`), which has no
//! connection nor transfers.
//!
//! The app opens the control connection (see `connections::sftp`); this view
//! lists directories and runs file operations over it, each off the UI
//! thread. Transfers are separate `sftp` processes, at most
//! [`TransferSettings::parallel`] at a time, and can be cancelled.

use crate::{
    Message,
    connections::{
        background,
        sftp::{self, Entry},
        ssh::SshTarget,
    },
    fl, local_files, row_actions,
    tree_view::with_menu,
};
use cosmic::{
    Element, Task,
    iced::{
        Alignment, Length,
        widget::scrollable::{AbsoluteOffset, Direction, Scrollbar},
    },
    style, widget,
};
use std::path::PathBuf;

/// Transfer preferences, from the application's settings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferSettings {
    /// Chosen download folder; `None` for `~/Downloads`.
    pub dir: Option<PathBuf>,
    /// Transfers running at once.
    pub parallel: usize,
}

impl Default for TransferSettings {
    fn default() -> Self {
        Self {
            dir: None,
            parallel: 2,
        }
    }
}
const PATH_ID: &str = "sftp-path";
const FORM_ID: &str = "sftp-form";

/// Everything in a table row but the name: the other columns, the icon and
/// the gaps between them.
const TABLE_FIXED: f32 = 640.0;

const TABLE_HEADER_ID: &str = "sftp-table-header";
const TABLE_ROWS_ID: &str = "sftp-table-rows";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TablePart {
    Header,
    Rows,
}

#[derive(Clone, Debug)]
pub enum SftpMessage {
    /// A text field took focus (the terminal must release the keyboard).
    InputFocus,
    Listed(u64, Result<(String, Vec<Entry>), String>),
    PathInput(String),
    PathSubmit,
    Up,
    Refresh,
    ShowHidden(bool),
    Enter(String),
    /// Click on a file: selects it; a second click downloads it.
    Select(String),
    /// Show the path as an editable field instead of the breadcrumb.
    EditPath,
    /// Breadcrumb segment: go to this absolute path.
    Go(String),
    Download(String),
    /// Download, choosing the local folder first.
    DownloadTo(String),
    Upload,
    /// Opens a local file in the desktop's program for it.
    Open(String),
    Opened(Result<(), String>),
    CopyPath(String),
    /// Go to the folder the tab's shell is in.
    TerminalFolder,
    StartRename(String),
    StartMkdir,
    StartChmod(String),
    AskDelete(String),
    Input(String),
    Confirm,
    CancelMode,
    OpDone(Result<(), String>),
    TransferDone(u64, Result<Option<PathBuf>, String>),
    /// A partial upload was removed from the server, or could not be.
    CleanedUp(u64, Result<(), String>),
    /// Starts a transfer that failed or was cancelled again.
    Retry(u64),
    /// Opens the connection again after it was lost.
    Reconnect,
    /// For a certain view: other tabs have theirs, and another connection's
    /// may have taken its place.
    For(u64, Box<SftpMessage>),
    CancelTransfer(u64),
    ClearTransfers,
    /// Hide the browser; the connection and transfers keep running.
    Hide,
    /// Bottom panel: fill the central area, or go back.
    ToggleMaximize,
    Sort(SortColumn),
    FilterInput(String),
    ShowTab(FilesTab),
    /// The bottom panel's other tool; handled by the application.
    ShowBroadcast,
    Close,
    /// One part of the table moved sideways; the other follows.
    TableScrolled(TablePart, f32, f32),
    Surface(cosmic::surface::Action<SftpMessage>),
    /// The context menu of a row, asked for with the keyboard.
    Actions(Option<widget::Id>, Vec<(String, SftpMessage)>),
}

impl SftpMessage {
    /// The message itself, whichever view it is for.
    pub fn inner(&self) -> &Self {
        match self {
            Self::For(_, message) => message.inner(),
            message => message,
        }
    }

    /// Pointer actions in the browser: the keyboard leaves the terminal, so
    /// typing afterwards can never reach a shell by surprise.
    pub fn takes_focus(&self) -> bool {
        matches!(
            self.inner(),
            Self::Select(_)
                | Self::Enter(_)
                | Self::Go(_)
                | Self::Up
                | Self::Refresh
                | Self::ShowHidden(_)
                | Self::EditPath
                // Their field gets the focus without a click.
                | Self::StartRename(_)
                | Self::StartMkdir
                | Self::StartChmod(_)
        )
    }
}

/// What the view asks the app to do.
pub enum SftpRequest {
    /// Pick local files to upload.
    PickUpload,
    /// Pick the local folder for a download.
    PickDownloadDir,
    /// Show the folder the tab's shell is in.
    TerminalFolder,
    Hide,
    ToggleMaximize,
    Reconnect,
    Close,
}

/// Whose files are shown.
enum Place {
    Server {
        target: SshTarget,
        /// Socket of the control connection.
        control: PathBuf,
    },
    ThisComputer,
}

/// A change to the files, wherever they are.
enum Operation {
    Rename { from: String, to: String },
    Mkdir(String),
    Chmod { mode: String, path: String },
    Delete { path: String, is_dir: bool },
}

impl Operation {
    /// As `sftp` commands.
    fn commands(&self) -> String {
        match self {
            // `-l`: the server refuses to replace a file.
            Self::Rename { from, to } => {
                format!("rename -l {} {}\n", sftp::quote(from), sftp::quote(to))
            }
            Self::Mkdir(path) => format!("mkdir {}\n", sftp::quote(path)),
            Self::Chmod { mode, path } => format!("chmod {mode} {}\n", sftp::quote(path)),
            Self::Delete { path, is_dir } => format!(
                "{} {}\n",
                if *is_dir { "rmdir" } else { "rm" },
                sftp::quote(path)
            ),
        }
    }

    async fn run_here(self) -> Result<(), String> {
        let name = match &self {
            Self::Rename { to, .. } => to.rsplit('/').next().unwrap_or_default().to_string(),
            _ => String::new(),
        };
        let result = match self {
            Self::Rename { from, to } => local_files::rename(from, to).await,
            Self::Mkdir(path) => local_files::mkdir(path).await,
            Self::Chmod { mode, path } => local_files::chmod(mode, path).await,
            Self::Delete { path, .. } => local_files::delete(path).await,
        };
        result.map(|_| ()).map_err(|e| local_error(e, &name))
    }
}

fn local_error(error: local_files::Error, name: &str) -> String {
    match error {
        local_files::Error::Taken => fl!("sftp-name-exists", name = name),
        local_files::Error::Command(text) => text,
    }
}

#[derive(Clone, Debug)]
/// Forms keep the directory they were opened in: navigating meanwhile never
/// retargets them.
enum Mode {
    Browse,
    Rename {
        dir: String,
        name: String,
        input: String,
    },
    Mkdir {
        dir: String,
        input: String,
    },
    Chmod {
        dir: String,
        name: String,
        input: String,
    },
    Delete {
        dir: String,
        name: String,
        is_dir: bool,
    },
    /// Disconnect asked while transfers are queued or running.
    Disconnect,
}

/// A download whose local folder is being chosen: what was clicked, not what
/// has that name when the picker closes.
struct PendingDownload {
    name: String,
    remote: String,
    size: u64,
}

#[derive(Clone, Debug, PartialEq)]
enum TransferState {
    Queued,
    Running(u32),
    Done,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug)]
struct TransferRow {
    id: u64,
    label: String,
    upload: bool,
    local: PathBuf,
    remote: String,
    /// File being written, next to its destination: the local one of a
    /// download, the remote one of an upload.
    part: String,
    total: u64,
    progress: f32,
    state: TransferState,
    cancel_requested: bool,
    /// The remote temporary file may still be there.
    residue: bool,
}

/// Table column of the file manager.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SortColumn {
    Name,
    Size,
    Modified,
    Permissions,
    Owner,
    Group,
}

/// Tabs of the bottom file manager.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FilesTab {
    #[default]
    Files,
    Transfers,
}

pub struct SftpView {
    /// Tells this view's answers from those of the one it replaced.
    epoch: u64,
    /// Latest listing asked for; earlier ones are ignored.
    listing: u64,
    /// Sort column and direction (ascending when true). Folders stay first.
    sort: (SortColumn, bool),
    /// How far the table is scrolled: sideways and down.
    table_x: f32,
    table_y: f32,
    /// Narrows the current directory's listing; never sent to the server.
    filter: String,
    tab: FilesTab,
    pub session_id: String,
    pub name: String,
    /// Fixed when the browser opens: operations always go to this server,
    /// whatever terminal tab is active.
    production: bool,
    selected: Option<String>,
    last_click: Option<(String, std::time::Instant)>,
    editing_path: bool,
    /// File waiting for the user to choose where to download it.
    pending_download: Option<PendingDownload>,
    settings: TransferSettings,
    elsewhere: usize,
    /// Remote folder an open file picker is uploading to.
    pending_upload: Option<String>,
    /// Disconnecting: waits for partial files to be removed.
    closing: bool,
    /// Folder that was shown before reconnecting.
    resume: Option<String>,
    /// Shown with the next listing.
    notice: Option<String>,
    /// Folder the local terminal was last seen in.
    terminal_dir: Option<String>,
    /// Partial uploads being removed.
    cleanups: usize,
    place: Place,
    ready: bool,
    error: Option<String>,
    cwd: String,
    path_input: String,
    entries: Vec<Entry>,
    show_hidden: bool,
    busy: bool,
    mode: Mode,
    transfers: Vec<TransferRow>,
    next_transfer: u64,
}

fn to_app(epoch: u64, message: SftpMessage) -> Message {
    Message::Sessions(super::panel::SessionsMessage::Sftp(SftpMessage::For(
        epoch,
        Box::new(message),
    )))
}

/// `~/Downloads` if it exists, else the home directory.
fn download_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/tmp".into());
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

fn size_label(size: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Why the connection could not be made: the known causes explained, and
/// OpenSSH's conclusion.
fn connection_error(message: &str) -> String {
    let summary = crate::connections::tunnels::summary(message);
    if summary == fl!("tunnel-error-unknown") {
        return message.to_string();
    }
    match message.lines().last() {
        Some(last) => format!("{summary}\n{last}"),
        None => summary,
    }
}

/// What to tell about a transfer that failed.
fn transfer_error(error: String, upload: bool) -> String {
    if sftp::connection_lost(&error) {
        fl!("sftp-dropped")
    } else if upload && error.contains("rename") && error.contains("Failure") {
        fl!("sftp-destination-taken")
    } else {
        error
    }
}

impl SftpView {
    pub fn new(session_id: String, name: String, target: SshTarget, control: PathBuf) -> Self {
        Self::of(session_id, name, Place::Server { target, control })
    }

    /// The files of this computer, starting in `dir` or, if it is gone, in
    /// the home folder. [`Self::connected`] lists it.
    pub fn local(dir: Option<PathBuf>) -> Self {
        let mut view = Self::of(
            String::new(),
            fl!("files-this-computer"),
            Place::ThisComputer,
        );
        view.resume = dir.and_then(|dir| dir.into_os_string().into_string().ok());
        view.terminal_dir.clone_from(&view.resume);
        view
    }

    fn of(session_id: String, name: String, place: Place) -> Self {
        static EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            epoch: EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            listing: 0,
            sort: (SortColumn::Name, true),
            table_x: 0.0,
            table_y: 0.0,
            filter: String::new(),
            tab: FilesTab::Files,
            session_id,
            name,
            production: false,
            selected: None,
            last_click: None,
            editing_path: false,
            pending_download: None,
            settings: TransferSettings::default(),
            elsewhere: 0,
            pending_upload: None,
            closing: false,
            resume: None,
            notice: None,
            terminal_dir: None,
            cleanups: 0,
            place,
            ready: false,
            error: None,
            cwd: String::new(),
            path_input: String::new(),
            entries: Vec::new(),
            show_hidden: false,
            busy: false,
            mode: Mode::Browse,
            transfers: Vec::new(),
            next_transfer: 1,
        }
    }

    /// Arguments of an `sftp` run; `None` without a server.
    fn args(&self) -> Option<Vec<String>> {
        match &self.place {
            Place::Server { target, control } => Some(sftp::batch_args(target, control)),
            Place::ThisComputer => None,
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self.place, Place::ThisComputer)
    }

    /// Where the server is, to be read.
    fn address(&self) -> Option<String> {
        self.target().map(SshTarget::display)
    }

    /// The control connection is up: list the remote home directory.
    pub fn connected(&mut self) -> Task<cosmic::Action<Message>> {
        self.ready = true;
        self.error = None;
        let resume = self.resume.clone();
        self.list(resume)
    }

    pub fn failed(&mut self, message: String) {
        self.error = Some(if self.ready {
            fl!("sftp-connection-lost")
        } else if message.is_empty() {
            fl!("sftp-connection-closed")
        } else {
            connection_error(&message)
        });
        self.ready = false;
        self.busy = false;
        // Nothing goes on by itself over a later connection.
        for row in &mut self.transfers {
            if row.state == TransferState::Queued {
                row.state = TransferState::Failed(fl!("sftp-not-started"));
            }
        }
    }

    /// Shows a problem in the browser; the next listing clears it.
    pub fn report(&mut self, error: String) {
        self.error = Some(error);
    }

    /// The browser this one replaces: ids go on, and what did not finish on
    /// the same server can be tried again.
    pub fn replace(&mut self, old: Self) {
        self.next_transfer = old.next_transfer;
        if old.session_id != self.session_id || old.target() != self.target() {
            return;
        }
        // The same folder again: an upload must not end up somewhere else
        // just because the connection was made anew.
        self.resume = Some(old.cwd).filter(|cwd| !cwd.is_empty()).or(old.resume);
        self.transfers = old.transfers;
        for row in &mut self.transfers {
            if matches!(row.state, TransferState::Queued | TransferState::Running(_)) {
                // Its end will not be told: the old view is gone.
                row.residue = row.upload && row.state != TransferState::Queued;
                row.state = if row.cancel_requested {
                    TransferState::Cancelled
                } else {
                    TransferState::Failed(fl!("sftp-dropped"))
                };
            }
        }
    }

    /// Socket of the connection this view uses.
    pub fn control(&self) -> Option<&std::path::Path> {
        match &self.place {
            Place::Server { control, .. } => Some(control),
            Place::ThisComputer => None,
        }
    }

    /// Goes to a folder, as when its breadcrumb is clicked.
    pub fn go(&mut self, path: String) -> Task<cosmic::Action<Message>> {
        self.editing_path = false;
        self.tab = FilesTab::Files;
        self.list(Some(path))
    }

    /// The terminal is in this folder; the files go along when it changes, not
    /// before: the user may be looking at others. A form that is open keeps
    /// the folder it was opened for, and a path being typed stays.
    pub fn follow(&mut self, path: &str) -> Task<cosmic::Action<Message>> {
        if !self.is_local() || self.terminal_dir.as_deref() == Some(path) {
            return Task::none();
        }
        self.terminal_dir = Some(path.to_string());
        self.list(Some(path.to_string()))
    }

    /// A typed path: from the folder shown unless absolute, `~` for home.
    fn typed_path(&self) -> Option<String> {
        let path = self.path_input.trim();
        if !self.is_local() {
            return Some(path.to_string());
        }
        let home = || std::env::home_dir().map(|h| h.to_string_lossy().into_owned());
        match path.strip_prefix('~') {
            Some("") => None,
            Some(rest) if rest.starts_with('/') => home().map(|home| home + rest),
            _ if path.is_empty() || path.starts_with('/') => Some(path.to_string()),
            _ => Some(sftp::join(&self.cwd, path)),
        }
    }

    fn list(&mut self, path: Option<String>) -> Task<cosmic::Action<Message>> {
        let args = self.args();
        if args.is_some() && path.as_deref().is_some_and(|p| !sftp::is_line(p)) {
            self.error = Some(fl!("sftp-invalid-name"));
            return Task::none();
        }
        self.busy = true;
        self.listing += 1;
        let (epoch, listing) = (self.epoch, self.listing);
        let Some(args) = args else {
            let work = local_files::list(path);
            return cosmic::task::future(async move {
                let result = work.await.map_err(|e| local_error(e, ""));
                to_app(epoch, SftpMessage::Listed(listing, result))
            });
        };
        let mut commands = String::new();
        if let Some(path) = path {
            commands.push_str(&format!("cd {}\n", sftp::quote(&path)));
        }
        commands.push_str("pwd\nls -la\n");
        let work = sftp::run(args, commands);
        cosmic::task::future(async move {
            let result = work.await.map(|out| {
                let cwd = out
                    .lines()
                    .find_map(|l| l.strip_prefix("Remote working directory: "))
                    .unwrap_or("/")
                    .to_string();
                (cwd, sftp::parse_listing(&out))
            });
            to_app(epoch, SftpMessage::Listed(listing, result))
        })
    }

    fn operation(&mut self, operation: Operation) -> Task<cosmic::Action<Message>> {
        self.busy = true;
        let epoch = self.epoch;
        let Some(args) = self.args() else {
            return cosmic::task::future(async move {
                to_app(epoch, SftpMessage::OpDone(operation.run_here().await))
            });
        };
        let work = sftp::run(args, operation.commands());
        cosmic::task::future(
            async move { to_app(epoch, SftpMessage::OpDone(work.await.map(|_| ()))) },
        )
    }

    fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// Remote name for an upload that does not overwrite an existing entry.
    /// Also skips names that queued or running uploads will create.
    fn free_remote_name(&self, name: &str) -> String {
        let taken = |candidate: &str| {
            self.entry(candidate).is_some()
                || self.transfers.iter().any(|t| {
                    t.upload
                        && matches!(t.state, TransferState::Queued | TransferState::Running(_))
                        && t.remote == sftp::join(&self.cwd, candidate)
                })
        };
        if !taken(name) {
            return name.to_string();
        }
        (2..)
            .map(|n| format!("{name} ({n})"))
            .find(|candidate| !taken(candidate))
            .unwrap_or_else(|| name.to_string())
    }

    pub fn upload(&mut self, paths: &[PathBuf]) -> Task<cosmic::Action<Message>> {
        for path in paths {
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            if path.to_str().is_none_or(|p| !sftp::is_line(p)) {
                self.error = Some(fl!(
                    "sftp-unusable-name",
                    name = name.escape_debug().to_string()
                ));
                continue;
            }
            let remote = sftp::join(&self.cwd, &self.free_remote_name(&name));
            let total = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            // The name it gets there: "a.log (2)" if "a.log" exists.
            let name = remote.rsplit('/').next().unwrap_or(&name).to_string();
            self.queue(name, true, path.clone(), remote, total);
        }
        self.pump()
    }

    fn queue(&mut self, label: String, upload: bool, local: PathBuf, remote: String, total: u64) {
        self.transfers.push(TransferRow {
            id: self.next_transfer,
            label,
            upload,
            local,
            remote,
            part: String::new(),
            total,
            progress: 0.0,
            state: TransferState::Queued,
            cancel_requested: false,
            residue: false,
        });
        self.next_transfer += 1;
    }

    /// Queues a transfer that ended early once more, as the user asked, with
    /// its destination checked again. The finished file still never replaces
    /// another one.
    fn retry(&mut self, id: u64) -> Task<cosmic::Action<Message>> {
        let Some(row) = self.transfers.iter().find(|t| t.id == id) else {
            return Task::none();
        };
        if !self.ready
            || !matches!(
                row.state,
                TransferState::Failed(_) | TransferState::Cancelled
            )
        {
            return Task::none();
        }
        let (upload, local, mut remote) = (row.upload, row.local.clone(), row.remote.clone());
        // Here the listing tells whether the name is still free.
        if upload && sftp::parent(&remote) == self.cwd {
            let name = remote.rsplit('/').next().unwrap_or_default();
            remote = sftp::join(&self.cwd, &self.free_remote_name(name));
        }
        let place = if upload {
            local
                .is_file()
                .then(|| local.clone())
                .ok_or(fl!("sftp-source-missing"))
        } else {
            let dir = local.parent().filter(|dir| dir.is_dir());
            dir.map(|dir| {
                let name = remote.rsplit('/').next().unwrap_or_default();
                sftp::free_local_path(dir, name, |p| {
                    self.transfers.iter().any(|t| {
                        !t.upload
                            && matches!(t.state, TransferState::Queued | TransferState::Running(_))
                            && t.local == p
                    })
                })
            })
            .ok_or(fl!(
                "sftp-download-dir-missing",
                path = local.parent().unwrap_or(&local).display().to_string()
            ))
        };
        let Some(row) = self.transfers.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        match place {
            Ok(local) => {
                if upload {
                    row.total = std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0);
                    row.label = remote.rsplit('/').next().unwrap_or_default().to_string();
                    row.remote = remote;
                } else if let Some(name) = local.file_name() {
                    row.label = name.to_string_lossy().into_owned();
                }
                row.local = local;
                row.progress = 0.0;
                row.cancel_requested = false;
                row.residue = false;
                row.state = TransferState::Queued;
            }
            Err(error) => row.state = TransferState::Failed(error),
        }
        self.pump()
    }

    /// Starts queued transfers up to the concurrency limit.
    pub fn pump(&mut self) -> Task<cosmic::Action<Message>> {
        if !self.ready {
            return Task::none();
        }
        let Some(args) = self.args() else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        let epoch = self.epoch;
        let mut running = self.elsewhere + self.running_transfers();
        for row in &mut self.transfers {
            if running >= self.settings.parallel {
                break;
            }
            if row.state != TransferState::Queued {
                continue;
            }
            let (command, download) = if row.upload {
                row.part = sftp::join(&sftp::parent(&row.remote), &sftp::part_name());
                let local = row.local.to_string_lossy();
                (sftp::upload_commands(&local, &row.part, &row.remote), None)
            } else {
                let part = row.local.with_file_name(sftp::part_name());
                row.part = part.to_string_lossy().into_owned();
                (
                    format!(
                        "get {} {}\n",
                        sftp::quote(&row.remote),
                        sftp::quote(&row.part)
                    ),
                    Some(sftp::Download {
                        part,
                        dest: row.local.clone(),
                    }),
                )
            };
            match sftp::start_transfer(args.clone(), command, download) {
                Ok(transfer) => {
                    row.state = TransferState::Running(transfer.pid);
                    running += 1;
                    let id = row.id;
                    let done = transfer.done;
                    tasks.push(cosmic::task::future(async move {
                        let result = done
                            .await
                            .unwrap_or_else(|_| Err("transfer worker stopped".into()));
                        to_app(epoch, SftpMessage::TransferDone(id, result))
                    }));
                }
                Err(error) => row.state = TransferState::Failed(error.to_string()),
            }
        }
        Task::batch(tasks)
    }

    pub fn has_active_transfers(&self) -> bool {
        self.transfers
            .iter()
            .any(|t| matches!(t.state, TransferState::Running(_)))
    }

    #[cfg(test)]
    pub fn queue_for_test(&mut self) {
        self.queue("f".into(), false, "/tmp/f".into(), String::new(), 1);
    }

    /// Closes a rename, new folder, permissions or delete form; whether
    /// one was open.
    pub fn cancel_form(&mut self) -> bool {
        let open = !matches!(self.mode, Mode::Browse) || self.editing_path;
        self.mode = Mode::Browse;
        self.editing_path = false;
        open
    }

    /// Orders the listing once per change (not per frame): folders first,
    /// then the chosen column, names breaking ties.
    fn sort_entries(&mut self) {
        let (column, ascending) = self.sort;
        self.entries.sort_by(|a, b| {
            let by = match column {
                SortColumn::Name => std::cmp::Ordering::Equal,
                SortColumn::Size => a.size.cmp(&b.size),
                SortColumn::Modified => a.modified_key.cmp(&b.modified_key),
                SortColumn::Permissions => a.mode.cmp(&b.mode),
                SortColumn::Owner => a.owner.cmp(&b.owner),
                SortColumn::Group => a.group.cmp(&b.group),
            }
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            b.is_dir
                .cmp(&a.is_dir)
                .then(if ascending { by } else { by.reverse() })
        });
    }

    /// This computer has no transfers to show.
    pub fn show_tab(&mut self, tab: FilesTab) {
        self.tab = if self.is_local() {
            FilesTab::Files
        } else {
            tab
        };
    }

    pub fn set_production(&mut self, production: bool) {
        self.production = production;
    }

    /// Transfers queued or running, unless they are being cancelled with
    /// the view.
    pub fn pending_transfers(&self) -> usize {
        if self.closing {
            return 0;
        }
        self.transfers
            .iter()
            .filter(|t| matches!(t.state, TransferState::Queued | TransferState::Running(_)))
            .count()
    }

    /// The user picked the folder for the pending "download to" request.
    /// `None` when this browser did not ask for one.
    pub fn download_to(&mut self, dir: &std::path::Path) -> Option<Task<cosmic::Action<Message>>> {
        let pending = self.pending_download.take()?;
        Some(self.download_file(&pending.name, pending.remote, pending.size, dir))
    }

    /// Uploads what was picked, to the folder the picker was opened from.
    /// `None` when that folder is not shown any more: its listing is what
    /// keeps an upload from replacing a file.
    pub fn upload_picked(&mut self, paths: &[PathBuf]) -> Option<Task<cosmic::Action<Message>>> {
        let dir = self.pending_upload.take()?;
        if paths.is_empty() {
            return Some(Task::none());
        }
        (dir == self.cwd && self.ready).then(|| self.upload(paths))
    }

    pub fn forget_pick(&mut self) {
        self.pending_download = None;
        self.pending_upload = None;
    }

    pub fn target(&self) -> Option<&SshTarget> {
        match &self.place {
            Place::Server { target, .. } => Some(target),
            Place::ThisComputer => None,
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// What the view sends, told apart from what other tabs' views send.
    pub fn addressed(&self) -> impl Fn(SftpMessage) -> SftpMessage + use<> {
        let epoch = self.epoch;
        move |message| SftpMessage::For(epoch, Box::new(message))
    }

    /// A file picker is open for this view.
    pub fn picking(&self) -> bool {
        self.pending_download.is_some() || self.pending_upload.is_some()
    }

    /// Its tab is gone: stops everything. `false` while partial files are
    /// still being removed; [`SftpRequest::Close`] follows then.
    pub fn close(&mut self) -> bool {
        self.stop_all();
        self.closing = true;
        self.closed().is_some()
    }

    /// Back on screen: the widgets were showing another tab's table.
    pub fn restore_scroll(&self) -> Task<cosmic::Action<Message>> {
        let scroll = |id, y| {
            cosmic::iced::widget::operation::scroll_to(
                widget::Id::new(id),
                AbsoluteOffset {
                    x: Some(self.table_x),
                    y,
                },
            )
        };
        Task::batch([
            scroll(TABLE_HEADER_ID, None),
            scroll(TABLE_ROWS_ID, Some(self.table_y)),
        ])
    }

    /// Connected, or still trying to.
    pub fn is_alive(&self) -> bool {
        !self.closing && (self.ready || self.error.is_none())
    }

    pub fn set_settings(&mut self, settings: TransferSettings) {
        self.settings = settings;
    }

    pub fn running_transfers(&self) -> usize {
        self.transfers
            .iter()
            .filter(|t| matches!(t.state, TransferState::Running(_)))
            .count()
    }

    /// Transfers running in the other tabs: the limit is for all together.
    pub fn set_elsewhere(&mut self, running: usize) {
        self.elsewhere = running;
    }

    /// Downloads to the configured folder. A chosen folder that is gone is an
    /// error: the file must not end up somewhere else unnoticed.
    fn download_default(&mut self, name: &str) -> Task<cosmic::Action<Message>> {
        let dir = match &self.settings.dir {
            Some(dir) if !dir.is_dir() => {
                self.error = Some(fl!(
                    "sftp-download-dir-missing",
                    path = dir.display().to_string()
                ));
                return Task::none();
            }
            Some(dir) => dir.clone(),
            None => download_dir(),
        };
        self.download(name, &dir)
    }

    fn download(&mut self, name: &str, dir: &std::path::Path) -> Task<cosmic::Action<Message>> {
        let Some(size) = self.entry(name).map(|e| e.size) else {
            return Task::none();
        };
        let remote = sftp::join(&self.cwd, name);
        self.download_file(name, remote, size, dir)
    }

    fn download_file(
        &mut self,
        name: &str,
        remote: String,
        size: u64,
        dir: &std::path::Path,
    ) -> Task<cosmic::Action<Message>> {
        // Never overwrites: an existing local name, or one another download
        // will create, gets a numbered variant.
        let local = sftp::free_local_path(dir, name, |p| {
            self.transfers.iter().any(|t| {
                !t.upload
                    && matches!(t.state, TransferState::Queued | TransferState::Running(_))
                    && t.local == p
            })
        });
        if local.to_str().is_none_or(|p| !sftp::is_line(p)) || !sftp::is_line(&remote) {
            self.error = Some(fl!(
                "sftp-unusable-name",
                name = name.escape_debug().to_string()
            ));
            return Task::none();
        }
        // The label is the local name: two downloads of one file stay
        // distinguishable ("a.log", "a.log (2)").
        let label = local
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.to_string());
        self.queue(label, false, local, remote, size);
        self.pump()
    }

    /// Updates download progress from the size of the local file.
    pub fn tick(&mut self) {
        for row in &mut self.transfers {
            if matches!(row.state, TransferState::Running(_)) && !row.upload && row.total > 0 {
                let current = std::fs::metadata(&row.part).map(|m| m.len()).unwrap_or(0);
                row.progress = (current as f32 / row.total as f32).min(1.0);
            }
        }
    }

    /// Stops every running transfer (the view is closing).
    pub fn stop_all(&mut self) {
        for row in &mut self.transfers {
            match row.state {
                TransferState::Running(pid) => {
                    row.cancel_requested = true;
                    background::stop(pid);
                }
                TransferState::Queued => row.state = TransferState::Cancelled,
                _ => {}
            }
        }
    }

    /// The window is closing: nothing will run after this, so partial
    /// downloads are removed here.
    pub fn abort(&mut self) {
        self.stop_all();
        for row in &self.transfers {
            if !row.upload && matches!(row.state, TransferState::Running(_)) {
                let _ = std::fs::remove_file(&row.part);
            }
        }
    }

    /// Disconnecting and nothing left to stop or clean up.
    fn closed(&self) -> Option<SftpRequest> {
        (self.closing && self.cleanups == 0 && !self.has_active_transfers())
            .then_some(SftpRequest::Close)
    }

    pub fn update(
        &mut self,
        message: SftpMessage,
    ) -> (Task<cosmic::Action<Message>>, Option<SftpRequest>) {
        let task = match message {
            // Handled by the app (keyboard focus leaves the terminal).
            SftpMessage::InputFocus => Task::none(),
            SftpMessage::For(epoch, message) => {
                if epoch != self.epoch {
                    return (Task::none(), None);
                }
                return self.update(*message);
            }
            SftpMessage::Reconnect => return (Task::none(), Some(SftpRequest::Reconnect)),
            SftpMessage::Retry(id) => self.retry(id),
            SftpMessage::Listed(listing, result) => {
                if listing != self.listing {
                    return (Task::none(), None);
                }
                self.busy = false;
                match result {
                    Ok((cwd, entries)) => {
                        if cwd != self.cwd {
                            self.selected = None;
                            self.filter.clear();
                        }
                        // A path being typed is not replaced by a listing that
                        // finishes meanwhile.
                        if !self.editing_path {
                            self.path_input = cwd.clone();
                        }
                        self.cwd = cwd;
                        self.resume = None;
                        self.entries = entries;
                        self.sort_entries();
                        self.error = self.notice.take();
                    }
                    // Why the connection ended is told by `failed`.
                    Err(error) if !self.is_local() && sftp::connection_lost(&error) => {
                        self.error = Some(fl!("sftp-connection-lost"));
                    }
                    // The folder is gone: start over, telling why.
                    Err(error) if self.resume.take().is_some() => {
                        self.notice = Some(error);
                        return (self.list(None), None);
                    }
                    Err(error) => self.error = Some(error),
                }
                Task::none()
            }
            SftpMessage::PathInput(text) => {
                self.path_input = text;
                Task::none()
            }
            SftpMessage::PathSubmit => {
                self.editing_path = false;
                let path = self.typed_path();
                self.list(path)
            }
            SftpMessage::Up => {
                let parent = sftp::parent(&self.cwd);
                self.list(Some(parent))
            }
            SftpMessage::Refresh => {
                let cwd = self.cwd.clone();
                self.list(Some(cwd))
            }
            SftpMessage::ShowHidden(show) => {
                self.show_hidden = show;
                Task::none()
            }
            SftpMessage::Enter(name) => {
                let path = sftp::join(&self.cwd, &name);
                self.list(Some(path))
            }
            SftpMessage::Download(name) => self.download_default(&name),
            SftpMessage::DownloadTo(name) => {
                let Some(size) = self.entry(&name).map(|e| e.size) else {
                    return (Task::none(), None);
                };
                self.pending_download = Some(PendingDownload {
                    remote: sftp::join(&self.cwd, &name),
                    name,
                    size,
                });
                return (Task::none(), Some(SftpRequest::PickDownloadDir));
            }
            SftpMessage::Select(name) => {
                let now = std::time::Instant::now();
                let double = self.last_click.as_ref().is_some_and(|(last, at)| {
                    *last == name && now.duration_since(*at) < std::time::Duration::from_millis(400)
                });
                self.selected = Some(name.clone());
                if double {
                    self.last_click = None;
                    let task = if self.is_local() {
                        self.open(&name)
                    } else {
                        self.download_default(&name)
                    };
                    return (task, None);
                }
                self.last_click = Some((name, now));
                Task::none()
            }
            SftpMessage::EditPath => {
                self.editing_path = !self.editing_path;
                self.path_input = self.cwd.clone();
                if self.editing_path {
                    return (widget::text_input::focus(widget::Id::new(PATH_ID)), None);
                }
                Task::none()
            }
            SftpMessage::Hide => return (Task::none(), Some(SftpRequest::Hide)),
            SftpMessage::ShowBroadcast => Task::none(),
            SftpMessage::ToggleMaximize => {
                return (Task::none(), Some(SftpRequest::ToggleMaximize));
            }
            SftpMessage::Sort(column) => {
                self.sort = if self.sort.0 == column {
                    (column, !self.sort.1)
                } else {
                    (column, true)
                };
                self.sort_entries();
                Task::none()
            }
            SftpMessage::FilterInput(text) => {
                self.filter = text;
                Task::none()
            }
            SftpMessage::ShowTab(tab) => {
                self.show_tab(tab);
                Task::none()
            }
            SftpMessage::Go(path) => self.go(path),
            SftpMessage::Open(name) => self.open(&name),
            SftpMessage::Opened(result) => {
                if let Err(error) = result {
                    self.error = Some(error);
                }
                Task::none()
            }
            SftpMessage::CopyPath(name) => {
                cosmic::iced::clipboard::write(sftp::join(&self.cwd, &name))
            }
            SftpMessage::TerminalFolder => {
                return (Task::none(), Some(SftpRequest::TerminalFolder));
            }
            SftpMessage::Upload => {
                self.pending_upload = Some(self.cwd.clone());
                return (Task::none(), Some(SftpRequest::PickUpload));
            }
            SftpMessage::StartRename(name) => {
                self.selected = Some(name.clone());
                self.mode = Mode::Rename {
                    dir: self.cwd.clone(),
                    input: name.clone(),
                    name,
                };
                widget::text_input::focus(widget::Id::new(FORM_ID))
            }
            SftpMessage::StartMkdir => {
                self.mode = Mode::Mkdir {
                    dir: self.cwd.clone(),
                    input: String::new(),
                };
                widget::text_input::focus(widget::Id::new(FORM_ID))
            }
            SftpMessage::StartChmod(name) => {
                self.selected = Some(name.clone());
                self.mode = Mode::Chmod {
                    dir: self.cwd.clone(),
                    input: String::new(),
                    name,
                };
                widget::text_input::focus(widget::Id::new(FORM_ID))
            }
            SftpMessage::AskDelete(name) => {
                // Of a link to a folder, only the link goes.
                let is_dir = self
                    .entry(&name)
                    .is_some_and(|e| e.is_dir && !e.mode.starts_with('l'));
                self.selected = Some(name.clone());
                self.mode = Mode::Delete {
                    dir: self.cwd.clone(),
                    name,
                    is_dir,
                };
                Task::none()
            }
            SftpMessage::Input(text) => {
                match &mut self.mode {
                    Mode::Rename { input, .. }
                    | Mode::Mkdir { input, .. }
                    | Mode::Chmod { input, .. } => *input = text,
                    _ => {}
                }
                Task::none()
            }
            SftpMessage::Confirm => {
                let operation = match &self.mode {
                    Mode::Rename { dir, name, input } => {
                        let input = input.trim();
                        if input.is_empty() || input.contains('/') || !sftp::is_line(input) {
                            self.error = Some(fl!("sftp-invalid-name"));
                            return (Task::none(), None);
                        }
                        if input == name {
                            self.mode = Mode::Browse;
                            return (Task::none(), None);
                        }
                        // The listing may be old: the operation refuses too.
                        if *dir == self.cwd && self.entry(input).is_some() {
                            self.error = Some(fl!("sftp-name-exists", name = input));
                            return (Task::none(), None);
                        }
                        Operation::Rename {
                            from: sftp::join(dir, name),
                            to: sftp::join(dir, input),
                        }
                    }
                    Mode::Mkdir { dir, input } => {
                        let input = input.trim();
                        if input.is_empty() || input.contains('/') || !sftp::is_line(input) {
                            self.error = Some(fl!("sftp-invalid-name"));
                            return (Task::none(), None);
                        }
                        Operation::Mkdir(sftp::join(dir, input))
                    }
                    Mode::Chmod { dir, name, input } => {
                        let input = input.trim();
                        let valid = (3..=4).contains(&input.len())
                            && input.chars().all(|c| ('0'..='7').contains(&c));
                        if !valid {
                            self.error = Some(fl!("sftp-invalid-mode"));
                            return (Task::none(), None);
                        }
                        Operation::Chmod {
                            mode: input.to_string(),
                            path: sftp::join(dir, name),
                        }
                    }
                    Mode::Delete { dir, name, is_dir } => Operation::Delete {
                        path: sftp::join(dir, name),
                        is_dir: *is_dir,
                    },
                    Mode::Disconnect => {
                        self.mode = Mode::Browse;
                        self.stop_all();
                        self.closing = true;
                        return (Task::none(), self.closed());
                    }
                    Mode::Browse => return (Task::none(), None),
                };
                self.mode = Mode::Browse;
                self.operation(operation)
            }
            SftpMessage::CancelMode => {
                self.mode = Mode::Browse;
                Task::none()
            }
            SftpMessage::OpDone(result) => {
                self.busy = false;
                // Listing again clears the error: it is told after that.
                self.notice = result.err();
                let cwd = self.cwd.clone();
                self.list(Some(cwd))
            }
            SftpMessage::TransferDone(id, result) => {
                let mut refresh = false;
                let mut cleanup = None;
                if let Some(row) = self.transfers.iter_mut().find(|t| t.id == id) {
                    row.state = match result {
                        Ok(path) => {
                            row.progress = 1.0;
                            refresh = row.upload;
                            // Another file may have taken the name meanwhile.
                            if let Some(path) = path {
                                if let Some(name) = path.file_name() {
                                    row.label = name.to_string_lossy().into_owned();
                                }
                                row.local = path;
                            }
                            TransferState::Done
                        }
                        Err(_) if row.cancel_requested => TransferState::Cancelled,
                        Err(error) => TransferState::Failed(transfer_error(error, row.upload)),
                    };
                    if row.upload && row.state != TransferState::Done {
                        // Only the temporary file: the final name was never
                        // this transfer's unless it completed.
                        if self.ready {
                            cleanup = Some(format!("rm {}\n", sftp::quote(&row.part)));
                        } else {
                            row.residue = true;
                        }
                    }
                }
                let next = self.pump();
                if let Some((commands, args)) = cleanup.zip(self.args()) {
                    self.cleanups += 1;
                    let epoch = self.epoch;
                    let work = sftp::run(args, commands);
                    let done = cosmic::task::future(async move {
                        let result = work.await.map(|_| ());
                        to_app(epoch, SftpMessage::CleanedUp(id, result))
                    });
                    return (Task::batch([next, done]), None);
                }
                if self.closing {
                    return (next, self.closed());
                }
                if refresh {
                    let cwd = self.cwd.clone();
                    Task::batch([next, self.list(Some(cwd))])
                } else {
                    next
                }
            }
            SftpMessage::CleanedUp(id, result) => {
                self.cleanups = self.cleanups.saturating_sub(1);
                if let Err(error) = result
                    // It may have ended before creating the file.
                    && !error.contains("No such file")
                    && let Some(row) = self.transfers.iter_mut().find(|t| t.id == id)
                {
                    row.residue = true;
                }
                if self.closing {
                    return (Task::none(), self.closed());
                }
                if !self.ready {
                    return (Task::none(), None);
                }
                let cwd = self.cwd.clone();
                self.list(Some(cwd))
            }
            SftpMessage::CancelTransfer(id) => {
                if let Some(row) = self.transfers.iter_mut().find(|t| t.id == id) {
                    match row.state {
                        TransferState::Running(pid) => {
                            row.cancel_requested = true;
                            background::stop(pid);
                        }
                        TransferState::Queued => row.state = TransferState::Cancelled,
                        _ => {}
                    }
                }
                Task::none()
            }
            SftpMessage::ClearTransfers => {
                self.transfers.retain(|t| {
                    matches!(t.state, TransferState::Queued | TransferState::Running(_))
                });
                Task::none()
            }
            SftpMessage::Close => {
                // Disconnecting cancels transfers: ask first if there are any.
                // Asked again, it does not wait for the cleanup.
                if self.pending_transfers() > 0 && !self.closing {
                    self.mode = Mode::Disconnect;
                    return (Task::none(), None);
                }
                self.stop_all();
                return (Task::none(), Some(SftpRequest::Close));
            }
            SftpMessage::TableScrolled(part, x, y) => {
                if part == TablePart::Rows {
                    self.table_y = y;
                }
                // The part that followed reports the same place.
                if (self.table_x - x).abs() < 0.5 {
                    return (Task::none(), None);
                }
                self.table_x = x;
                let other = match part {
                    TablePart::Header => widget::Id::new(TABLE_ROWS_ID),
                    TablePart::Rows => widget::Id::new(TABLE_HEADER_ID),
                };
                cosmic::iced::widget::operation::scroll_to(
                    other,
                    AbsoluteOffset {
                        x: Some(x),
                        y: None,
                    },
                )
            }
            SftpMessage::Actions(row, actions) => {
                let epoch = self.epoch;
                row_actions(row, actions, move |m| to_app(epoch, m))
            }
            SftpMessage::Surface(action) => {
                let epoch = self.epoch;
                cosmic::task::message(cosmic::Action::Surface(
                    action.map(move |m| to_app(epoch, m)),
                ))
            }
        };
        (task, None)
    }

    fn open(&self, name: &str) -> Task<cosmic::Action<Message>> {
        let epoch = self.epoch;
        let work = local_files::open(sftp::join(&self.cwd, name));
        cosmic::task::future(async move {
            let result = work.await.map(|_| ()).map_err(|e| local_error(e, ""));
            to_app(epoch, SftpMessage::Opened(result))
        })
    }

    fn title(&self) -> String {
        if self.is_local() {
            fl!("files-local")
        } else {
            fl!("sftp-remote-files")
        }
    }

    fn place_icon(&self) -> &'static str {
        if self.is_local() {
            "system-computer-symbolic"
        } else {
            "network-server-symbolic"
        }
    }

    fn hide_tooltip(&self) -> String {
        if self.is_local() {
            fl!("files-hide")
        } else {
            fl!("sftp-hide")
        }
    }

    fn close_tooltip(&self) -> String {
        if self.is_local() {
            fl!("files-close")
        } else {
            fl!("sftp-disconnect-tooltip")
        }
    }

    /// Upload to a server; here, the way back to the shell's folder.
    fn upload_button<'a>(&self) -> Element<'a, SftpMessage> {
        if self.is_local() {
            icon_button(
                "utilities-terminal-symbolic",
                fl!("files-terminal-folder"),
                SftpMessage::TerminalFolder,
            )
        } else {
            icon_button(
                "document-send-symbolic",
                fl!("sftp-upload"),
                SftpMessage::Upload,
            )
        }
    }

    /// `width`: room the browser gets, to shorten long names in the middle
    /// (the extension stays visible).
    pub fn view<'a>(
        &'a self,
        window_id: Option<cosmic::iced::window::Id>,
        width: f32,
        docked: bool,
    ) -> Element<'a, SftpMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let muted = crate::design::secondary_text();
        let mut column = widget::column::with_capacity(8).spacing(spacing.space_xs);

        column = column.push(
            widget::text::caption_heading(self.title().to_uppercase())
                .class(cosmic::theme::Text::Color(muted)),
        );
        // Who the operations go to, always visible.
        let mut identity = widget::row::with_capacity(5)
            .push(
                crate::icon_cache::from_name(self.place_icon())
                    .size(16)
                    .icon()
                    .opacity(0.7),
            )
            .push(
                widget::container(
                    widget::text::heading(self.name.clone())
                        .wrapping(cosmic::iced::widget::text::Wrapping::None),
                )
                .clip(true),
            )
            .spacing(6)
            .align_y(Alignment::Center);
        if self.production {
            identity = identity.push(
                widget::container(
                    widget::text::caption_heading(fl!("sessions-production-badge")).size(10),
                )
                .padding([0, 5])
                .class(cosmic::theme::Container::custom(crate::design::badge_style)),
            );
        }
        identity = identity.push(widget::Space::new().width(Length::Fill).height(1));
        // Hiding only applies to the panel docked on the right.
        if docked {
            identity = identity.push(icon_button(
                "go-next-symbolic",
                self.hide_tooltip(),
                SftpMessage::Hide,
            ));
        }
        identity = identity.push(icon_button(
            "window-close-symbolic",
            self.close_tooltip(),
            SftpMessage::Close,
        ));
        // While connected, an error belongs to an operation (shown in the
        // banner), not to the connection.
        let (state, color) = match (self.ready, &self.error) {
            (true, _) => (fl!("status-connected"), crate::design::success_text()),
            (false, Some(_)) => (fl!("sftp-state-error"), crate::design::error_text()),
            (false, None) => (fl!("sftp-connecting"), crate::design::warning_text()),
        };
        column = column.push(identity);
        if let Some(address) = self.address() {
            column = column.push(
                widget::row::with_capacity(3)
                    .push(widget::text::caption(state).class(cosmic::theme::Text::Color(color)))
                    .push(widget::text::caption("·").class(cosmic::theme::Text::Color(muted)))
                    .push(widget::text::caption(address).class(cosmic::theme::Text::Color(muted)))
                    .spacing(6),
            );
        }
        if let Some(banner) = self.error_banner() {
            column = column.push(banner);
        }
        if !self.ready {
            return column.push(self.transfers_view()).into();
        }

        // Path: breadcrumb, or an editable field on request.
        let path: Element<'a, SftpMessage> = if self.editing_path {
            widget::text_input("", &self.path_input)
                .id(widget::Id::new(PATH_ID))
                .on_focus(SftpMessage::InputFocus)
                .on_input(SftpMessage::PathInput)
                .on_submit(|_| SftpMessage::PathSubmit)
                .into()
        } else {
            let mut crumbs = widget::row::with_capacity(8)
                .spacing(0)
                .align_y(Alignment::Center);
            let segments = breadcrumb(&self.cwd);
            // Deep paths keep the last levels; "…" goes to the one before.
            let skip = segments.len().saturating_sub(3);
            if skip > 0 {
                let (_, path) = &segments[skip - 1];
                crumbs = crumbs.push(crumb("…".into(), path.clone()));
            }
            for (i, (label, path)) in segments.iter().enumerate().skip(skip) {
                // The root crumb is already a "/".
                if i > 1 || (i == 1 && skip > 0) {
                    crumbs = crumbs
                        .push(widget::text::caption("/").class(cosmic::theme::Text::Color(muted)));
                }
                crumbs = crumbs.push(crumb(label.clone(), path.clone()));
            }
            widget::container(crumbs)
                .clip(true)
                .width(Length::Fill)
                .into()
        };
        column = column.push(
            widget::row::with_capacity(2)
                .push(widget::container(path).width(Length::Fill))
                .push(icon_button(
                    "edit-symbolic",
                    fl!("sftp-edit-path"),
                    SftpMessage::EditPath,
                ))
                .align_y(Alignment::Center),
        );
        column = column.push(
            widget::row::with_capacity(6)
                .push(icon_button(
                    "go-up-symbolic",
                    fl!("sftp-up"),
                    SftpMessage::Up,
                ))
                .push(icon_button(
                    "view-refresh-symbolic",
                    fl!("sftp-refresh"),
                    SftpMessage::Refresh,
                ))
                .push(icon_button(
                    "folder-new-symbolic",
                    fl!("sftp-mkdir"),
                    SftpMessage::StartMkdir,
                ))
                .push(self.upload_button())
                .push(widget::Space::new().width(Length::Fill).height(1))
                // No hidden-files icon in the system theme: the dotfile
                // glob reads as one, highlighted while on.
                .push(widget::tooltip(
                    widget::button::custom(widget::text::body(".*"))
                        .on_press(SftpMessage::ShowHidden(!self.show_hidden))
                        .class(crate::design::list_row(self.show_hidden))
                        .padding([4, 8]),
                    widget::text::caption(if self.show_hidden {
                        fl!("sftp-hide-hidden")
                    } else {
                        fl!("sftp-hidden")
                    }),
                    widget::tooltip::Position::Bottom,
                ))
                .align_y(Alignment::Center),
        );

        if let Some(form) = self.mode_view() {
            column = column.push(form);
        }

        column = column.push(
            widget::row::with_capacity(2)
                .push(
                    widget::text::caption(fl!("sftp-column-name"))
                        .class(cosmic::theme::Text::Color(muted))
                        .width(Length::Fill),
                )
                .push(
                    widget::text::caption(fl!("sftp-column-size"))
                        .class(cosmic::theme::Text::Color(muted)),
                )
                .padding([0, 18, 0, 32]),
        );
        let mut list = widget::column::with_capacity(self.entries.len() + 1).spacing(1);
        if self.busy {
            list = list.push(widget::text::caption(fl!("sessions-loading")));
        }
        let visible: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| self.show_hidden || !e.name.starts_with('.'))
            .collect();
        if visible.is_empty() && !self.busy {
            list = list.push(
                widget::text::caption(fl!("sftp-empty")).class(cosmic::theme::Text::Color(muted)),
            );
        }
        // Icon, size column, paddings and scrollbar take about 130 px.
        let fit = (((width - 130.0) / 8.8).floor() as usize).max(6);
        for entry in visible {
            list = list.push(self.entry_row(entry, fit, window_id));
        }
        column = column.push(widget::scrollable(list.padding([0, 10, 0, 0])).height(Length::Fill));
        column.push(self.transfers_view()).into()
    }

    /// The file manager below the terminal: tabs, server identity, a table
    /// which scrolls sideways if `width` cannot hold it, and a navigation bar.
    pub fn view_bottom<'a>(
        &'a self,
        window_id: Option<cosmic::iced::window::Id>,
        width: f32,
        maximized: bool,
    ) -> Element<'a, SftpMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let muted = crate::design::secondary_text();
        let pending = self.pending_transfers();

        let tab = |label: String, tab: FilesTab| -> Element<'a, SftpMessage> {
            let active = self.tab == tab;
            let text = widget::text::body(label);
            widget::button::custom(if active {
                text.font(cosmic::font::semibold())
            } else {
                text
            })
            .on_press(SftpMessage::ShowTab(tab))
            .class(crate::design::list_row(active))
            .padding([4, 10])
            .into()
        };
        // Narrow panels drop the address first, then the state text, then
        // shorten the tabs; the server name and PROD stay.
        let wide = width >= 900.0;
        let medium = width >= 640.0;
        let files_label = if medium {
            self.title()
        } else {
            fl!("files-title")
        };
        // Counts what is still running or queued, like the status bar.
        let transfers_label = match (medium, pending) {
            (true, 0) => fl!("sftp-transfers"),
            (true, n) => format!("{} ({n})", fl!("sftp-transfers")),
            (false, 0) => "⇅".to_string(),
            (false, n) => format!("⇅ {n}"),
        };
        // While connected, an error belongs to an operation (shown in the
        // banner), not to the connection.
        let (state, color) = match (self.ready, &self.error) {
            (true, _) => (fl!("status-connected"), crate::design::success_text()),
            (false, Some(_)) => (fl!("sftp-state-error"), crate::design::error_text()),
            (false, None) => (fl!("sftp-connecting"), crate::design::warning_text()),
        };
        // The server identity takes the remaining room and is clipped, so
        // the panel buttons always stay visible. PROD comes before the name:
        // clipping can only ever cut the end of the name.
        let mut identity = widget::row::with_capacity(6)
            .push(widget::Space::new().width(Length::Fill).height(1))
            .push(
                crate::icon_cache::from_name(self.place_icon())
                    .size(16)
                    .icon()
                    .opacity(0.7),
            )
            .spacing(8)
            .align_y(Alignment::Center);
        if self.production {
            identity = identity.push(
                widget::container(
                    widget::text::caption_heading(fl!("sessions-production-badge")).size(10),
                )
                .padding([0, 5])
                .class(cosmic::theme::Container::custom(crate::design::badge_style)),
            );
        }
        identity = identity.push(widget::text::heading(self.name.clone()));
        let address = self.address();
        let state_view: Element<'a, SftpMessage> = if medium {
            widget::text::caption(state.clone())
                .class(cosmic::theme::Text::Color(color))
                .into()
        } else {
            // A shape per state, not only a color.
            widget::text::caption(match (self.ready, &self.error) {
                (true, _) => "●",
                (false, Some(_)) => "✕",
                (false, None) => "○",
            })
            .class(cosmic::theme::Text::Color(color))
            .into()
        };
        if let Some(address) = address {
            identity = identity.push(widget::tooltip(
                state_view,
                widget::text::caption(format!("{state} · {address}")),
                widget::tooltip::Position::Top,
            ));
            if wide {
                identity = identity
                    .push(widget::text::caption(address).class(cosmic::theme::Text::Color(muted)));
            }
        }
        let broadcast: Element<'a, SftpMessage> = if medium {
            widget::button::custom(widget::text::body(fl!("broadcast-title")))
                .on_press(SftpMessage::ShowBroadcast)
                .class(crate::design::list_row(false))
                .padding([4, 10])
                .into()
        } else {
            icon_button(
                super::panel::View::Broadcast.icon(),
                fl!("broadcast-title"),
                SftpMessage::ShowBroadcast,
            )
        };
        let mut header = widget::row::with_capacity(7).push(tab(files_label, FilesTab::Files));
        if !self.is_local() {
            header = header.push(tab(transfers_label, FilesTab::Transfers));
        }
        let header = header
            .push(broadcast)
            .push(widget::container(identity).width(Length::Fill).clip(true))
            .push(icon_button(
                if maximized {
                    "view-restore-symbolic"
                } else {
                    "view-fullscreen-symbolic"
                },
                if maximized {
                    fl!("files-restore")
                } else {
                    fl!("files-maximize")
                },
                SftpMessage::ToggleMaximize,
            ))
            .push(icon_button(
                "go-down-symbolic",
                self.hide_tooltip(),
                SftpMessage::Hide,
            ))
            .push(icon_button(
                "window-close-symbolic",
                self.close_tooltip(),
                SftpMessage::Close,
            ))
            .spacing(8)
            .align_y(Alignment::Center);

        let mut column = widget::column::with_capacity(5)
            .push(header)
            .spacing(spacing.space_xxs);
        if let Some(banner) = self.error_banner() {
            column = column.push(banner);
        }
        if let Some(form) = self.mode_view() {
            column = column.push(form);
        }
        let body: Element<'a, SftpMessage> = match self.tab {
            FilesTab::Transfers => {
                if self.transfers.is_empty() {
                    widget::container(
                        widget::text::body(fl!("sftp-no-transfers"))
                            .class(cosmic::theme::Text::Color(muted)),
                    )
                    .center(Length::Fill)
                    .into()
                } else {
                    widget::scrollable(self.transfer_rows().padding([4, 12, 4, 4]))
                        .height(Length::Fill)
                        .into()
                }
            }
            // The banner tells what happened.
            FilesTab::Files if !self.ready && self.error.is_some() => widget::Space::new().into(),
            FilesTab::Files if !self.ready => widget::container(
                widget::text::body(fl!("sftp-connecting")).class(cosmic::theme::Text::Color(muted)),
            )
            .center(Length::Fill)
            .into(),
            FilesTab::Files => self.table(window_id, width),
        };
        column = column.push(body);
        if self.tab == FilesTab::Files && self.ready {
            column = column.push(self.navigation_bar(width));
        }
        column.height(Length::Fill).into()
    }

    /// Width of a table with every column in a panel `width` wide: a panel
    /// too narrow for a readable name scrolls sideways.
    fn table_width(width: f32) -> f32 {
        width.max(TABLE_FIXED + 190.0)
    }

    fn table<'a>(
        &'a self,
        window_id: Option<cosmic::iced::window::Id>,
        width: f32,
    ) -> Element<'a, SftpMessage> {
        let muted = crate::design::secondary_text();
        let table = Self::table_width(width);
        let fit = (((table - TABLE_FIXED) / 8.4).floor() as usize).max(8);

        let head = |label: String, column: SortColumn, w: Length, right: bool| {
            let arrow = match self.sort {
                (c, true) if c == column => " ↑",
                (c, false) if c == column => " ↓",
                _ => "",
            };
            let text = widget::text::caption_heading(format!("{}{arrow}", label.to_uppercase()))
                .class(cosmic::theme::Text::Color(muted));
            let text = if right {
                text.align_x(cosmic::iced::alignment::Horizontal::Right)
                    .width(Length::Fill)
            } else {
                text
            };
            Element::from(
                widget::button::custom(text)
                    .on_press(SftpMessage::Sort(column))
                    .class(style::Button::Text)
                    .padding([2, 0])
                    .width(w),
            )
        };
        let mut header = widget::row::with_capacity(6)
            .push(head(
                fl!("sftp-column-name"),
                SortColumn::Name,
                Length::Fill,
                false,
            ))
            .push(head(
                fl!("sftp-column-size"),
                SortColumn::Size,
                Length::Fixed(90.0),
                true,
            ));
        header = header
            .push(widget::Space::new().width(8).height(1))
            .push(head(
                fl!("sftp-column-modified"),
                SortColumn::Modified,
                Length::Fixed(114.0),
                false,
            ))
            .push(head(
                fl!("sftp-column-permissions"),
                SortColumn::Permissions,
                Length::Fixed(110.0),
                false,
            ))
            .push(head(
                fl!("sftp-column-owner"),
                SortColumn::Owner,
                Length::Fixed(100.0),
                false,
            ))
            .push(head(
                fl!("sftp-column-group"),
                SortColumn::Group,
                Length::Fixed(100.0),
                false,
            ));
        // Same widths and spacing as the rows, so headers sit over their values.
        let header = widget::container(
            header
                .spacing(8)
                .align_y(Alignment::Center)
                .padding([2, 20, 2, 32]),
        )
        .width(Length::Fixed(table))
        .class(cosmic::theme::Container::custom(
            crate::design::table_header_style,
        ));

        let needle = self.filter.trim().to_lowercase();
        let mut rows = widget::column::with_capacity(self.entries.len() + 2).spacing(0);
        if self.cwd != "/" {
            rows = rows.push(
                widget::button::custom(
                    widget::row::with_capacity(2)
                        .push(
                            crate::icon_cache::from_name("go-up-symbolic")
                                .size(16)
                                .icon()
                                .opacity(0.7),
                        )
                        .push(widget::text::body(".."))
                        .spacing(8)
                        .align_y(Alignment::Center),
                )
                .on_press(SftpMessage::Up)
                .class(crate::design::list_row(false))
                .padding([4, 8])
                .width(Length::Fill),
            );
        }
        if self.busy {
            rows = rows.push(
                widget::text::caption(fl!("sessions-loading"))
                    .class(cosmic::theme::Text::Color(muted)),
            );
        }
        let mut shown = 0;
        for entry in self.entries.iter().filter(|e| {
            (self.show_hidden || !e.name.starts_with('.'))
                && (needle.is_empty() || e.name.to_lowercase().contains(&needle))
        }) {
            let striped = shown % 2 == 1;
            shown += 1;
            rows = rows.push(self.table_row(entry, fit, striped, window_id));
        }
        if shown == 0 && !self.busy {
            rows = rows.push(
                widget::container(
                    widget::text::caption(if needle.is_empty() {
                        fl!("sftp-empty")
                    } else {
                        fl!("sftp-no-match")
                    })
                    .class(cosmic::theme::Text::Color(muted)),
                )
                .padding([8, 32]),
            );
        }
        widget::column::with_capacity(3)
            // The header stays while the rows scroll down, and follows them
            // sideways.
            .push(
                widget::scrollable(header)
                    .direction(Direction::Horizontal(Scrollbar::hidden()))
                    .id(widget::Id::new(TABLE_HEADER_ID))
                    .on_scroll(|view| {
                        let at = view.absolute_offset();
                        SftpMessage::TableScrolled(TablePart::Header, at.x, at.y)
                    })
                    .width(Length::Fill),
            )
            .push(widget::divider::horizontal::light())
            .push(
                widget::scrollable(
                    rows.width(Length::Fixed(table))
                        // Clear of the scroll bars.
                        .padding([0, 12, if table > width { 12 } else { 0 }, 0]),
                )
                .direction(Direction::Both {
                    vertical: Scrollbar::new().width(8).scroller_width(8),
                    horizontal: Scrollbar::new().width(8).scroller_width(8),
                })
                .id(widget::Id::new(TABLE_ROWS_ID))
                .on_scroll(|view| {
                    let at = view.absolute_offset();
                    SftpMessage::TableScrolled(TablePart::Rows, at.x, at.y)
                })
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .height(Length::Fill)
            .into()
    }

    fn table_row<'a>(
        &'a self,
        entry: &'a Entry,
        fit: usize,
        striped: bool,
        window_id: Option<cosmic::iced::window::Id>,
    ) -> Element<'a, SftpMessage> {
        let muted = crate::design::secondary_text();
        let selected = self.selected.as_deref() == Some(entry.name.as_str());
        let shown =
            crate::design::truncate_middle(&entry.name, fit).unwrap_or_else(|| entry.name.clone());
        let label = widget::text::body(shown).wrapping(cosmic::iced::widget::text::Wrapping::None);
        let cell = |text: String, w: f32| {
            widget::container(
                widget::text::body(text)
                    .class(cosmic::theme::Text::Color(muted))
                    .wrapping(cosmic::iced::widget::text::Wrapping::None),
            )
            .width(Length::Fixed(w))
            .clip(true)
        };
        let mut row = widget::row::with_capacity(8)
            .push(
                crate::icon_cache::from_name(if entry.is_dir {
                    "folder-symbolic"
                } else {
                    "text-x-generic-symbolic"
                })
                .size(16)
                .icon()
                .opacity(0.7),
            )
            .push(
                widget::container(if selected {
                    label.font(cosmic::font::semibold())
                } else {
                    label
                })
                .width(Length::Fill)
                .clip(true),
            )
            .push(
                widget::text::body(if entry.is_dir {
                    "—".to_string()
                } else {
                    size_label(entry.size)
                })
                .class(cosmic::theme::Text::Color(muted))
                .align_x(cosmic::iced::alignment::Horizontal::Right)
                .width(Length::Fixed(90.0)),
            )
            .spacing(8)
            .align_y(Alignment::Center);
        row = row
            .push(widget::Space::new().width(8).height(1))
            .push(cell(entry.modified.clone(), 114.0))
            .push(
                widget::container(
                    widget::text::monotext(entry.mode.clone())
                        .class(cosmic::theme::Text::Color(muted)),
                )
                .width(Length::Fixed(110.0))
                .clip(true),
            )
            .push(cell(entry.owner.clone(), 100.0))
            .push(cell(entry.group.clone(), 100.0));
        let press = if entry.is_dir {
            SftpMessage::Enter(entry.name.clone())
        } else {
            SftpMessage::Select(entry.name.clone())
        };
        let button = widget::tooltip(
            widget::button::custom(row)
                .on_press(press)
                .class(crate::design::table_row(selected, striped))
                .padding([4, 8])
                .width(Length::Fill),
            widget::text::caption(format!(
                "{}\n{}  {}  {}:{}",
                entry.name, entry.mode, entry.modified, entry.owner, entry.group
            )),
            widget::tooltip::Position::Bottom,
        );
        self.with_menu(button.into(), entry, window_id)
    }

    /// Navigation below the table, as in the Zash file manager.
    fn navigation_bar(&self, width: f32) -> Element<'_, SftpMessage> {
        let muted = crate::design::secondary_text();
        let filter_width = if width < 700.0 { 120.0 } else { 200.0 };
        let path: Element<'_, SftpMessage> = if self.editing_path {
            widget::text_input("", &self.path_input)
                .id(widget::Id::new(PATH_ID))
                .on_focus(SftpMessage::InputFocus)
                .on_input(SftpMessage::PathInput)
                .on_submit(|_| SftpMessage::PathSubmit)
                .width(Length::Fill)
                .into()
        } else {
            let mut crumbs = widget::row::with_capacity(12)
                .spacing(0)
                .align_y(Alignment::Center);
            let segments = breadcrumb(&self.cwd);
            // The deepest folders win: earlier ones collapse into "…",
            // which goes to the level before the first one shown.
            let mut room = width - 450.0 - filter_width;
            let mut first = segments.len().saturating_sub(1);
            while first > 0 {
                let cost = segments[first - 1].0.chars().count() as f32 * 7.5 + 22.0;
                if cost > room {
                    break;
                }
                room -= cost;
                first -= 1;
            }
            if first > 0 {
                crumbs = crumbs.push(crumb("…".into(), segments[first - 1].1.clone()));
            }
            for (i, (label, path)) in segments.iter().enumerate().skip(first) {
                if i > first || first > 0 {
                    crumbs = crumbs
                        .push(widget::text::caption("›").class(cosmic::theme::Text::Color(muted)));
                }
                crumbs = crumbs.push(crumb(label.clone(), path.clone()));
            }
            widget::tooltip(
                widget::container(crumbs).clip(true).width(Length::Fill),
                widget::text::caption(self.cwd.clone()),
                widget::tooltip::Position::Top,
            )
            .into()
        };
        let needle = self.filter.trim().to_lowercase();
        let count = self
            .entries
            .iter()
            .filter(|e| {
                (self.show_hidden || !e.name.starts_with('.'))
                    && (needle.is_empty() || e.name.to_lowercase().contains(&needle))
            })
            .count();
        widget::row::with_capacity(10)
            .push(icon_button(
                "view-refresh-symbolic",
                fl!("sftp-refresh"),
                SftpMessage::Refresh,
            ))
            .push(widget::tooltip(
                widget::button::custom(widget::text::body(".*"))
                    .on_press(SftpMessage::ShowHidden(!self.show_hidden))
                    .class(crate::design::list_row(self.show_hidden))
                    .padding([4, 8]),
                widget::text::caption(if self.show_hidden {
                    fl!("sftp-hide-hidden")
                } else {
                    fl!("sftp-hidden")
                }),
                widget::tooltip::Position::Top,
            ))
            .push(icon_button(
                "folder-new-symbolic",
                fl!("sftp-mkdir"),
                SftpMessage::StartMkdir,
            ))
            .push(self.upload_button())
            .push(path)
            .push(icon_button(
                "edit-symbolic",
                fl!("sftp-edit-path"),
                SftpMessage::EditPath,
            ))
            .push({
                let mut filter = widget::search_input(fl!("sftp-filter"), &self.filter)
                    .on_input(SftpMessage::FilterInput)
                    .on_focus(SftpMessage::InputFocus)
                    .width(Length::Fixed(filter_width));
                if !self.filter.is_empty() {
                    filter = filter.on_clear(SftpMessage::FilterInput(String::new()));
                }
                filter
            })
            .push(
                widget::text::caption(if needle.is_empty() {
                    fl!("sftp-items", count = count)
                } else {
                    let total = self
                        .entries
                        .iter()
                        .filter(|e| self.show_hidden || !e.name.starts_with('.'))
                        .count();
                    fl!("sftp-items-filtered", count = count, total = total)
                })
                .class(cosmic::theme::Text::Color(muted)),
            )
            .spacing(6)
            .padding([2, 4])
            .align_y(Alignment::Center)
            .into()
    }

    fn entry_row<'a>(
        &'a self,
        entry: &'a Entry,
        fit: usize,
        window_id: Option<cosmic::iced::window::Id>,
    ) -> Element<'a, SftpMessage> {
        let muted = crate::design::secondary_text();
        let name = entry.name.clone();
        let selected = self.selected.as_deref() == Some(entry.name.as_str());
        let shown =
            crate::design::truncate_middle(&entry.name, fit).unwrap_or_else(|| entry.name.clone());
        let label = widget::text::body(shown).wrapping(cosmic::iced::widget::text::Wrapping::None);
        let row = widget::row::with_capacity(3)
            .push(
                crate::icon_cache::from_name(if entry.is_dir {
                    "folder-symbolic"
                } else {
                    "text-x-generic-symbolic"
                })
                .size(16)
                .icon()
                .opacity(0.7),
            )
            .push(
                widget::container(if selected {
                    label.font(cosmic::font::semibold())
                } else {
                    label
                })
                .width(Length::Fill)
                .clip(true),
            )
            .push(
                widget::text::caption(if entry.is_dir {
                    String::new()
                } else {
                    size_label(entry.size)
                })
                .class(cosmic::theme::Text::Color(muted))
                .align_x(cosmic::iced::alignment::Horizontal::Right)
                .width(Length::Fixed(72.0)),
            )
            .spacing(8)
            .align_y(Alignment::Center);
        let press = if entry.is_dir {
            SftpMessage::Enter(name.clone())
        } else {
            SftpMessage::Select(name.clone())
        };
        let button = widget::tooltip(
            widget::button::custom(row)
                .on_press(press)
                .class(crate::design::list_row(selected))
                .padding([4, 8])
                .width(Length::Fill),
            widget::text::caption(format!(
                "{}\n{}  {}",
                entry.name, entry.mode, entry.modified
            )),
            widget::tooltip::Position::Bottom,
        );
        self.with_menu(button.into(), entry, window_id)
    }

    /// Context menu of a file row: transfers, changes, then deletion apart.
    fn with_menu<'a>(
        &'a self,
        button: Element<'a, SftpMessage>,
        entry: &'a Entry,
        window_id: Option<cosmic::iced::window::Id>,
    ) -> Element<'a, SftpMessage> {
        // Transfers first, then changes, then the destructive one apart.
        let name = entry.name.clone();
        let mut menu: Vec<Option<(&'static str, String, SftpMessage)>> = Vec::with_capacity(7);
        if self.is_local() {
            menu.push(Some((
                "folder-open-symbolic",
                fl!("files-open"),
                if entry.is_dir {
                    SftpMessage::Enter(name.clone())
                } else {
                    SftpMessage::Open(name.clone())
                },
            )));
            menu.push(Some((
                "edit-copy-symbolic",
                fl!("files-copy-path"),
                SftpMessage::CopyPath(name.clone()),
            )));
            menu.push(None);
        } else if !entry.is_dir {
            menu.push(Some((
                "folder-download-symbolic",
                fl!("sftp-download"),
                SftpMessage::Download(name.clone()),
            )));
            menu.push(Some((
                "document-save-as-symbolic",
                fl!("sftp-download-to"),
                SftpMessage::DownloadTo(name.clone()),
            )));
            menu.push(None);
        }
        menu.push(Some((
            "edit-symbolic",
            fl!("sftp-rename"),
            SftpMessage::StartRename(name.clone()),
        )));
        menu.push(Some((
            "dialog-password-symbolic",
            fl!("sftp-chmod"),
            SftpMessage::StartChmod(name.clone()),
        )));
        menu.push(None);
        menu.push(Some((
            "edit-delete-symbolic",
            fl!("sessions-delete"),
            SftpMessage::AskDelete(name),
        )));
        with_menu(
            button,
            false,
            menu,
            window_id,
            SftpMessage::Surface,
            SftpMessage::Actions,
        )
    }

    /// Rename, new folder, permissions or delete confirmation, as a card
    /// above the list.
    fn mode_view(&self) -> Option<Element<'_, SftpMessage>> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let form = |label: String, input: &str, ok: String| -> Element<'_, SftpMessage> {
            widget::column::with_capacity(3)
                .push(widget::text::caption(label))
                .push(
                    widget::text_input("", input.to_string())
                        .id(widget::Id::new(FORM_ID))
                        .on_focus(SftpMessage::InputFocus)
                        .on_input(SftpMessage::Input)
                        .on_submit(|_| SftpMessage::Confirm),
                )
                .push(
                    widget::row::with_capacity(3)
                        .push(widget::Space::new().width(Length::Fill).height(1))
                        .push(
                            widget::button::standard(fl!("cancel"))
                                .on_press(SftpMessage::CancelMode),
                        )
                        .push(widget::button::suggested(ok).on_press(SftpMessage::Confirm))
                        .spacing(spacing.space_xs),
                )
                .spacing(6)
                .into()
        };
        let body: Element<'_, SftpMessage> = match &self.mode {
            Mode::Browse => return None,
            Mode::Rename { name, input, .. } => form(
                fl!("sftp-rename-label", name = name.as_str()),
                input,
                fl!("sftp-rename"),
            ),
            Mode::Mkdir { input, .. } => form(fl!("sftp-mkdir-label"), input, fl!("sftp-mkdir")),
            Mode::Chmod { name, input, .. } => {
                let current = self.entry(name).map(|e| e.mode.clone()).unwrap_or_default();
                form(
                    fl!("sftp-chmod-label", name = name.as_str(), mode = current),
                    input,
                    fl!("sftp-chmod"),
                )
            }
            // Deletion is a modal dialog (see `delete_dialog`).
            Mode::Delete { .. } => return None,
            Mode::Disconnect => widget::column::with_capacity(2)
                .push(widget::text::body(fl!(
                    "sftp-disconnect-body",
                    count = self.pending_transfers()
                )))
                .push(
                    widget::row::with_capacity(3)
                        .push(widget::Space::new().width(Length::Fill).height(1))
                        .push(
                            widget::button::standard(fl!("cancel"))
                                .on_press(SftpMessage::CancelMode),
                        )
                        .push(
                            widget::button::destructive(fl!("sftp-disconnect"))
                                .on_press(SftpMessage::Confirm),
                        )
                        .spacing(spacing.space_xs),
                )
                .spacing(8)
                .into(),
        };
        Some(
            widget::container(body)
                .padding(10)
                .width(Length::Fill)
                .class(cosmic::theme::Container::Card)
                .into(),
        )
    }

    fn error_banner(&self) -> Option<Element<'_, SftpMessage>> {
        let error = self.error.as_ref()?;
        let mut row = widget::row::with_capacity(2)
            .push(widget::text::caption(error.clone()).width(Length::Fill))
            .spacing(8)
            .align_y(Alignment::Center);
        if !self.ready {
            row = row.push(
                widget::button::standard(fl!("sftp-reconnect")).on_press(SftpMessage::Reconnect),
            );
        }
        Some(
            widget::container(row)
                .padding([6, 8])
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(
                    crate::design::error_banner_style,
                ))
                .into(),
        )
    }

    /// Transfer queue rows: active and queued first.
    fn transfer_rows(&self) -> widget::Column<'_, SftpMessage, cosmic::Theme> {
        let muted = crate::design::secondary_text();
        // Active and queued first, newest first within each group.
        let mut ordered: Vec<&TransferRow> = self.transfers.iter().rev().collect();
        ordered
            .sort_by_key(|t| !matches!(t.state, TransferState::Queued | TransferState::Running(_)));
        let mut rows = widget::column::with_capacity(ordered.len()).spacing(8);
        for row in ordered {
            let (status, color, active) = match &row.state {
                TransferState::Queued => (fl!("sftp-queued"), muted, true),
                TransferState::Running(_) if row.cancel_requested => {
                    (fl!("sftp-cancelling"), muted, false)
                }
                TransferState::Running(_) if row.upload => (
                    fl!("sftp-uploading", size = size_label(row.total)),
                    muted,
                    true,
                ),
                TransferState::Running(_) => (
                    format!(
                        "{} / {} · {:.0}%",
                        size_label((row.progress * row.total as f32) as u64),
                        size_label(row.total),
                        row.progress * 100.0
                    ),
                    muted,
                    true,
                ),
                TransferState::Done => (fl!("sftp-done"), crate::design::success_text(), false),
                TransferState::Failed(error) => {
                    let error = if row.residue {
                        format!("{error} {}", fl!("sftp-residue"))
                    } else {
                        error.clone()
                    };
                    (error, crate::design::error_text(), false)
                }
                TransferState::Cancelled if row.residue => (
                    format!("{} {}", fl!("sftp-cancelled"), fl!("sftp-residue")),
                    crate::design::warning_text(),
                    false,
                ),
                TransferState::Cancelled => (fl!("sftp-cancelled"), muted, false),
            };
            let mut name = widget::row::with_capacity(3)
                .push(
                    crate::icon_cache::from_name(if row.upload {
                        "document-send-symbolic"
                    } else {
                        "folder-download-symbolic"
                    })
                    .size(14)
                    .icon()
                    .opacity(0.7),
                )
                .push(
                    widget::container(
                        widget::text::body(row.label.clone())
                            .wrapping(cosmic::iced::widget::text::Wrapping::None),
                    )
                    .width(Length::Fill)
                    .clip(true),
                )
                .spacing(6)
                .align_y(Alignment::Center);
            if active {
                name = name.push(icon_button(
                    "process-stop-symbolic",
                    fl!("sftp-cancel-transfer"),
                    SftpMessage::CancelTransfer(row.id),
                ));
            } else if self.ready
                && matches!(
                    row.state,
                    TransferState::Failed(_) | TransferState::Cancelled
                )
            {
                name = name.push(icon_button(
                    "view-refresh-symbolic",
                    fl!("sftp-retry"),
                    SftpMessage::Retry(row.id),
                ));
            }
            let mut item = widget::column::with_capacity(3)
                .push(name)
                .push(
                    widget::container(
                        widget::text::caption(status)
                            .class(cosmic::theme::Text::Color(color))
                            .wrapping(cosmic::iced::widget::text::Wrapping::None),
                    )
                    .padding([0, 0, 0, 20])
                    .clip(true),
                )
                .spacing(2);
            // Real progress only: downloads grow a local file; uploads report
            // nothing until they end.
            if matches!(row.state, TransferState::Running(_))
                && !row.upload
                && !row.cancel_requested
            {
                item = item.push(
                    widget::container(
                        widget::progress_bar::determinate_linear(row.progress).width(Length::Fill),
                    )
                    .padding([0, 0, 0, 20]),
                );
            }
            rows = rows.push(item);
        }
        rows
    }

    /// Whether a deletion waits for confirmation (a modal dialog).
    pub fn confirming_delete(&self) -> bool {
        matches!(self.mode, Mode::Delete { .. })
    }

    /// Deletion confirmation naming the server, its environment and the full
    /// path the operation will act on.
    pub fn delete_dialog(&self) -> Option<Element<'_, SftpMessage>> {
        let Mode::Delete { dir, name, is_dir } = &self.mode else {
            return None;
        };
        let path = sftp::join(dir, name);
        let mut server = widget::row::with_capacity(3)
            .push(widget::text::heading(self.name.clone()))
            .spacing(8)
            .align_y(Alignment::Center);
        if self.production {
            server = server.push(
                widget::container(
                    widget::text::caption_heading(fl!("sessions-production-badge")).size(10),
                )
                .padding([0, 5])
                .class(cosmic::theme::Container::custom(crate::design::badge_style)),
            );
        }
        if let Some(address) = self.address() {
            server = server.push(
                widget::text::caption(address)
                    .class(cosmic::theme::Text::Color(crate::design::secondary_text())),
            );
        }
        let (title, note) = match (self.is_local(), *is_dir) {
            (true, true) => (fl!("files-delete-dir-title"), fl!("files-delete-dir-note")),
            (true, false) => (
                fl!("files-delete-file-title"),
                fl!("files-delete-file-note"),
            ),
            (false, true) => (fl!("sftp-delete-dir-title"), fl!("sftp-delete-dir-note")),
            (false, false) => (fl!("sftp-delete-file-title"), fl!("sftp-delete-file-note")),
        };
        let control = widget::column::with_capacity(3)
            .push(server)
            .push(
                widget::container(widget::text::monotext(path))
                    .padding([6, 10])
                    .width(Length::Fill)
                    .class(cosmic::theme::Container::Card),
            )
            .push(widget::text::body(note))
            .spacing(10);
        Some(
            widget::dialog()
                .title(title)
                .control(control)
                .secondary_action(
                    widget::button::standard(fl!("cancel")).on_press(SftpMessage::CancelMode),
                )
                .primary_action(
                    widget::button::destructive(if *is_dir {
                        fl!("sftp-delete-dir-action")
                    } else {
                        fl!("sftp-delete-file-action")
                    })
                    .on_press(SftpMessage::Confirm),
                )
                .into(),
        )
    }

    /// Footer with the transfer queue; empty when there is none.
    fn transfers_view(&self) -> Element<'_, SftpMessage> {
        if self.transfers.is_empty() {
            return widget::Space::new().width(0).height(0).into();
        }
        let muted = crate::design::secondary_text();
        let pending = self.pending_transfers();
        // One clipped line: the title never runs into the clear button.
        let title = if pending > 0 {
            format!(
                "{} · {}",
                fl!("sftp-transfers").to_uppercase(),
                fl!("sftp-transfers-pending", count = pending)
            )
        } else {
            fl!("sftp-transfers").to_uppercase()
        };
        let mut header = widget::row::with_capacity(2)
            .push(
                widget::container(
                    widget::text::caption_heading(title)
                        .class(cosmic::theme::Text::Color(muted))
                        .wrapping(cosmic::iced::widget::text::Wrapping::None),
                )
                .width(Length::Fill)
                .clip(true),
            )
            .align_y(Alignment::Center);
        if self.transfers.len() > pending {
            header = header.push(icon_button(
                "edit-clear-symbolic",
                fl!("sftp-clear"),
                SftpMessage::ClearTransfers,
            ));
        }
        let rows = self.transfer_rows();
        widget::column::with_capacity(3)
            .push(widget::divider::horizontal::light())
            .push(header)
            .push(
                widget::container(widget::scrollable(rows.padding([0, 10, 0, 0])))
                    .max_height(160.0),
            )
            .spacing(6)
            .into()
    }
}

/// Clickable path segments: `/home/user` → `/`, `home`, `user`.
fn breadcrumb(cwd: &str) -> Vec<(String, String)> {
    let mut out = vec![("/".to_string(), "/".to_string())];
    let mut path = String::new();
    for part in cwd.split('/').filter(|p| !p.is_empty()) {
        path.push('/');
        path.push_str(part);
        out.push((part.to_string(), path.clone()));
    }
    out
}

fn crumb<'a>(label: String, path: String) -> Element<'a, SftpMessage> {
    widget::button::custom(widget::text::caption(label))
        .on_press(SftpMessage::Go(path))
        .class(style::Button::Text)
        .padding([2, 4])
        .into()
}

fn icon_button<'a>(
    icon: &'static str,
    tooltip: String,
    message: SftpMessage,
) -> Element<'a, SftpMessage> {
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

    #[test]
    fn sizes_are_human_readable() {
        assert_eq!(size_label(512), "512 B");
        assert_eq!(size_label(1536), "1.5 KiB");
        assert_eq!(size_label(3 * 1024 * 1024 * 1024), "3.0 GiB");
    }

    #[test]
    fn uploads_do_not_overwrite_existing_names() {
        let mut view = SftpView::new(
            "s".into(),
            "n".into(),
            SshTarget::default(),
            PathBuf::from("/x"),
        );
        view.entries = vec![
            Entry {
                name: "a.txt".into(),
                is_dir: false,
                size: 1,
                mode: String::new(),
                owner: String::new(),
                group: String::new(),
                modified: String::new(),
                modified_key: 0,
            },
            Entry {
                name: "a.txt (2)".into(),
                is_dir: false,
                size: 1,
                mode: String::new(),
                owner: String::new(),
                group: String::new(),
                modified: String::new(),
                modified_key: 0,
            },
        ];
        assert_eq!(view.free_remote_name("a.txt"), "a.txt (3)");
        assert_eq!(view.free_remote_name("b"), "b");
    }

    fn view() -> SftpView {
        SftpView::new(
            "s".into(),
            "web-01".into(),
            SshTarget::default(),
            "/x".into(),
        )
    }

    fn file(name: &str) -> Entry {
        Entry {
            name: name.into(),
            is_dir: false,
            size: 4,
            mode: String::new(),
            owner: String::new(),
            group: String::new(),
            modified: String::new(),
            modified_key: 0,
        }
    }

    #[test]
    fn local_files_need_no_connection_and_have_no_transfers() {
        let mut v = SftpView::local(Some("/srv".into()));
        assert!(v.is_local() && v.control().is_none() && v.target().is_none());
        let _ = v.connected();
        assert!(v.ready && v.busy);
        v.show_tab(FilesTab::Transfers);
        assert_eq!(v.tab, FilesTab::Files);
        assert!(v.close(), "nothing to wait for");
    }

    #[test]
    fn local_files_go_along_only_when_the_terminal_moves() {
        let mut v = SftpView::local(Some("/srv".into()));
        let _ = v.connected();
        let first = v.listing;
        // The user is elsewhere and the terminal only printed something.
        v.cwd = "/etc".into();
        let _ = v.follow("/srv");
        assert_eq!(v.listing, first);
        let _ = v.follow("/tmp");
        assert_eq!(v.listing, first + 1);
        let _ = v.follow("/tmp");
        assert_eq!(v.listing, first + 1);
    }

    #[test]
    fn typed_paths_start_from_the_folder_shown() {
        let mut v = SftpView::local(None);
        v.cwd = "/srv".into();
        let mut typed = |text: &str| {
            v.path_input = text.into();
            v.typed_path()
        };
        assert_eq!(typed("app").as_deref(), Some("/srv/app"));
        assert_eq!(typed(" /etc ").as_deref(), Some("/etc"));
        assert_eq!(typed("~"), None);
        assert!(typed("~/x").unwrap().ends_with("/x"));
        assert_eq!(typed("~x").as_deref(), Some("/srv/~x"));
    }

    #[test]
    fn of_a_link_to_a_folder_only_the_link_is_deleted() {
        let mut v = SftpView::local(None);
        let mut link = file("atalho");
        link.is_dir = true;
        link.mode = "lrwxrwxrwx".into();
        v.entries = vec![link];
        let _ = v.update(SftpMessage::AskDelete("atalho".into()));
        assert!(matches!(v.mode, Mode::Delete { is_dir: false, .. }));
    }

    #[test]
    fn picked_files_only_go_where_the_picker_was_opened() {
        let mut v = view();
        let files = [PathBuf::from("/tmp/f")];
        // This browser did not open one: it was another server's.
        assert!(v.upload_picked(&files).is_none());
        v.cwd = "/srv/a".into();
        v.ready = true;
        let _ = v.update(SftpMessage::Upload);
        v.cwd = "/srv/b".into();
        assert!(v.upload_picked(&files).is_none());
        assert!(v.transfers.is_empty());
        // A download keeps the file that was clicked.
        v.entries = vec![file("a.log")];
        let _ = v.update(SftpMessage::DownloadTo("a.log".into()));
        v.cwd = "/srv/c".into();
        let pending = v.pending_download.as_ref().unwrap();
        assert_eq!(pending.remote, "/srv/b/a.log");
    }

    #[test]
    fn nothing_goes_on_by_itself_after_the_connection_is_lost() {
        let mut v = view();
        v.ready = true;
        v.queue_for_test();
        v.queue_for_test();
        v.transfers[0].upload = true;
        v.transfers[0].state = TransferState::Running(u32::MAX);
        v.failed(String::new());
        assert!(matches!(v.transfers[1].state, TransferState::Failed(_)));
        let _ = v.update(SftpMessage::TransferDone(
            1,
            Err("Connection closed".into()),
        ));
        assert_eq!(
            v.transfers[0].state,
            TransferState::Failed(fl!("sftp-dropped"))
        );
        assert!(v.transfers[0].residue, "the server could not be asked");
        // The same server again: listed, but only started on request.
        v.cwd = "/srv/app".into();
        let mut again = view();
        again.replace(v);
        again.ready = true;
        let _ = again.pump();
        assert_eq!(again.pending_transfers(), 0);
        assert_eq!(again.transfers.len(), 2);
        assert_eq!(again.resume.as_deref(), Some("/srv/app"), "same folder");
        // Another server gets none of them, nor their ids.
        let mut other = view();
        other.session_id = "other".into();
        other.replace(again);
        assert!(other.transfers.is_empty());
        assert_eq!(other.next_transfer, 3);
    }

    #[test]
    fn answers_meant_for_the_previous_server_are_ignored() {
        let mut v = view();
        v.listing = 1;
        let listed = |epoch| {
            SftpMessage::For(
                epoch,
                Box::new(SftpMessage::Listed(
                    1,
                    Ok(("/other".into(), vec![file("x")])),
                )),
            )
        };
        let _ = v.update(listed(v.epoch + 1));
        assert!(v.entries.is_empty() && v.cwd.is_empty());
        let _ = v.update(listed(v.epoch));
        assert_eq!(v.cwd, "/other");
    }

    #[test]
    fn a_changed_host_key_is_explained_without_a_way_around_it() {
        let mut v = view();
        v.failed(
            "Add correct host key in /x to get rid of this message.\n\
             Host key for h has changed and you have requested strict checking.\n\
             Host key verification failed."
                .into(),
        );
        let error = v.error.unwrap();
        assert!(error.starts_with(&fl!("tunnel-error-host-key-changed")));
        assert!(!error.contains("get rid"), "{error}");
        assert!(error.ends_with("Host key verification failed."));
    }

    #[test]
    fn a_name_with_a_line_break_never_becomes_a_command() {
        let mut v = view();
        v.cwd = "/srv".into();
        let _ = v.upload(&["/tmp/a\n!touch pwned".into()]);
        assert!(v.transfers.is_empty() && v.error.is_some());
        let _ = v.update(SftpMessage::StartMkdir);
        let _ = v.update(SftpMessage::Input("a\n!id".into()));
        let _ = v.update(SftpMessage::Confirm);
        assert!(!v.busy, "no command was sent");
    }

    #[test]
    fn a_missing_download_folder_is_reported_not_replaced() {
        let mut v = view();
        v.entries = vec![file("a.log")];
        v.set_settings(TransferSettings {
            dir: Some("/nonexistent/termora".into()),
            parallel: 1,
        });
        let _ = v.update(SftpMessage::Download("a.log".into()));
        assert!(v.transfers.is_empty() && v.error.is_some());
    }

    #[test]
    fn disconnecting_waits_for_partial_files() {
        let mut v = view();
        v.queue_for_test();
        v.transfers[0].upload = true;
        v.transfers[0].state = TransferState::Running(u32::MAX);
        v.closing = true;
        v.ready = true;
        v.transfers[0].cancel_requested = true;
        let (_, request) = v.update(SftpMessage::TransferDone(1, Err("x".into())));
        assert!(request.is_none(), "the partial upload is still there");
        let (_, request) = v.update(SftpMessage::CleanedUp(1, Ok(())));
        assert!(matches!(request, Some(SftpRequest::Close)));
    }

    #[test]
    fn simultaneous_downloads_of_one_file_get_distinct_local_paths() {
        let dir = std::env::temp_dir().join(format!("termora-sftp-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.log"), b"keep").unwrap();
        let mut v = view();
        v.cwd = "/srv".into();
        v.entries = vec![file("a.log")];
        let reserve = |v: &mut SftpView| {
            let local =
                sftp::free_local_path(&dir, "a.log", |p| v.transfers.iter().any(|t| t.local == p));
            v.queue("a.log".into(), false, local, "/srv/a.log".into(), 4);
        };
        reserve(&mut v);
        reserve(&mut v);
        assert_eq!(
            v.transfers[0].local,
            dir.join("a.log (2)"),
            "existing file kept"
        );
        assert_eq!(
            v.transfers[1].local,
            dir.join("a.log (3)"),
            "no shared destination"
        );
        assert_eq!(std::fs::read(dir.join("a.log")).unwrap(), b"keep");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn forms_act_on_the_directory_they_were_opened_in() {
        let mut v = view();
        v.cwd = "/srv/app".into();
        v.entries = vec![file("a.conf"), file("b.conf")];
        let _ = v.update(SftpMessage::AskDelete("a.conf".into()));
        assert_eq!(
            v.selected.as_deref(),
            Some("a.conf"),
            "menu target is highlighted"
        );
        v.cwd = "/elsewhere".into();
        let Mode::Delete { dir, name, .. } = &v.mode else {
            panic!("delete confirmation expected");
        };
        assert_eq!(sftp::join(dir, name), "/srv/app/a.conf");
    }

    #[test]
    fn rename_never_replaces_an_existing_file() {
        let mut v = view();
        v.cwd = "/srv".into();
        v.entries = vec![file("a.conf"), file("b.conf")];
        let _ = v.update(SftpMessage::StartRename("a.conf".into()));
        let _ = v.update(SftpMessage::Input("b.conf".into()));
        let _ = v.update(SftpMessage::Confirm);
        assert!(matches!(v.mode, Mode::Rename { .. }), "form stays open");
        assert!(v.error.is_some());
        assert!(!v.busy, "no command was sent");
    }

    #[test]
    fn disconnecting_with_transfers_asks_first() {
        let mut v = view();
        v.queue_for_test();
        let (_, request) = v.update(SftpMessage::Close);
        assert!(request.is_none());
        assert!(matches!(v.mode, Mode::Disconnect));
        let _ = v.update(SftpMessage::CancelMode);
        assert_eq!(v.pending_transfers(), 1, "cancel keeps the transfer");
    }

    #[test]
    fn sorting_keeps_folders_first_and_toggles_direction() {
        let mut v = view();
        let mut big = file("big");
        big.size = 900;
        let mut dir = file("zdir");
        dir.is_dir = true;
        v.entries = vec![file("b"), big, dir, file("a")];
        let _ = v.update(SftpMessage::Sort(SortColumn::Size));
        let names: Vec<_> = v.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["zdir", "a", "b", "big"]);
        let _ = v.update(SftpMessage::Sort(SortColumn::Size));
        let names: Vec<_> = v.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            ["zdir", "big", "b", "a"],
            "descending, folders still first"
        );
    }

    #[test]
    fn a_narrow_table_keeps_every_column_and_scrolls() {
        assert_eq!(SftpView::table_width(480.0), TABLE_FIXED + 190.0);
        assert_eq!(SftpView::table_width(1100.0), 1100.0);
    }

    #[test]
    fn breadcrumb_segments_are_absolute_paths() {
        assert_eq!(breadcrumb("/"), [("/".to_string(), "/".to_string())]);
        let crumbs = breadcrumb("/home/leo/");
        let paths: Vec<_> = crumbs.iter().map(|(_, p)| p.as_str()).collect();
        assert_eq!(paths, ["/", "/home", "/home/leo"]);
    }

    #[test]
    fn queued_transfers_cancel_individually_and_clear_keeps_active_ones() {
        let mut v = view();
        for (n, label) in ["a", "b", "c"].iter().enumerate() {
            v.queue(
                label.to_string(),
                false,
                format!("/tmp/{label}").into(),
                String::new(),
                10,
            );
            assert_eq!(v.transfers[n].state, TransferState::Queued);
        }
        // A running one stands in for the process (none is started here).
        v.transfers[0].state = TransferState::Running(u32::MAX);
        assert_eq!(v.pending_transfers(), 3);
        let id = v.transfers[1].id;
        let _ = v.update(SftpMessage::CancelTransfer(id));
        assert_eq!(v.transfers[1].state, TransferState::Cancelled);
        assert_eq!(
            v.transfers[2].state,
            TransferState::Queued,
            "others untouched"
        );
        assert_eq!(v.pending_transfers(), 2);
        let _ = v.update(SftpMessage::ClearTransfers);
        let left: Vec<_> = v.transfers.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(left, ["a", "c"]);
    }

    #[test]
    fn escape_closes_forms_and_pointer_actions_take_the_keyboard() {
        let mut v = view();
        assert!(!v.cancel_form());
        v.mode = Mode::Mkdir {
            dir: "/".into(),
            input: "x".into(),
        };
        assert!(v.cancel_form());
        assert!(matches!(v.mode, Mode::Browse));
        assert!(SftpMessage::Select("f".into()).takes_focus());
        assert!(!SftpMessage::TransferDone(1, Ok(None)).takes_focus());
    }
}
