// SPDX-License-Identifier: GPL-3.0-only

//! Import and export of the session catalog.
//!
//! Exports and backups never contain secrets: only the session settings.
//! Passwords found in foreign formats are kept apart from the settings, closed
//! as they were (see [`foreign_secrets`](super::foreign_secrets)). Nothing imported is executed. Every import lands in a new folder,
//! so it cannot overwrite or rename existing sessions.

use super::{Catalog, Protocol, SessionDraft, foreign_secrets::Found};
use crate::connections::{
    ssh::{AuthMethod, SshTarget},
    ssh_config,
};
use crate::fl;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FORMAT: &str = "termora-sessions";
pub const VERSION: u32 = 1;
/// How the description of a session imported from OpenSSH starts.
pub const OPENSSH_ORIGIN: &str = "ssh_config: ";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImportedSession {
    /// Folder path below the import folder.
    pub folder: Vec<String>,
    pub draft: SessionDraft,
    /// Never part of the draft, which goes to the database.
    pub secret: Option<Found>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImportPlan {
    /// Empty folders to recreate (folders holding sessions are implied).
    pub folders: Vec<Vec<String>>,
    pub sessions: Vec<ImportedSession>,
    /// Human-readable reasons for entries that were not imported.
    pub skipped: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    #[serde(default)]
    folders: Vec<Vec<String>>,
    sessions: Vec<FileSession>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct FileSession {
    folder: Vec<String>,
    name: String,
    description: String,
    favorite: bool,
    tags: Vec<String>,
    protocol: String,
    command: String,
    working_directory: String,
    host: String,
    port: Option<u16>,
    user: String,
    auth: String,
    identity_file: String,
    proxy_jump: String,
    keepalive: Option<u32>,
    connect_timeout: Option<u32>,
    tunnels: String,
}

/// Every session and folder as JSON. Keyring secrets are not included.
pub fn export(catalog: &Catalog) -> String {
    let path = |id: Option<&str>| -> Vec<String> {
        let path = catalog.folder_path(id);
        if path.is_empty() {
            Vec::new()
        } else {
            path.split('/').map(str::to_string).collect()
        }
    };
    let mut sessions: Vec<FileSession> = catalog
        .sessions
        .iter()
        .map(|s| {
            let mut f = FileSession {
                folder: path(s.folder_id.as_deref()),
                name: s.name.clone(),
                description: s.description.clone(),
                favorite: s.favorite,
                tags: s.tags.clone(),
                protocol: "local".into(),
                command: s.command.clone(),
                working_directory: s.working_directory.clone(),
                ..FileSession::default()
            };
            if let Protocol::Ssh(t) = &s.protocol {
                f.protocol = "ssh".into();
                f.host = t.host.clone();
                f.port = t.port;
                f.user = t.user.clone();
                f.auth = t.auth.as_str().into();
                f.identity_file = t.identity_file.clone();
                f.proxy_jump = t.proxy_jump.clone();
                f.keepalive = t.keepalive;
                f.connect_timeout = t.connect_timeout;
                f.tunnels = s.tunnels.clone();
            }
            f
        })
        .collect();
    sessions.sort_by(|a, b| (&a.folder, &a.name).cmp(&(&b.folder, &b.name)));
    let mut folders: Vec<Vec<String>> = catalog.folders.iter().map(|f| path(Some(&f.id))).collect();
    folders.sort();
    serde_json::to_string_pretty(&File {
        format: FORMAT.into(),
        version: VERSION,
        folders,
        sessions,
    })
    .unwrap_or_default()
}

/// Reads a Termora export or backup.
pub fn parse_termora(text: &str) -> Result<ImportPlan, String> {
    let file: File = serde_json::from_str(text).map_err(|_| fl!("import-not-termora"))?;
    if file.format != FORMAT {
        return Err(fl!("import-not-termora"));
    }
    if file.version > VERSION {
        return Err(fl!("import-newer", version = file.version));
    }
    let mut plan = ImportPlan {
        folders: file.folders,
        ..ImportPlan::default()
    };
    for s in file.sessions {
        let protocol = match s.protocol.as_str() {
            "ssh" => Protocol::Ssh(SshTarget {
                host: s.host,
                port: s.port,
                user: s.user,
                auth: AuthMethod::parse(&s.auth),
                identity_file: s.identity_file,
                proxy_jump: s.proxy_jump,
                keepalive: s.keepalive,
                connect_timeout: s.connect_timeout,
            }),
            "local" => Protocol::Local,
            other => {
                plan.skipped.push(format!(
                    "{}: {}",
                    s.name,
                    fl!("import-unsupported", kind = other)
                ));
                continue;
            }
        };
        plan.sessions.push(ImportedSession {
            folder: s.folder,
            draft: SessionDraft {
                folder_id: None,
                name: s.name,
                description: s.description,
                favorite: s.favorite,
                command: s.command,
                working_directory: s.working_directory,
                tags: s.tags,
                protocol,
                tunnels: s.tunnels,
            },
            secret: None,
        });
    }
    Ok(plan)
}

fn ssh_session(
    name: &str,
    folder: Vec<String>,
    target: SshTarget,
    description: String,
) -> ImportedSession {
    ImportedSession {
        folder,
        draft: SessionDraft {
            name: name.to_string(),
            description,
            protocol: Protocol::Ssh(target),
            ..SessionDraft::default()
        },
        secret: None,
    }
}

/// Reads `~/.ssh/config`-style text: one session per concrete `Host` alias.
///
/// The session connects to the alias itself, so OpenSSH keeps applying the
/// user's configuration (HostName, IdentityFile, ProxyCommand...); the
/// resolved host name is only shown in the description.
pub fn parse_openssh(text: &str) -> ImportPlan {
    let mut plan = ImportPlan::default();
    let mut aliases: Vec<String> = Vec::new();
    let mut host_name: Option<String> = None;
    let flush =
        |aliases: &mut Vec<String>, host_name: &mut Option<String>, plan: &mut ImportPlan| {
            for alias in aliases.drain(..) {
                let description = host_name
                    .as_ref()
                    .map(|h| format!("{OPENSSH_ORIGIN}{h}"))
                    .unwrap_or_default();
                plan.sessions.push(ssh_session(
                    &alias,
                    Vec::new(),
                    SshTarget {
                        host: alias.clone(),
                        ..SshTarget::default()
                    },
                    description,
                ));
            }
            *host_name = None;
        };
    for (key, value) in text.lines().filter_map(ssh_config::directive) {
        match key.to_ascii_lowercase().as_str() {
            "host" => {
                flush(&mut aliases, &mut host_name, &mut plan);
                for pattern in value.split_whitespace() {
                    if pattern.contains(['*', '?', '!']) {
                        plan.skipped
                            .push(format!("Host {pattern}: {}", fl!("import-pattern")));
                    } else {
                        aliases.push(pattern.to_string());
                    }
                }
            }
            "match" => {
                flush(&mut aliases, &mut host_name, &mut plan);
                plan.skipped.push(format!("Match: {}", fl!("import-match")));
            }
            "include" => plan
                .skipped
                .push(format!("Include {value}: {}", fl!("import-include"))),
            "hostname" => host_name = Some(value.to_string()),
            _ => {}
        }
    }
    flush(&mut aliases, &mut host_name, &mut plan);
    plan
}

/// Reads a Zash Terminal `sessions.json`.
pub fn parse_zash(text: &str) -> Result<ImportPlan, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|_| fl!("import-not-zash"))?;
    let split = |path: &str| -> Vec<String> {
        path.split('/')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect()
    };
    let string = |v: &serde_json::Value, key: &str| {
        v.get(key)
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string()
    };
    let mut plan = ImportPlan::default();
    for folder in value
        .get("folders")
        .and_then(|f| f.as_array())
        .into_iter()
        .flatten()
    {
        plan.folders.push(split(&string(folder, "path")));
    }
    let Some(sessions) = value.get("sessions").and_then(|s| s.as_array()) else {
        return Err(fl!("import-not-zash"));
    };
    for s in sessions {
        let name = string(s, "name");
        let folder = split(&string(s, "folder_path"));
        let favorite = s.get("favorite").and_then(|f| f.as_bool()).unwrap_or(false);
        let protocol = match string(s, "session_type").as_str() {
            "local" => Protocol::Local,
            "ssh" | "" => {
                let port = s
                    .get("port")
                    .and_then(|p| p.as_u64())
                    .and_then(|p| u16::try_from(p).ok())
                    .filter(|p| *p != 22);
                let identity_file = if string(s, "auth_type") == "key" {
                    string(s, "auth_value")
                } else {
                    String::new()
                };
                Protocol::Ssh(SshTarget {
                    host: string(s, "host"),
                    port,
                    user: string(s, "user"),
                    auth: if string(s, "auth_type") == "password" {
                        AuthMethod::Password
                    } else {
                        AuthMethod::Auto
                    },
                    identity_file,
                    proxy_jump: string(s, "proxy_jump"),
                    ..SshTarget::default()
                })
            }
            other => {
                plan.skipped.push(format!(
                    "{name}: {}",
                    fl!("import-unsupported", kind = other)
                ));
                continue;
            }
        };
        let secret = matches!(
            &protocol,
            Protocol::Ssh(target) if target.auth == AuthMethod::Password
        )
        .then(|| match string(s, "auth_value") {
            value if value.is_empty() => Some(Found::ZashKeyring),
            value if value.starts_with("02:") => Found::password_v2(&value),
            value => Some(Found::Plain(value.into())),
        })
        .flatten();
        let mut tunnels = Vec::new();
        for t in s
            .get("port_forwardings")
            .and_then(|p| p.as_array())
            .into_iter()
            .flatten()
        {
            let local_host = string(t, "local_host");
            let local_host = if local_host.is_empty() || local_host == "localhost" {
                "127.0.0.1".to_string()
            } else {
                local_host
            };
            let remote_host = match string(t, "remote_host") {
                h if h.is_empty() => "localhost".to_string(),
                h => h,
            };
            let port = |key: &str| t.get(key).and_then(|p| p.as_u64()).unwrap_or(0);
            tunnels.push(format!(
                "L {local_host}:{}:{remote_host}:{}",
                port("local_port"),
                port("remote_port")
            ));
        }
        let command = if matches!(protocol, Protocol::Local) {
            string(s, "local_startup_command")
        } else {
            String::new()
        };
        let working_directory = if matches!(protocol, Protocol::Local) {
            string(s, "local_working_directory")
        } else {
            String::new()
        };
        plan.sessions.push(ImportedSession {
            folder,
            draft: SessionDraft {
                name,
                favorite,
                command,
                working_directory,
                protocol,
                tunnels: tunnels.join(", "),
                ..SessionDraft::default()
            },
            secret,
        });
    }
    Ok(plan)
}

