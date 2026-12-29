// SPDX-License-Identifier: GPL-3.0-only

//! SQLite persistence for the session catalog.
//!
//! All database work runs on one dedicated thread ([`Store`]); the UI only awaits
//! the replies. The free functions take a plain `Connection` so they can be
//! tested against in-memory databases.

use super::{
    Catalog, Folder, HistoryEntry, Protocol, Session, SessionDraft, Workspace,
    interchange::ImportPlan, parse_command,
};
use crate::connections::ssh::{AuthMethod, SshTarget};
use crate::connections::tunnels::{Tunnel, canonical};
use cosmic::iced::futures::channel::oneshot;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::{
    fmt,
    future::Future,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StoreError {
    /// The database could not be opened or migrated; nothing is persisted.
    Unavailable(String),
    /// The request violates a rule the user can fix.
    Invalid(String),
    Database(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(m) | Self::Invalid(m) | Self::Database(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::{Error, ErrorCode};
        match &error {
            Error::SqliteFailure(failure, _) if failure.code == ErrorCode::ConstraintViolation => {
                Self::Invalid("An item with this name already exists here".to_string())
            }
            _ => Self::Database(error.to_string()),
        }
    }
}

type Job = Box<dyn FnOnce(&mut Result<Connection, String>) + Send>;

/// Handle to the database thread. Cheap to clone.
#[derive(Clone)]
pub struct Store {
    jobs: mpsc::Sender<Job>,
}

impl Store {
    /// Starts the database thread. Opening and migrating happens there, so this
    /// returns immediately; failures surface as [`StoreError::Unavailable`].
    pub fn start(path: Option<PathBuf>) -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        let spawned = thread::Builder::new()
            .name("termora-sessions-db".into())
            .spawn(move || {
                let connect = || {
                    let connection = match &path {
                        Some(path) => open(path).map_err(|e| e.to_string()),
                        None => Err("no data directory: set XDG_DATA_HOME or HOME".to_string()),
                    };
                    if let Err(error) = &connection {
                        log::error!("session database unavailable: {error}");
                    }
                    connection
                };
                let mut connection = connect();
                let mut first = true;
                while let Ok(job) = queue.recv() {
                    // Tried again for each request: the cause may be gone.
                    if connection.is_err() && !first {
                        connection = connect();
                    }
                    first = false;
                    job(&mut connection);
                }
            });
        if let Err(error) = spawned {
            log::error!("failed to start session database thread: {error}");
        }
        Self { jobs }
    }

    /// Runs `work` on the database thread.
    pub fn run<T, F>(&self, work: F) -> impl Future<Output = Result<T, StoreError>> + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    {
        let (reply, response) = oneshot::channel();
        let job: Job = Box::new(move |connection| {
            let result = match connection {
                Ok(connection) => work(connection),
                Err(message) => Err(StoreError::Unavailable(message.clone())),
            };
            let _ = reply.send(result);
        });
        let queued = self.jobs.send(job).is_ok();
        async move {
            if !queued {
                return Err(StoreError::Unavailable("database thread stopped".into()));
            }
            response
                .await
                .map_err(|_| StoreError::Unavailable("database thread stopped".into()))?
        }
    }
}

/// `$XDG_DATA_HOME/<app-id>/sessions.db`, kept apart from COSMIC Terminal.
pub fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
        })?;
    Some(base.join(crate::identity::APP_ID).join("sessions.db"))
}

