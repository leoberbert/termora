// SPDX-License-Identifier: GPL-3.0-only

//! Session catalog: persistent configuration of local and SSH sessions.
//!
//! A *session* is saved configuration, not a running terminal. This module and
//! [`store`] do not depend on the UI toolkit; [`panel`] is the only user of Iced.

use crate::connections::ssh::{Client, SshTarget};
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    path::PathBuf,
};

mod backup;
mod export_view;
mod foreign_secrets;
mod import_view;
pub mod interchange;
pub mod panel;
pub mod sftp_view;
pub mod store;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Folder {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
}

/// How a session connects. Local sessions use `command` and `working_directory`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum Protocol {
    #[default]
    Local,
    Ssh(SshTarget),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Session {
    pub id: String,
    pub folder_id: Option<String>,
    pub name: String,
    pub description: String,
    pub favorite: bool,
    pub command: String,
    pub working_directory: String,
    pub tags: Vec<String>,
    pub last_opened_at: Option<i64>,
    pub protocol: Protocol,
    /// A secret for this session is stored in the system keyring.
    pub credential: bool,
    /// SSH port forwardings, canonical `L/R/D` specs (see `connections::tunnels`).
    pub tunnels: String,
}

/// User-editable fields of a session.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SessionDraft {
    pub folder_id: Option<String>,
    pub name: String,
    pub description: String,
    pub favorite: bool,
    pub command: String,
    pub working_directory: String,
    pub tags: Vec<String>,
    pub protocol: Protocol,
    pub tunnels: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Catalog {
    pub folders: Vec<Folder>,
    pub sessions: Vec<Session>,
    /// Most recent first, bounded.
    pub history: Vec<HistoryEntry>,
    pub workspaces: Vec<Workspace>,
    /// Local dates (`YYYY-MM-DD`) when the catalog was read.
    pub today: String,
    pub yesterday: String,
}

/// One finished connection attempt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryEntry {
    /// `None` once the session was deleted.
    pub session_id: Option<String>,
    pub session_name: String,
    pub target: String,
    /// Unix seconds.
    pub started_at: i64,
    pub duration_ms: i64,
    pub connected_ms: Option<i64>,
    /// `closed`, `failed`, `lost`, `killed` or `cancelled`.
    pub outcome: String,
    pub exit_code: Option<i32>,
    /// Local date and time of `started_at`, filled when loading.
    pub when: String,
}

/// Saved set of sessions to open together, in tab order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub session_ids: Vec<String>,
}

/// Marks a tab opened from a saved session (stored as tab data).
#[derive(Clone, Debug)]
pub struct OpenedSession(pub String);

/// What to start for a session; consumed by the terminal layer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchSpec {
    pub session_id: String,
    pub name: String,
    /// Name the user gave to the tab this one duplicates.
    pub tab_name: Option<String>,
    /// Open the file manager too, once connected.
    pub files: bool,
    /// Comes from a connection to production, even if the session is no
    /// longer marked so.
    pub production: bool,
    pub kind: LaunchKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LaunchKind {
    Local {
        program: Option<(String, Vec<String>)>,
        working_directory: Option<PathBuf>,
    },
    Ssh {
        target: SshTarget,
        credential: bool,
        client: Client,
    },
}

impl LaunchSpec {
    /// The same session with another OpenSSH program; local ones stay as is.
    pub fn with_client(mut self, wanted: Client) -> Self {
        if let LaunchKind::Ssh { client, .. } = &mut self.kind {
            *client = wanted;
        }
        self
    }

    pub fn client(&self) -> Client {
        match self.kind {
            LaunchKind::Ssh { client, .. } => client,
            LaunchKind::Local { .. } => Client::Shell,
        }
    }
}

impl Session {
    pub fn launch_spec(&self) -> LaunchSpec {
        let kind = match &self.protocol {
            Protocol::Local => LaunchKind::Local {
                program: parse_command(&self.command).filter(|(program, _)| !program.is_empty()),
                working_directory: (!self.working_directory.is_empty())
                    .then(|| PathBuf::from(&self.working_directory)),
            },
            Protocol::Ssh(target) => LaunchKind::Ssh {
                target: target.clone(),
                credential: self.credential,
                client: Client::Shell,
            },
        };
        LaunchSpec {
            session_id: self.id.clone(),
            name: self.name.clone(),
            tab_name: None,
            files: false,
            production: false,
            kind,
        }
    }
}

/// Splits a command line like a POSIX shell. `None` for unbalanced quotes;
/// `Some(("", []))` for an empty line.
pub fn parse_command(command: &str) -> Option<(String, Vec<String>)> {
    let mut parts = shlex::split(command)?;
    if parts.is_empty() {
        return Some((String::new(), Vec::new()));
    }
    let program = parts.remove(0);
    Some((program, parts))
}