/// Reads one SecureCRT session file (`S:"Hostname"=...`). Its password,
/// if any, stays closed.
fn parse_securecrt_file(text: &str) -> Result<(SshTarget, Option<Found>), String> {
    let mut secret = None;
    let mut target = SshTarget::default();
    let mut protocol = String::new();
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "S:\"Hostname\"" => target.host = value.trim().to_string(),
            "S:\"Username\"" => target.user = value.trim().to_string(),
            "S:\"Protocol Name\"" => protocol = value.trim().to_string(),
            // The format before "Password V2", which takes its place.
            "S:\"Password\"" if secret.is_none() && !value.trim().is_empty() => {
                secret = Some(Found::Unsupported);
            }
            "S:\"Password V2\"" => secret = Found::password_v2(value).or(secret),
            "D:\"[SSH2] Port\"" => {
                target.port = u16::from_str_radix(value.trim(), 16)
                    .ok()
                    .filter(|p| *p != 22 && *p != 0);
            }
            _ => {}
        }
    }
    if !protocol.is_empty() && !protocol.eq_ignore_ascii_case("SSH2") {
        return Err(fl!("import-unsupported", kind = protocol));
    }
    if target.host.is_empty() {
        return Err(fl!("import-no-host"));
    }
    Ok((target, secret))
}