const MIGRATIONS: &[&str] = &[
    // 1: folders, sessions, tags
    "CREATE TABLE folders (
         id TEXT PRIMARY KEY,
         parent_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
         name TEXT NOT NULL CHECK (length(name) > 0)
     );
     CREATE UNIQUE INDEX folders_sibling_name ON folders(COALESCE(parent_id, ''), name);
     CREATE TABLE sessions (
         id TEXT PRIMARY KEY,
         folder_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
         name TEXT NOT NULL CHECK (length(name) > 0),
         description TEXT NOT NULL DEFAULT '',
         favorite INTEGER NOT NULL DEFAULT 0,
         command TEXT NOT NULL DEFAULT '',
         working_directory TEXT NOT NULL DEFAULT '',
         created_at INTEGER NOT NULL,
         last_opened_at INTEGER
     );
     CREATE UNIQUE INDEX sessions_sibling_name ON sessions(COALESCE(folder_id, ''), name);
     CREATE INDEX sessions_folder ON sessions(folder_id);
     CREATE TABLE session_tags (
         session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
         tag TEXT NOT NULL,
         PRIMARY KEY (session_id, tag)
     );",
    // 2: SSH sessions and keyring references
    "ALTER TABLE sessions ADD COLUMN protocol TEXT NOT NULL DEFAULT 'local';
     ALTER TABLE sessions ADD COLUMN host TEXT NOT NULL DEFAULT '';
     ALTER TABLE sessions ADD COLUMN port INTEGER CHECK (port IS NULL OR port BETWEEN 1 AND 65535);
     ALTER TABLE sessions ADD COLUMN username TEXT NOT NULL DEFAULT '';
     ALTER TABLE sessions ADD COLUMN auth_method TEXT NOT NULL DEFAULT 'auto';
     ALTER TABLE sessions ADD COLUMN identity_file TEXT NOT NULL DEFAULT '';
     ALTER TABLE sessions ADD COLUMN proxy_jump TEXT NOT NULL DEFAULT '';
     ALTER TABLE sessions ADD COLUMN keepalive INTEGER;
     ALTER TABLE sessions ADD COLUMN connect_timeout INTEGER;
     ALTER TABLE sessions ADD COLUMN credential INTEGER NOT NULL DEFAULT 0;",
    // 3: tunnels, connection history, workspaces
    "ALTER TABLE sessions ADD COLUMN tunnels TEXT NOT NULL DEFAULT '';
     CREATE TABLE history (
         id INTEGER PRIMARY KEY,
         session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
         session_name TEXT NOT NULL,
         target TEXT NOT NULL,
         started_at INTEGER NOT NULL,
         duration_ms INTEGER NOT NULL,
         connected_ms INTEGER,
         outcome TEXT NOT NULL,
         exit_code INTEGER
     );
     CREATE INDEX history_started ON history(started_at);
     CREATE TABLE workspaces (
         id TEXT PRIMARY KEY,
         name TEXT NOT NULL UNIQUE CHECK (length(name) > 0),
         created_at INTEGER NOT NULL
     );
     CREATE TABLE workspace_tabs (
         workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
         position INTEGER NOT NULL,
         session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
         PRIMARY KEY (workspace_id, position)
     );",
    // 4: saved commands, with their own folders
    "CREATE TABLE command_folders (
         id TEXT PRIMARY KEY,
         parent_id TEXT REFERENCES command_folders(id) ON DELETE CASCADE,
         name TEXT NOT NULL CHECK (length(name) > 0)
     );
     CREATE UNIQUE INDEX command_folders_sibling_name
         ON command_folders(COALESCE(parent_id, ''), name);
     CREATE TABLE commands (
         id TEXT PRIMARY KEY,
         folder_id TEXT REFERENCES command_folders(id) ON DELETE CASCADE,
         name TEXT NOT NULL CHECK (length(name) > 0),
         description TEXT NOT NULL DEFAULT '',
         command TEXT NOT NULL CHECK (length(command) > 0),
         favorite INTEGER NOT NULL DEFAULT 0,
         created_at INTEGER NOT NULL,
         updated_at INTEGER NOT NULL
     );
     CREATE UNIQUE INDEX commands_sibling_name ON commands(COALESCE(folder_id, ''), name);
     CREATE INDEX commands_folder ON commands(folder_id);",
    // 5: commands sent by the composer, with the destinations as they were
    "CREATE TABLE command_history (
         id INTEGER PRIMARY KEY AUTOINCREMENT,
         command TEXT NOT NULL,
         sent_at INTEGER NOT NULL,
         mode TEXT NOT NULL
     );
     CREATE TABLE command_history_targets (
         history_id INTEGER NOT NULL REFERENCES command_history(id) ON DELETE CASCADE,
         position INTEGER NOT NULL,
         name TEXT NOT NULL,
         host TEXT NOT NULL,
         port INTEGER,
         username TEXT NOT NULL,
         production INTEGER NOT NULL,
         details TEXT NOT NULL,
         outcome TEXT NOT NULL,
         PRIMARY KEY (history_id, position)
     );",
];

/// History rows kept; older ones are dropped when a new one is recorded.
pub const HISTORY_LIMIT: i64 = 1000;

pub fn open(path: &Path) -> Result<Connection, StoreError> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    if let Some(dir) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|e| {
                StoreError::Unavailable(format!("cannot create {}: {e}", dir.display()))
            })?;
    }
    let connection = Connection::open(path)?;
    // The file is created by SQLite; tighten it before any data is written.
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| StoreError::Unavailable(format!("cannot restrict {}: {e}", path.display())))?;
    prepare(connection)
}

/// Applies pragmas and migrations to an open connection.
pub fn prepare(mut connection: Connection) -> Result<Connection, StoreError> {
    connection.pragma_update(None, "foreign_keys", true)?;
    // WAL keeps writes from blocking reads; the pragma is a no-op for in-memory databases.
    let _: String = connection.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    // Deleted text (commands may hold secrets) is overwritten, not just unlinked.
    connection.pragma_update(None, "secure_delete", true)?;
    migrate(&mut connection)?;
    Ok(connection)
}

fn migrate(connection: &mut Connection) -> Result<(), StoreError> {
    let current =
        connection.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;
    if current > MIGRATIONS.len() {
        return Err(StoreError::Unavailable(format!(
            "the session database is version {current}, newer than this application supports ({})",
            MIGRATIONS.len()
        )));
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        // Another window may be upgrading too: the write lock comes first,
        // then the version is read again.
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version = tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?;
        if version as usize == index {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (index + 1) as i64)?;
        }
        tx.commit()?;
    }
    Ok(())
}

pub fn new_id(connection: &Connection) -> Result<String, StoreError> {
    Ok(connection.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?)
}

pub const NOW: &str = "CAST(strftime('%s', 'now') AS INTEGER)";

fn clean_name(name: &str) -> Result<String, StoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(StoreError::Invalid("A name is required".into()));
    }
    if name.chars().count() > 200 || name.chars().any(char::is_control) {
        return Err(StoreError::Invalid(
            "Names are limited to 200 characters without control characters".into(),
        ));
    }
    Ok(name.to_string())
}

/// The session as an import would write it, or why it cannot be.
pub fn check_import(
    item: &super::interchange::ImportedSession,
) -> Result<SessionDraft, StoreError> {
    for name in &item.folder {
        clean_name(name)?;
    }
    validate_draft(&item.draft)
}

/// Splits a comma-separated tag list; trims, drops empties and duplicates.
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in text.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            tags.push(tag.to_string());
        }
    }
    tags
}