/// Case-insensitive ordering that keeps digits natural enough for host-like names.
pub fn name_order(a: &str, b: &str) -> Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

/// An entry kept in folders and shown in a tree.
pub trait Leaf {
    fn id(&self) -> &str;
    fn folder_id(&self) -> Option<&str>;
    fn name(&self) -> &str;
    fn favorite(&self) -> bool;
    /// Whether it matches a lowercase, non-empty search.
    fn matches(&self, query: &str) -> bool;
}

impl Leaf for Session {
    fn id(&self) -> &str {
        &self.id
    }

    fn folder_id(&self) -> Option<&str> {
        self.folder_id.as_deref()
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn favorite(&self) -> bool {
        self.favorite
    }

    fn matches(&self, query: &str) -> bool {
        let contains = |text: &str| text.to_lowercase().contains(query);
        contains(&self.name)
            || contains(&self.description)
            || contains(&self.command)
            || matches!(&self.protocol, Protocol::Ssh(t)
                if contains(&t.host) || contains(&t.user))
            || self.tags.iter().any(|t| contains(t))
    }
}

struct RowContext<'a, T> {
    filtering: bool,
    expanded: &'a HashSet<String>,
    counts: &'a HashMap<&'a str, usize>,
    child_folders: &'a HashMap<Option<&'a str>, Vec<&'a Folder>>,
    child_items: &'a HashMap<Option<&'a str>, Vec<&'a T>>,
    limit: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Row {
    Folder {
        id: String,
        depth: usize,
        name: String,
        expanded: bool,
        items: usize,
    },
    Item {
        id: String,
        depth: usize,
        name: String,
        favorite: bool,
    },
}

impl Catalog {
    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn folder_path(&self, id: Option<&str>) -> String {
        folder_path(&self.folders, id)
    }

    pub fn folder_subtree(&self, folder: &str) -> HashSet<String> {
        folder_subtree(&self.folders, folder)
    }

    pub fn sessions_in_subtree(&self, folder: &str) -> Vec<&Session> {
        let subtree = self.folder_subtree(folder);
        let mut sessions: Vec<_> = self
            .sessions
            .iter()
            .filter(|s| s.folder_id.as_ref().is_some_and(|f| subtree.contains(f)))
            .collect();
        sessions.sort_by(|a, b| {
            name_order(
                &self.folder_path(a.folder_id.as_deref()),
                &self.folder_path(b.folder_id.as_deref()),
            )
            .then_with(|| name_order(&a.name, &b.name))
        });
        sessions
    }

    pub fn favorites(&self) -> Vec<&Session> {
        let mut list: Vec<_> = self.sessions.iter().filter(|s| s.favorite).collect();
        list.sort_by(|a, b| name_order(&a.name, &b.name));
        list
    }

    pub fn recent(&self, limit: usize) -> Vec<&Session> {
        let mut list: Vec<_> = self
            .sessions
            .iter()
            .filter(|s| s.last_opened_at.is_some())
            .collect();
        list.sort_by(|a, b| {
            b.last_opened_at
                .cmp(&a.last_opened_at)
                .then_with(|| name_order(&a.name, &b.name))
        });
        list.truncate(limit);
        list
    }