/// Reads a SecureCRT `Sessions` directory; subdirectories become folders.
pub fn parse_securecrt(dir: &Path) -> Result<ImportPlan, String> {
    fn walk(
        dir: &Path,
        folder: &[String],
        plan: &mut ImportPlan,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 32 {
            return Ok(());
        }
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .flatten()
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                let mut sub = folder.to_vec();
                sub.push(name);
                plan.folders.push(sub.clone());
                walk(&path, &sub, plan, depth + 1)?;
            } else if let Some(stem) = name.strip_suffix(".ini")
                && !name.starts_with("__")
                && stem != "Default"
            {
                let text = std::fs::read(&path)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                match parse_securecrt_file(&text) {
                    Ok((target, secret)) => plan.sessions.push(ImportedSession {
                        secret,
                        ..ssh_session(stem, folder.to_vec(), target, String::new())
                    }),
                    Err(reason) => plan.skipped.push(format!("{stem}: {reason}")),
                }
            }
        }
        Ok(())
    }
    let mut plan = ImportPlan::default();
    walk(dir, &[], &mut plan, 0)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::{Folder, Session};

    #[test]
    fn export_has_no_secret_reference_and_roundtrips() {
        let catalog = Catalog {
            folders: vec![Folder {
                id: "f".into(),
                parent_id: None,
                name: "Prod".into(),
            }],
            sessions: vec![Session {
                id: "s".into(),
                folder_id: Some("f".into()),
                name: "db".into(),
                description: "main".into(),
                favorite: true,
                command: String::new(),
                working_directory: String::new(),
                tags: vec!["pg".into()],
                last_opened_at: Some(5),
                protocol: Protocol::Ssh(SshTarget {
                    host: "db.example".into(),
                    port: Some(2222),
                    user: "ops".into(),
                    auth: AuthMethod::PublicKey,
                    ..SshTarget::default()
                }),
                credential: true,
                tunnels: "L 127.0.0.1:5433:localhost:5432".into(),
            }],
            ..Catalog::default()
        };
        let json = export(&catalog);
        assert!(!json.contains("credential") && !json.contains("\"id\""));
        let plan = parse_termora(&json).unwrap();
        assert_eq!(plan.folders, [vec!["Prod".to_string()]]);
        let s = &plan.sessions[0];
        assert_eq!(s.folder, ["Prod"]);
        assert_eq!(s.draft.protocol, catalog.sessions[0].protocol);
        assert_eq!(s.draft.tunnels, catalog.sessions[0].tunnels);
        assert!(s.draft.favorite);
        let newer = json.replace("\"version\": 1", "\"version\": 9");
        assert!(parse_termora(&newer).is_err());
    }

    #[test]
    fn openssh_config_imports_concrete_aliases_only() {
        let plan = parse_openssh(
            "Include ~/.ssh/conf.d/*\nHost *\n  User x\nHost web web2\n  HostName 10.0.0.5\n  Port 2222\nHost db\n  Hostname=db.internal\nMatch host foo\n  User y\n",
        );
        let hosts: Vec<_> = plan
            .sessions
            .iter()
            .map(|s| match &s.draft.protocol {
                Protocol::Ssh(t) => (t.host.as_str(), s.draft.description.as_str()),
                Protocol::Local => unreachable!(),
            })
            .collect();
        assert_eq!(
            hosts,
            [
                ("web", "ssh_config: 10.0.0.5"),
                ("web2", "ssh_config: 10.0.0.5"),
                ("db", "ssh_config: db.internal")
            ]
        );
        assert_eq!(plan.skipped.len(), 3);
    }

    #[test]
    fn zash_sessions_keep_folders_and_passwords_apart() {
        let plan = parse_zash(
            r#"{"folders":[{"path":"/Prod/Empty"}],"sessions":[
            {"name":"web","session_type":"ssh","host":"10.0.0.1","user":"root","port":22,
             "auth_type":"password","auth_value":"hunter2","folder_path":"/Prod","favorite":true,
             "port_forwardings":[{"local_host":"localhost","local_port":8080,"remote_host":"","remote_port":80}]},
            {"name":"key","host":"h","port":2200,"auth_type":"key","auth_value":"/k/id"},
            {"name":"sh","session_type":"local","local_startup_command":"htop"},
            {"name":"tty","session_type":"serial"}]}"#,
        )
        .unwrap();
        assert!(!format!("{plan:?}").contains("hunter2"));
        assert_eq!(
            plan.sessions[0].secret,
            Some(Found::Plain("hunter2".into()))
        );
        assert_eq!(plan.sessions[1].secret, None, "a key path is no password");
        assert_eq!(plan.sessions[0].folder, ["Prod"]);
        assert_eq!(
            plan.sessions[0].draft.tunnels,
            "L 127.0.0.1:8080:localhost:80"
        );
        let ssh = |index: usize| match &plan.sessions[index].draft.protocol {
            Protocol::Ssh(target) => target,
            Protocol::Local => panic!(),
        };
        assert_eq!(ssh(0).auth, AuthMethod::Password);
        let key = ssh(1);
        assert_eq!(key.auth, AuthMethod::Auto);
        assert_eq!(
            (key.port, key.identity_file.as_str()),
            (Some(2200), "/k/id")
        );
        assert_eq!(plan.sessions[2].draft.command, "htop");
        assert_eq!(plan.skipped.len(), 1);
    }

    #[test]
    fn securecrt_reads_hosts_folders_and_closed_passwords() {
        let dir = std::env::temp_dir().join(format!("termora-crt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Prod/DB")).unwrap();
        std::fs::write(dir.join("__FolderData__.ini"), "x").unwrap();
        std::fs::write(
            dir.join("Prod/DB/pg01.ini"),
            "\u{feff}S:\"Protocol Name\"=SSH2\nS:\"Hostname\"=10.1.1.1\nS:\"Username\"=dba\nD:\"[SSH2] Port\"=000008ae\nS:\"Password V2\"=02:abcdef\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Prod/old.ini"),
            "S:\"Protocol Name\"=Telnet\nS:\"Hostname\"=x\n",
        )
        .unwrap();
        let plan = parse_securecrt(&dir).unwrap();
        assert_eq!(plan.sessions.len(), 1);
        assert_eq!(plan.sessions[0].folder, ["Prod", "DB"]);
        let Protocol::Ssh(t) = &plan.sessions[0].draft.protocol else {
            panic!()
        };
        assert_eq!(
            (t.host.as_str(), t.user.as_str(), t.port),
            ("10.1.1.1", "dba", Some(2222))
        );
        assert_eq!(
            plan.sessions[0].secret,
            Some(Found::Encrypted("abcdef".into()))
        );
        assert!(!format!("{plan:?}").contains("abcdef"));
        assert_eq!(plan.skipped.len(), 1);
        assert!(plan.skipped[0].starts_with("old: ") && plan.skipped[0].contains("Telnet"));
        std::fs::remove_dir_all(&dir).unwrap();

        let secret = |lines: &str| {
            let text = format!("S:\"Hostname\"=h\n{lines}");
            parse_securecrt_file(&text).unwrap().1
        };
        let v2 = Some(Found::Encrypted("abcdef".into()));
        let old = "S:\"Password\"=u0123\n";
        let new = "S:\"Password V2\"=02:abcdef\n";
        assert_eq!(secret(&format!("{old}{new}")), v2);
        assert_eq!(secret(&format!("{new}{old}")), v2);
        assert_eq!(
            secret(&format!("{old}S:\"Password V2\"=\n")),
            Some(Found::Unsupported)
        );
        assert_eq!(secret("S:\"Password\"=\nS:\"Password V2\"=\n"), None);
    }
}