fn validate_draft(draft: &SessionDraft) -> Result<SessionDraft, StoreError> {
    let tunnels = match &draft.protocol {
        Protocol::Ssh(_) => {
            canonical(&Tunnel::parse_list(&draft.tunnels).map_err(StoreError::Invalid)?)
        }
        Protocol::Local => String::new(),
    };
    let (protocol, command, working_directory) = match &draft.protocol {
        Protocol::Local => {
            let command = draft.command.trim().to_string();
            if parse_command(&command).is_none() {
                return Err(StoreError::Invalid(
                    "The command has unbalanced quotes".into(),
                ));
            }
            (
                Protocol::Local,
                command,
                draft.working_directory.trim().to_string(),
            )
        }
        // Local command and directory do not apply to SSH sessions.
        Protocol::Ssh(target) => (
            Protocol::Ssh(
                target
                    .validated()
                    .map_err(|e| StoreError::Invalid(e.message))?,
            ),
            String::new(),
            String::new(),
        ),
    };
    Ok(SessionDraft {
        folder_id: draft.folder_id.clone(),
        name: clean_name(&draft.name)?,
        description: draft.description.trim().to_string(),
        favorite: draft.favorite,
        command,
        working_directory,
        tags: parse_tags(&draft.tags.join(",")),
        protocol,
        tunnels,
    })
}

/// Column values that describe the protocol of a session.
struct ProtocolColumns<'a> {
    protocol: &'static str,
    host: &'a str,
    port: Option<u16>,
    username: &'a str,
    auth_method: &'static str,
    identity_file: &'a str,
    proxy_jump: &'a str,
    keepalive: Option<u32>,
    connect_timeout: Option<u32>,
}

fn protocol_columns(protocol: &Protocol) -> ProtocolColumns<'_> {
    match protocol {
        Protocol::Local => ProtocolColumns {
            protocol: "local",
            host: "",
            port: None,
            username: "",
            auth_method: AuthMethod::Auto.as_str(),
            identity_file: "",
            proxy_jump: "",
            keepalive: None,
            connect_timeout: None,
        },
        Protocol::Ssh(t) => ProtocolColumns {
            protocol: "ssh",
            host: &t.host,
            port: t.port,
            username: &t.user,
            auth_method: t.auth.as_str(),
            identity_file: &t.identity_file,
            proxy_jump: &t.proxy_jump,
            keepalive: t.keepalive,
            connect_timeout: t.connect_timeout,
        },
    }
}