    /// Visible rows of the session tree; see [`tree_rows`].
    pub fn rows(&self, filter: &str, expanded: &HashSet<String>) -> Vec<Row> {
        tree_rows(&self.folders, &self.sessions, filter, expanded)
    }
}

/// `Parent/Child` path of a folder, empty for the root.
pub fn folder_path(folders: &[Folder], id: Option<&str>) -> String {
    let mut names = Vec::new();
    let mut current = id;
    // The depth bound keeps a corrupted parent cycle from hanging the UI.
    for _ in 0..=folders.len() {
        let Some(folder) = current.and_then(|id| folders.iter().find(|f| f.id == id)) else {
            break;
        };
        names.push(folder.name.as_str());
        current = folder.parent_id.as_deref();
    }
    names.reverse();
    names.join("/")
}

/// `folder` plus every folder below it.
pub fn folder_subtree(folders: &[Folder], folder: &str) -> HashSet<String> {
    let mut found = HashSet::from([folder.to_string()]);
    loop {
        let before = found.len();
        for f in folders {
            if f.parent_id.as_ref().is_some_and(|p| found.contains(p)) {
                found.insert(f.id.clone());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// Flattens the tree into visible rows.
///
/// With a non-empty `filter`, every folder holding a match is shown expanded
/// and `expanded` is ignored, so clearing the filter restores the original state.
/// Runs in O(folders + items) plus sorting; callers should cache the result.
pub fn tree_rows<T: Leaf>(
    folders: &[Folder],
    items: &[T],
    filter: &str,
    expanded: &HashSet<String>,
) -> Vec<Row> {
    let query = filter.trim().to_lowercase();
    let filtering = !query.is_empty();
    let by_id: HashMap<&str, &Folder> = folders.iter().map(|f| (f.id.as_str(), f)).collect();
    // Ancestor chain of a folder, bounded so a corrupted cycle cannot hang.
    let ancestors = |start: Option<&str>| {
        let mut chain = Vec::new();
        let mut current = start;
        while let Some(folder) = current.and_then(|id| by_id.get(id)) {
            if chain.len() > folders.len() {
                break;
            }
            chain.push(folder.id.as_str());
            current = folder.parent_id.as_deref();
        }
        chain
    };

    // Lowercased folder paths, only needed while filtering.
    let folder_paths: HashMap<&str, String> = if filtering {
        folders
            .iter()
            .map(|f| {
                let mut names: Vec<&str> = ancestors(Some(&f.id))
                    .iter()
                    .filter_map(|id| by_id.get(id).map(|f| f.name.as_str()))
                    .collect();
                names.reverse();
                (f.id.as_str(), names.join("/").to_lowercase())
            })
            .collect()
    } else {
        HashMap::new()
    };

    let mut counts: HashMap<&str, usize> = HashMap::with_capacity(folders.len());
    let mut visible_folders: HashSet<&str> = HashSet::new();
    let mut child_items: HashMap<Option<&str>, Vec<&T>> = HashMap::new();
    for item in items {
        let chain = ancestors(item.folder_id());
        for id in &chain {
            *counts.entry(id).or_default() += 1;
        }
        if filtering {
            let hit = item.matches(&query)
                || item
                    .folder_id()
                    .and_then(|id| folder_paths.get(id))
                    .is_some_and(|path| path.contains(&query));
            if !hit {
                continue;
            }
            visible_folders.extend(chain);
        }
        child_items.entry(item.folder_id()).or_default().push(item);
    }
    if filtering {
        for (id, path) in &folder_paths {
            if path.contains(&query) {
                visible_folders.insert(id);
            }
        }
    }

    let mut child_folders: HashMap<Option<&str>, Vec<&Folder>> = HashMap::new();
    for folder in folders {
        if filtering && !visible_folders.contains(folder.id.as_str()) {
            continue;
        }
        child_folders
            .entry(folder.parent_id.as_deref())
            .or_default()
            .push(folder);
    }
    for list in child_folders.values_mut() {
        list.sort_by(|a, b| name_order(&a.name, &b.name));
    }
    for list in child_items.values_mut() {
        list.sort_by(|a, b| name_order(a.name(), b.name()));
    }

    let ctx = RowContext {
        filtering,
        expanded,
        counts: &counts,
        child_folders: &child_folders,
        child_items: &child_items,
        limit: folders.len(),
    };
    let mut rows = Vec::new();
    push_rows(None, 0, &ctx, &mut rows);
    rows
}

fn push_rows<T: Leaf>(
    parent: Option<&str>,
    depth: usize,
    ctx: &RowContext<'_, T>,
    rows: &mut Vec<Row>,
) {
    if depth > ctx.limit {
        return;
    }
    for folder in ctx.child_folders.get(&parent).into_iter().flatten() {
        let is_expanded = ctx.filtering || ctx.expanded.contains(&folder.id);
        rows.push(Row::Folder {
            id: folder.id.clone(),
            depth,
            name: folder.name.clone(),
            expanded: is_expanded,
            items: ctx.counts.get(folder.id.as_str()).copied().unwrap_or(0),
        });
        if is_expanded {
            push_rows(Some(&folder.id), depth + 1, ctx, rows);
        }
    }
    for item in ctx.child_items.get(&parent).into_iter().flatten() {
        rows.push(Row::Item {
            id: item.id().to_string(),
            depth,
            name: item.name().to_string(),
            favorite: item.favorite(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, folder: Option<&str>, name: &str) -> Session {
        Session {
            id: id.into(),
            folder_id: folder.map(Into::into),
            name: name.into(),
            description: String::new(),
            favorite: false,
            command: String::new(),
            working_directory: String::new(),
            tags: Vec::new(),
            last_opened_at: None,
            protocol: Protocol::Local,
            credential: false,
            tunnels: String::new(),
        }
    }

    fn folder(id: &str, parent: Option<&str>, name: &str) -> Folder {
        Folder {
            id: id.into(),
            parent_id: parent.map(Into::into),
            name: name.into(),
        }
    }

    fn sample() -> Catalog {
        let mut db = session("s3", Some("b"), "db-prod");
        db.tags = vec!["postgres".into()];
        Catalog {
            folders: vec![
                folder("a", None, "Production"),
                folder("b", Some("a"), "Databases"),
                folder("c", None, "Cloud"),
            ],
            sessions: vec![
                session("s1", Some("a"), "web-prod-01"),
                session("s2", None, "Local"),
                db,
            ],
            ..Catalog::default()
        }
    }

    #[test]
    fn tree_respects_expansion_and_orders_folders_first() {
        let catalog = sample();
        let collapsed = catalog.rows("", &HashSet::new());
        let ids: Vec<_> = collapsed
            .iter()
            .map(|r| match r {
                Row::Folder { id, .. } | Row::Item { id, .. } => id.as_str(),
            })
            .collect();
        assert_eq!(ids, ["c", "a", "s2"]);

        let open = catalog.rows("", &HashSet::from(["a".to_string(), "b".to_string()]));
        assert_eq!(open.len(), 6);
        assert!(matches!(&open[3], Row::Item { id, depth: 2, .. } if id == "s3"));
    }

    #[test]
    fn filter_expands_ancestors_and_hides_unrelated_folders() {
        let catalog = sample();
        let rows = catalog.rows("postgres", &HashSet::new());
        let ids: Vec<_> = rows
            .iter()
            .map(|r| match r {
                Row::Folder { id, .. } | Row::Item { id, .. } => id.as_str(),
            })
            .collect();
        assert_eq!(ids, ["a", "b", "s3"]);
        // Folder-name matches show the folder's contents.
        assert_eq!(catalog.rows("databases", &HashSet::new()).len(), 3);
        assert!(
            catalog
                .rows("nothing-like-this", &HashSet::new())
                .is_empty()
        );
    }

    #[test]
    fn folder_path_survives_parent_cycles() {
        let catalog = Catalog {
            folders: vec![folder("a", Some("b"), "A"), folder("b", Some("a"), "B")],
            ..Catalog::default()
        };
        let _ = catalog.folder_path(Some("a"));
        assert!(catalog.rows("", &HashSet::new()).is_empty());
    }

    /// Micro-benchmark for the per-frame tree computation.
    /// Run with `cargo test --release perf_ -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn perf_rows_large_catalog() {
        let folders: Vec<Folder> = (0..200)
            .map(|i| {
                let parent = (i % 5 != 0).then(|| format!("f{}", i / 5 * 5));
                folder(
                    &format!("f{i}"),
                    parent.as_deref(),
                    &format!("Folder {i:03}"),
                )
            })
            .collect();
        let sessions = (0..10_000)
            .map(|i| {
                let mut s = session(
                    &format!("s{i}"),
                    Some(&format!("f{}", i % 200)),
                    &format!("host-{i:05}"),
                );
                s.tags = vec![format!("tag{}", i % 13)];
                s
            })
            .collect();
        let catalog = Catalog {
            folders,
            sessions,
            ..Catalog::default()
        };
        let expanded: HashSet<String> = (0..200).step_by(10).map(|i| format!("f{i}")).collect();
        for (label, filter) in [("collapsed", ""), ("filter", "tag7"), ("no match", "zzz")] {
            let runs = 20;
            let start = std::time::Instant::now();
            let mut n = 0;
            for _ in 0..runs {
                n = catalog.rows(filter, &expanded).len();
            }
            println!(
                "rows[{label}] 10k sessions/200 folders: {:?} per call, {n} rows",
                start.elapsed() / runs
            );
        }
    }

    #[test]
    fn commands_are_split_like_a_shell() {
        assert_eq!(
            parse_command("htop -d 5"),
            Some(("htop".into(), vec!["-d".into(), "5".into()]))
        );
        assert_eq!(
            parse_command("sh -c 'echo hi there'"),
            Some(("sh".into(), vec!["-c".into(), "echo hi there".into()]))
        );
        assert_eq!(parse_command("echo 'unterminated"), None);
        let mut s = session("x", None, "x");
        assert!(matches!(
            s.launch_spec().kind,
            LaunchKind::Local { program: None, .. }
        ));
        s.command = "top".into();
        s.working_directory = "/tmp".into();
        assert_eq!(
            s.launch_spec().kind,
            LaunchKind::Local {
                program: Some(("top".into(), Vec::new())),
                working_directory: Some(PathBuf::from("/tmp")),
            }
        );
    }

    #[test]
    fn ssh_sessions_launch_ssh_and_are_found_by_host() {
        let mut catalog = sample();
        let target = SshTarget {
            host: "bastion.example.org".into(),
            user: "ops".into(),
            ..SshTarget::default()
        };
        catalog.sessions[1].protocol = Protocol::Ssh(target.clone());
        catalog.sessions[1].command = "ignored for ssh".into();
        catalog.sessions[1].credential = true;
        assert_eq!(
            catalog.sessions[1].launch_spec().kind,
            LaunchKind::Ssh {
                target,
                credential: true,
                client: Client::Shell,
            }
        );
        assert_eq!(catalog.rows("bastion", &HashSet::new()).len(), 1);
    }
}