pub fn load_catalog(connection: &Connection) -> Result<Catalog, StoreError> {
    let mut folders = connection
        .prepare("SELECT id, parent_id, name FROM folders")?
        .query_map([], |r| {
            Ok(Folder {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                name: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    folders.sort_by(|a, b| a.id.cmp(&b.id));

    let mut sessions = connection
        .prepare(
            "SELECT id, folder_id, name, description, favorite, command, working_directory, last_opened_at,
                    protocol, host, port, username, auth_method, identity_file, proxy_jump,
                    keepalive, connect_timeout, credential, tunnels
             FROM sessions",
        )?
        .query_map([], |r| {
            let protocol = match r.get::<_, String>(8)?.as_str() {
                "ssh" => Protocol::Ssh(SshTarget {
                    host: r.get(9)?,
                    port: r.get(10)?,
                    user: r.get(11)?,
                    auth: AuthMethod::parse(&r.get::<_, String>(12)?),
                    identity_file: r.get(13)?,
                    proxy_jump: r.get(14)?,
                    keepalive: r.get(15)?,
                    connect_timeout: r.get(16)?,
                }),
                _ => Protocol::Local,
            };
            Ok(Session {
                id: r.get(0)?,
                folder_id: r.get(1)?,
                name: r.get(2)?,
                description: r.get(3)?,
                favorite: r.get::<_, i64>(4)? != 0,
                command: r.get(5)?,
                working_directory: r.get(6)?,
                tags: Vec::new(),
                last_opened_at: r.get(7)?,
                protocol,
                credential: r.get::<_, i64>(17)? != 0,
                tunnels: r.get(18)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    sessions.sort_by(|a, b| a.id.cmp(&b.id));

    let mut tags = connection
        .prepare("SELECT session_id, tag FROM session_tags ORDER BY tag COLLATE NOCASE")?;
    let pairs = tags
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (session_id, tag) in pairs {
        if let Ok(index) = sessions.binary_search_by(|s| s.id.as_str().cmp(&session_id)) {
            sessions[index].tags.push(tag);
        }
    }
    let history = connection
        .prepare(
            "SELECT session_id, session_name, target, started_at, duration_ms, connected_ms, outcome, exit_code,
                    strftime('%Y-%m-%d %H:%M', started_at, 'unixepoch', 'localtime')
             FROM history ORDER BY started_at DESC, id DESC LIMIT ?1",
        )?
        .query_map([HISTORY_LIMIT], |r| {
            Ok(HistoryEntry {
                session_id: r.get(0)?,
                session_name: r.get(1)?,
                target: r.get(2)?,
                started_at: r.get(3)?,
                duration_ms: r.get(4)?,
                connected_ms: r.get(5)?,
                outcome: r.get(6)?,
                exit_code: r.get(7)?,
                when: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut workspaces = connection
        .prepare("SELECT id, name FROM workspaces")?
        .query_map([], |r| {
            Ok(Workspace {
                id: r.get(0)?,
                name: r.get(1)?,
                session_ids: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    workspaces.sort_by(|a, b| super::name_order(&a.name, &b.name));
    let mut tabs = connection.prepare(
        "SELECT workspace_id, session_id FROM workspace_tabs ORDER BY workspace_id, position",
    )?;
    for pair in tabs.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (workspace, session) = pair?;
        if let Some(w) = workspaces.iter_mut().find(|w| w.id == workspace) {
            w.session_ids.push(session);
        }
    }

    let (today, yesterday) = connection.query_row(
        "SELECT date('now', 'localtime'), date('now', 'localtime', '-1 day')",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    Ok(Catalog {
        folders,
        sessions,
        history,
        workspaces,
        today,
        yesterday,
    })
}

pub fn record_history(connection: &mut Connection, entry: &HistoryEntry) -> Result<(), StoreError> {
    let tx = connection.transaction()?;
    // The session may have been deleted while connected.
    let session_id: Option<String> = match &entry.session_id {
        Some(id) => tx
            .query_row("SELECT id FROM sessions WHERE id = ?1", [id], |r| r.get(0))
            .optional()?,
        None => None,
    };
    tx.execute(
        "INSERT INTO history (session_id, session_name, target, started_at, duration_ms, connected_ms, outcome, exit_code)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            session_id,
            entry.session_name,
            entry.target,
            entry.started_at,
            entry.duration_ms,
            entry.connected_ms,
            entry.outcome,
            entry.exit_code
        ],
    )?;
    tx.execute(
        "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT ?1)",
        [HISTORY_LIMIT],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn clear_history(connection: &mut Connection) -> Result<(), StoreError> {
    connection.execute("DELETE FROM history", [])?;
    Ok(())
}

/// Saves (or replaces, by name) a workspace with sessions in tab order.
pub fn save_workspace(
    connection: &mut Connection,
    name: &str,
    session_ids: &[String],
) -> Result<(), StoreError> {
    let name = clean_name(name)?;
    if session_ids.is_empty() {
        return Err(StoreError::Invalid(
            "No open tab comes from a saved session".into(),
        ));
    }
    let tx = connection.transaction()?;
    tx.execute("DELETE FROM workspaces WHERE name = ?1", [&name])?;
    let id = new_id(&tx)?;
    tx.execute(
        &format!("INSERT INTO workspaces (id, name, created_at) VALUES (?1, ?2, {NOW})"),
        params![id, name],
    )?;
    for (position, session) in session_ids.iter().enumerate() {
        tx.execute(
            "INSERT INTO workspace_tabs (workspace_id, position, session_id) VALUES (?1, ?2, ?3)",
            params![id, position as i64, session],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn delete_workspace(connection: &mut Connection, id: &str) -> Result<(), StoreError> {
    connection.execute("DELETE FROM workspaces WHERE id = ?1", [id])?;
    Ok(())
}

/// Result of an import.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImportSummary {
    /// Id of the folder that was created; empty when no session came.
    pub folder_id: String,
    pub folder: String,
    pub imported: usize,
    pub skipped: Vec<String>,
    /// Id each session of the plan got, if it was imported.
    pub ids: Vec<Option<String>>,
}

/// Imports a plan into a new top-level folder named after `source`, in one
/// transaction. Invalid entries are skipped with a reason; nothing existing
/// is changed.
pub fn import_plan(
    connection: &mut Connection,
    source: &str,
    plan: &ImportPlan,
) -> Result<ImportSummary, StoreError> {
    let tx = connection.transaction()?;
    let base = clean_name(&format!("{source} ({})", local_date(&tx)?))?;
    let mut root_name = base.clone();
    let mut n = 2;
    while tx
        .query_row(
            "SELECT 1 FROM folders WHERE parent_id IS NULL AND name = ?1",
            [&root_name],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
    {
        root_name = format!("{base} {n}");
        n += 1;
    }
    let root = new_id(&tx)?;
    tx.execute(
        "INSERT INTO folders (id, parent_id, name) VALUES (?1, NULL, ?2)",
        params![root, root_name],
    )?;
    let mut folders: std::collections::HashMap<Vec<String>, String> =
        std::collections::HashMap::from([(Vec::new(), root.clone())]);
    let mut summary = ImportSummary {
        folder_id: root.clone(),
        folder: root_name,
        imported: 0,
        skipped: plan.skipped.clone(),
        ids: vec![None; plan.sessions.len()],
    };

    fn folder_for(
        tx: &rusqlite::Transaction<'_>,
        folders: &mut std::collections::HashMap<Vec<String>, String>,
        path: &[String],
    ) -> Result<String, StoreError> {
        if let Some(id) = folders.get(path) {
            return Ok(id.clone());
        }
        let parent = folder_for(tx, folders, &path[..path.len() - 1])?;
        let name = clean_name(&path[path.len() - 1])?;
        let id = new_id(tx)?;
        tx.execute(
            "INSERT INTO folders (id, parent_id, name) VALUES (?1, ?2, ?3)",
            params![id, parent, name],
        )?;
        folders.insert(path.to_vec(), id.clone());
        Ok(id)
    }

    for path in &plan.folders {
        if let Err(error) = folder_for(&tx, &mut folders, path) {
            summary.skipped.push(format!("{}: {error}", path.join("/")));
        }
    }
    for (index, item) in plan.sessions.iter().enumerate() {
        let folder = match folder_for(&tx, &mut folders, &item.folder) {
            Ok(id) => id,
            Err(error) => {
                summary
                    .skipped
                    .push(format!("{}: {error}", item.draft.name));
                continue;
            }
        };
        let mut draft = item.draft.clone();
        draft.folder_id = Some(folder.clone());
        let draft = match validate_draft(&draft) {
            Ok(draft) => draft,
            Err(error) => {
                summary
                    .skipped
                    .push(format!("{}: {error}", item.draft.name));
                continue;
            }
        };
        // Same name twice in one folder: number the later ones.
        let mut name = draft.name.clone();
        let mut n = 2;
        while tx
            .query_row(
                "SELECT 1 FROM sessions WHERE folder_id = ?1 AND name = ?2",
                params![folder, name],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            name = format!("{} ({n})", draft.name);
            n += 1;
        }
        summary.ids[index] = Some(insert_session(&tx, &SessionDraft { name, ..draft })?);
        summary.imported += 1;
    }
    tx.commit()?;
    Ok(summary)
}

fn local_date(connection: &Connection) -> Result<String, StoreError> {
    Ok(connection.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?)
}

/// Folder table of the session tree; saved commands have their own.
const FOLDERS: &str = "folders";

pub fn ensure_folder_exists(
    connection: &Connection,
    table: &'static str,
    id: Option<&str>,
) -> Result<(), StoreError> {
    if let Some(id) = id {
        let exists: Option<i64> = connection
            .query_row(&format!("SELECT 1 FROM {table} WHERE id = ?1"), [id], |r| {
                r.get(0)
            })
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::Invalid(
                "The selected folder no longer exists".into(),
            ));
        }
    }
    Ok(())
}

pub fn create_folder(
    connection: &mut Connection,
    parent: Option<&str>,
    name: &str,
) -> Result<String, StoreError> {
    create_folder_in(connection, FOLDERS, parent, name)
}

pub fn create_folder_in(
    connection: &mut Connection,
    table: &'static str,
    parent: Option<&str>,
    name: &str,
) -> Result<String, StoreError> {
    let name = clean_name(name)?;
    let tx = connection.transaction()?;
    ensure_folder_exists(&tx, table, parent)?;
    let id = new_id(&tx)?;
    tx.execute(
        &format!("INSERT INTO {table} (id, parent_id, name) VALUES (?1, ?2, ?3)"),
        params![id, parent, name],
    )?;
    tx.commit()?;
    Ok(id)
}

/// Renames and/or moves a folder. Moving a folder into itself or a descendant is rejected.
pub fn update_folder(
    connection: &mut Connection,
    id: &str,
    parent: Option<&str>,
    name: &str,
) -> Result<(), StoreError> {
    update_folder_in(connection, FOLDERS, id, parent, name)
}

pub fn update_folder_in(
    connection: &mut Connection,
    table: &'static str,
    id: &str,
    parent: Option<&str>,
    name: &str,
) -> Result<(), StoreError> {
    let name = clean_name(name)?;
    let tx = connection.transaction()?;
    ensure_folder_exists(&tx, table, Some(id))?;
    ensure_folder_exists(&tx, table, parent)?;
    if let Some(parent) = parent {
        let in_subtree: bool = tx.query_row(
            &format!(
                "WITH RECURSIVE sub(id) AS (
                     SELECT ?1 UNION SELECT f.id FROM {table} f JOIN sub ON f.parent_id = sub.id
                 ) SELECT EXISTS(SELECT 1 FROM sub WHERE id = ?2)"
            ),
            params![id, parent],
            |r| r.get(0),
        )?;
        if in_subtree {
            return Err(StoreError::Invalid(
                "A folder cannot be moved into itself".into(),
            ));
        }
    }
    tx.execute(
        &format!("UPDATE {table} SET parent_id = ?2, name = ?3 WHERE id = ?1"),
        params![id, parent, name],
    )?;
    tx.commit()?;
    Ok(())
}

/// Deletes a folder with everything below it. Returns the ids of deleted
/// sessions that had a keyring secret, so the caller can remove those too.
/// Sessions of a folder and its subfolders that have a password in the keyring.
pub fn folder_credentials(connection: &Connection, id: &str) -> Result<Vec<String>, StoreError> {
    Ok(connection
        .prepare(
            "WITH RECURSIVE sub(id) AS (
                 SELECT ?1 UNION SELECT f.id FROM folders f JOIN sub ON f.parent_id = sub.id
             ) SELECT s.id FROM sessions s JOIN sub ON s.folder_id = sub.id WHERE s.credential",
        )?
        .query_map([id], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

pub fn delete_folder(connection: &Connection, id: &str) -> Result<(), StoreError> {
    connection.execute("DELETE FROM folders WHERE id = ?1", [id])?;
    Ok(())
}

fn write_tags(tx: &rusqlite::Transaction<'_>, id: &str, tags: &[String]) -> Result<(), StoreError> {
    tx.execute("DELETE FROM session_tags WHERE session_id = ?1", [id])?;
    for tag in tags {
        tx.execute(
            "INSERT OR IGNORE INTO session_tags (session_id, tag) VALUES (?1, ?2)",
            params![id, tag],
        )?;
    }
    Ok(())
}

pub fn create_session(
    connection: &mut Connection,
    draft: &SessionDraft,
) -> Result<String, StoreError> {
    let draft = validate_draft(draft)?;
    let tx = connection.transaction()?;
    ensure_folder_exists(&tx, FOLDERS, draft.folder_id.as_deref())?;
    let id = insert_session(&tx, &draft)?;
    tx.commit()?;
    Ok(id)
}

/// Inserts an already validated draft.
fn insert_session(
    tx: &rusqlite::Transaction<'_>,
    draft: &SessionDraft,
) -> Result<String, StoreError> {
    let id = new_id(tx)?;
    let p = protocol_columns(&draft.protocol);
    tx.execute(
        &format!(
            "INSERT INTO sessions (id, folder_id, name, description, favorite, command, working_directory,
                                   protocol, host, port, username, auth_method, identity_file, proxy_jump,
                                   keepalive, connect_timeout, tunnels, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, {NOW})"
        ),
        params![
            id,
            draft.folder_id,
            draft.name,
            draft.description,
            draft.favorite,
            draft.command,
            draft.working_directory,
            p.protocol,
            p.host,
            p.port,
            p.username,
            p.auth_method,
            p.identity_file,
            p.proxy_jump,
            p.keepalive,
            p.connect_timeout,
            draft.tunnels
        ],
    )?;
    write_tags(tx, &id, &draft.tags)?;
    Ok(id)
}

pub fn update_session(
    connection: &mut Connection,
    id: &str,
    draft: &SessionDraft,
) -> Result<(), StoreError> {
    let draft = validate_draft(draft)?;
    let tx = connection.transaction()?;
    ensure_folder_exists(&tx, FOLDERS, draft.folder_id.as_deref())?;
    let p = protocol_columns(&draft.protocol);
    let changed = tx.execute(
        "UPDATE sessions SET folder_id = ?2, name = ?3, description = ?4, favorite = ?5,
                             command = ?6, working_directory = ?7, protocol = ?8, host = ?9,
                             port = ?10, username = ?11, auth_method = ?12, identity_file = ?13,
                             proxy_jump = ?14, keepalive = ?15, connect_timeout = ?16, tunnels = ?17
         WHERE id = ?1",
        params![
            id,
            draft.folder_id,
            draft.name,
            draft.description,
            draft.favorite,
            draft.command,
            draft.working_directory,
            p.protocol,
            p.host,
            p.port,
            p.username,
            p.auth_method,
            p.identity_file,
            p.proxy_jump,
            p.keepalive,
            p.connect_timeout,
            draft.tunnels
        ],
    )?;
    if changed == 0 {
        return Err(StoreError::Invalid("The session no longer exists".into()));
    }
    write_tags(&tx, id, &draft.tags)?;
    tx.commit()?;
    Ok(())
}

/// Copies a session with a fresh identity: `Name (copy)`, `Name (copy 2)`, ...
pub fn duplicate_session(connection: &mut Connection, id: &str) -> Result<String, StoreError> {
    let catalog = load_catalog(connection)?;
    let original = catalog
        .session(id)
        .ok_or_else(|| StoreError::Invalid("The session no longer exists".into()))?;
    let taken = |name: &str| {
        catalog
            .sessions
            .iter()
            .any(|s| s.folder_id == original.folder_id && s.name == name)
    };
    let mut name = format!("{} (copy)", original.name);
    let mut n = 2;
    while taken(&name) {
        name = format!("{} (copy {n})", original.name);
        n += 1;
    }
    create_session(
        connection,
        &SessionDraft {
            folder_id: original.folder_id.clone(),
            name,
            description: original.description.clone(),
            favorite: false,
            command: original.command.clone(),
            working_directory: original.working_directory.clone(),
            tags: original.tags.clone(),
            // Keyring secrets are not copied: the duplicate starts without one.
            protocol: original.protocol.clone(),
            tunnels: original.tunnels.clone(),
        },
    )
}

/// Records whether the keyring holds a secret for the session.
pub fn set_credential(
    connection: &mut Connection,
    id: &str,
    credential: bool,
) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE sessions SET credential = ?2 WHERE id = ?1",
        params![id, credential],
    )?;
    Ok(())
}

pub fn set_favorite(
    connection: &mut Connection,
    id: &str,
    favorite: bool,
) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE sessions SET favorite = ?2 WHERE id = ?1",
        params![id, favorite],
    )?;
    Ok(())
}

/// Deletes a session. Returns its id when it had a keyring secret.
/// The session itself, if it has a password in the keyring.
pub fn session_credentials(connection: &Connection, id: &str) -> Result<Vec<String>, StoreError> {
    Ok(connection
        .prepare("SELECT id FROM sessions WHERE id = ?1 AND credential")?
        .query_map([id], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

pub fn delete_session(connection: &Connection, id: &str) -> Result<(), StoreError> {
    connection.execute("DELETE FROM sessions WHERE id = ?1", [id])?;
    Ok(())
}

pub fn record_opened(connection: &mut Connection, ids: &[String]) -> Result<(), StoreError> {
    let tx = connection.transaction()?;
    for id in ids {
        tx.execute(
            &format!("UPDATE sessions SET last_opened_at = {NOW} WHERE id = ?1"),
            [id],
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        prepare(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn draft(name: &str, folder: Option<&str>) -> SessionDraft {
        SessionDraft {
            folder_id: folder.map(Into::into),
            name: name.into(),
            ..SessionDraft::default()
        }
    }

    #[test]
    fn sessions_roundtrip_with_tags_and_unique_ids() {
        let mut c = db();
        let folder = create_folder(&mut c, None, "Production").unwrap();
        let mut d = draft("web", Some(&folder));
        d.tags = vec!["linux, ssh ,LINUX".into()];
        d.command = "htop -d 5".into();
        d.favorite = true;
        let a = create_session(&mut c, &d).unwrap();
        let b = create_session(&mut c, &draft("web", None)).unwrap();
        assert_ne!(a, b);

        let catalog = load_catalog(&c).unwrap();
        let session = catalog.session(&a).unwrap();
        assert_eq!(session.tags, ["linux", "ssh"]);
        assert!(session.favorite);
        assert_eq!(session.command, "htop -d 5");
        assert_eq!(session.folder_id.as_deref(), Some(folder.as_str()));
    }

    #[test]
    fn sibling_names_are_unique_per_folder_including_root() {
        let mut c = db();
        create_session(&mut c, &draft("a", None)).unwrap();
        let err = create_session(&mut c, &draft("a", None)).unwrap_err();
        assert!(matches!(err, StoreError::Invalid(_)), "{err:?}");
        let folder = create_folder(&mut c, None, "F").unwrap();
        create_session(&mut c, &draft("a", Some(&folder))).unwrap();
        assert!(create_folder(&mut c, None, "F").is_err());
        assert!(create_session(&mut c, &draft("   ", None)).is_err());
    }

    #[test]
    fn invalid_input_is_rejected_before_writing() {
        let mut c = db();
        let mut d = draft("x", None);
        d.command = "echo 'oops".into();
        assert!(matches!(
            create_session(&mut c, &d),
            Err(StoreError::Invalid(_))
        ));
        assert!(create_session(&mut c, &draft("x", Some("missing"))).is_err());
        assert!(load_catalog(&c).unwrap().sessions.is_empty());
    }

    #[test]
    fn folders_cannot_move_into_their_own_subtree() {
        let mut c = db();
        let a = create_folder(&mut c, None, "a").unwrap();
        let b = create_folder(&mut c, Some(&a), "b").unwrap();
        let cc = create_folder(&mut c, Some(&b), "c").unwrap();
        assert!(update_folder(&mut c, &a, Some(&cc), "a").is_err());
        assert!(update_folder(&mut c, &a, Some(&a), "a").is_err());
        update_folder(&mut c, &cc, None, "renamed").unwrap();
        let catalog = load_catalog(&c).unwrap();
        assert_eq!(catalog.folder(&cc).unwrap().parent_id, None);
        assert_eq!(catalog.folder(&cc).unwrap().name, "renamed");
    }

    #[test]
    fn deleting_a_folder_removes_its_subtree_only() {
        let mut c = db();
        let a = create_folder(&mut c, None, "a").unwrap();
        let b = create_folder(&mut c, Some(&a), "b").unwrap();
        let keep = create_session(&mut c, &draft("keep", None)).unwrap();
        let s = create_session(&mut c, &draft("gone", Some(&b))).unwrap();
        delete_folder(&c, &a).unwrap();
        let catalog = load_catalog(&c).unwrap();
        assert!(catalog.folders.is_empty());
        assert!(catalog.session(&s).is_none());
        assert!(catalog.session(&keep).is_some());
        let orphans: i64 = c
            .query_row("SELECT count(*) FROM session_tags", [], |r| r.get(0))
            .unwrap();
        assert_eq!(orphans, 0);
    }

    #[test]
    fn duplicate_gets_new_identity_and_unique_name() {
        let mut c = db();
        let mut d = draft("host", None);
        d.favorite = true;
        d.tags = vec!["a,b".into()];
        let id = create_session(&mut c, &d).unwrap();
        let first = duplicate_session(&mut c, &id).unwrap();
        let second = duplicate_session(&mut c, &id).unwrap();
        let catalog = load_catalog(&c).unwrap();
        assert_eq!(catalog.session(&first).unwrap().name, "host (copy)");
        assert_eq!(catalog.session(&second).unwrap().name, "host (copy 2)");
        assert_eq!(catalog.session(&first).unwrap().tags, ["a", "b"]);
        assert!(!catalog.session(&first).unwrap().favorite);
    }

    #[test]
    fn ssh_sessions_roundtrip_and_duplicates_drop_the_secret() {
        let mut c = db();
        let folder = create_folder(&mut c, None, "Prod").unwrap();
        let mut d = draft("db", Some(&folder));
        d.command = "ignored".into();
        d.protocol = Protocol::Ssh(SshTarget {
            host: " db.example.org ".into(),
            port: Some(2222),
            user: "ops".into(),
            auth: AuthMethod::PublicKey,
            identity_file: "~/.ssh/id_ed25519".into(),
            proxy_jump: "bastion".into(),
            keepalive: Some(30),
            connect_timeout: Some(10),
        });
        let id = create_session(&mut c, &d).unwrap();
        set_credential(&mut c, &id, true).unwrap();
        let catalog = load_catalog(&c).unwrap();
        let session = catalog.session(&id).unwrap();
        let Protocol::Ssh(target) = &session.protocol else {
            panic!("expected ssh");
        };
        assert_eq!(target.host, "db.example.org");
        assert_eq!(target.port, Some(2222));
        assert_eq!(target.auth, AuthMethod::PublicKey);
        assert_eq!(target.connect_timeout, Some(10));
        assert_eq!(session.command, "");
        assert!(session.credential);

        let copy = duplicate_session(&mut c, &id).unwrap();
        let catalog = load_catalog(&c).unwrap();
        assert_eq!(catalog.session(&copy).unwrap().protocol, session.protocol);
        assert!(!catalog.session(&copy).unwrap().credential);

        // Deleting reports which keyring entries must go.
        assert!(session_credentials(&c, &copy).unwrap().is_empty());
        delete_session(&c, &copy).unwrap();
        assert_eq!(folder_credentials(&c, &folder).unwrap(), [id]);
        delete_folder(&c, &folder).unwrap();

        let mut bad = draft("bad", None);
        bad.protocol = Protocol::Ssh(SshTarget {
            host: "-oProxyCommand=id".into(),
            ..SshTarget::default()
        });
        assert!(matches!(
            create_session(&mut c, &bad),
            Err(StoreError::Invalid(_))
        ));
    }

    #[test]
    fn version_1_databases_are_upgraded_in_place() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(MIGRATIONS[0]).unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        c.execute(
            "INSERT INTO sessions (id, name, command, created_at) VALUES ('a', 'old', 'top', 0)",
            [],
        )
        .unwrap();
        let c = prepare(c).unwrap();
        let catalog = load_catalog(&c).unwrap();
        let session = catalog.session("a").unwrap();
        assert_eq!(session.protocol, Protocol::Local);
        assert_eq!(session.command, "top");
        assert!(!session.credential);
    }

    #[test]
    fn tunnels_history_workspaces_and_import() {
        let mut c = db();
        let mut d = draft("bastion", None);
        d.protocol = Protocol::Ssh(SshTarget {
            host: "b".into(),
            ..SshTarget::default()
        });
        d.tunnels = "l 8080:db:5432 , D 1080".into();
        let id = create_session(&mut c, &d).unwrap();
        let catalog = load_catalog(&c).unwrap();
        assert_eq!(
            catalog.session(&id).unwrap().tunnels,
            "L 127.0.0.1:8080:db:5432, D 127.0.0.1:1080"
        );
        d.tunnels = "L 99999:db:1".into();
        assert!(matches!(
            update_session(&mut c, &id, &d),
            Err(StoreError::Invalid(_))
        ));

        let entry = HistoryEntry {
            session_id: Some(id.clone()),
            session_name: "bastion".into(),
            target: "b".into(),
            started_at: 10,
            duration_ms: 5,
            connected_ms: Some(3),
            outcome: "closed".into(),
            exit_code: Some(0),
            when: String::new(),
        };
        record_history(&mut c, &entry).unwrap();
        save_workspace(&mut c, "ops", std::slice::from_ref(&id)).unwrap();
        save_workspace(&mut c, "ops", &[id.clone(), id.clone()]).unwrap();
        assert!(save_workspace(&mut c, "empty", &[]).is_err());
        let catalog = load_catalog(&c).unwrap();
        assert_eq!(catalog.history.len(), 1);
        assert_eq!(catalog.history[0].outcome, "closed");
        // Local "YYYY-MM-DD HH:MM".
        assert_eq!(catalog.history[0].when.len(), 16);
        assert_eq!(catalog.workspaces.len(), 1);
        assert_eq!(catalog.workspaces[0].session_ids.len(), 2);
        // Deleting the session keeps history (unlinked) and empties workspaces.
        delete_session(&c, &id).unwrap();
        let catalog = load_catalog(&c).unwrap();
        assert_eq!(catalog.history[0].session_id, None);
        assert!(catalog.workspaces[0].session_ids.is_empty());
        clear_history(&mut c).unwrap();
        assert!(load_catalog(&c).unwrap().history.is_empty());

        let plan = crate::sessions::interchange::parse_openssh("Host a\nHost a\nHost -bad\n");
        let first = import_plan(&mut c, "OpenSSH", &plan).unwrap();
        assert_eq!(first.imported, 2);
        assert_eq!(first.skipped.len(), 1);
        let second = import_plan(&mut c, "OpenSSH", &plan).unwrap();
        assert_ne!(first.folder, second.folder);
        let catalog = load_catalog(&c).unwrap();
        let mut names: Vec<_> = catalog.sessions.iter().map(|s| s.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["a", "a", "a (2)", "a (2)"]);
    }

    #[test]
    fn a_database_that_could_not_be_opened_is_tried_again() {
        let dir = std::env::temp_dir().join(format!("termora-store-retry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sessions.db");
        std::fs::write(&path, b"not a database, long enough to have a header").unwrap();
        let store = Store::start(Some(path.clone()));
        let load = || cosmic::iced::futures::executor::block_on(store.run(|c| load_catalog(c)));
        assert!(matches!(load(), Err(StoreError::Unavailable(_))));
        assert!(path.exists(), "a damaged file is never replaced");
        std::fs::remove_file(&path).unwrap();
        assert!(load().is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_is_bounded() {
        let mut c = db();
        let entry = HistoryEntry {
            session_id: None,
            session_name: "x".into(),
            target: "x".into(),
            started_at: 0,
            duration_ms: 0,
            connected_ms: None,
            outcome: "failed".into(),
            exit_code: Some(255),
            when: String::new(),
        };
        for _ in 0..HISTORY_LIMIT + 5 {
            record_history(&mut c, &entry).unwrap();
        }
        let count: i64 = c
            .query_row("SELECT count(*) FROM history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, HISTORY_LIMIT);
    }

    #[test]
    fn recent_and_favorite_flags_persist() {
        let mut c = db();
        let id = create_session(&mut c, &draft("s", None)).unwrap();
        assert!(load_catalog(&c).unwrap().recent(5).is_empty());
        record_opened(&mut c, std::slice::from_ref(&id)).unwrap();
        set_favorite(&mut c, &id, true).unwrap();
        let catalog = load_catalog(&c).unwrap();
        assert_eq!(catalog.recent(5).len(), 1);
        assert_eq!(catalog.favorites().len(), 1);
    }

    #[test]
    fn migrations_are_idempotent_and_refuse_newer_databases() {
        let dir = std::env::temp_dir().join(format!("termora-test-{}", std::process::id()));
        let path = dir.join("sessions.db");
        let _ = std::fs::remove_dir_all(&dir);
        {
            let mut c = open(&path).unwrap();
            create_session(&mut c, &draft("kept", None)).unwrap();
        }
        {
            // Reopening keeps the data and does not re-run migrations.
            let c = open(&path).unwrap();
            assert_eq!(load_catalog(&c).unwrap().sessions.len(), 1);
            let version: i64 = c
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(version as usize, MIGRATIONS.len());
            c.pragma_update(None, "user_version", MIGRATIONS.len() as i64 + 1)
                .unwrap();
        }
        let err = open(&path).unwrap_err();
        assert!(matches!(err, StoreError::Unavailable(_)), "{err:?}");
        // The newer database is left untouched.
        let c = Connection::open(&path).unwrap();
        let count: i64 = c
            .query_row("SELECT count(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);

        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
