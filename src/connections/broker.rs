// SPDX-License-Identifier: GPL-3.0-only

//! Local socket through which OpenSSH helpers talk back to the app.
//!
//! `ssh` runs `termora --ssh-established` as its `LocalCommand` once a
//! connection is authenticated, and `termora` as `SSH_ASKPASS` when the session
//! has a stored secret. Both reach this socket with the per-connection token
//! from their environment. Nothing read from the terminal output is trusted.
//!
//! The socket lives in a `0700` directory under `$XDG_RUNTIME_DIR` and every
//! peer must have this process's uid. A stored secret is released at most once
//! per connection attempt, and only to a helper whose parent is the `ssh`
//! process started for that attempt (not, for example, a jump host's `ssh`).

use super::ssh::Client;
use cosmic::iced::futures::channel::mpsc::UnboundedSender;
use secstr::SecUtf8;
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

/// What a helper or a background process reported.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    Established(u64),
    /// Every forwarding of a background tunnel group is set up.
    Ready(u64),
    /// A background `ssh`/`sftp` process ended; `message` is its last stderr
    /// lines (OpenSSH diagnostics, never secrets).
    Exited {
        id: u64,
        success: bool,
        message: String,
    },
}

struct Entry {
    connection: u64,
    pid: Option<u32>,
    client: Client,
    secret: Option<SecUtf8>,
}

type Registry = Arc<Mutex<HashMap<String, Entry>>>;

pub struct Broker {
    path: PathBuf,
    registry: Registry,
}

fn lock(registry: &Registry) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
    // A panic while holding the lock leaves plain data behind; keep serving.
    registry.lock().unwrap_or_else(|e| e.into_inner())
}

fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn peer_uid(stream: &UnixStream) -> Option<u32> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` and `len` are valid for writes of the sizes passed.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &raw mut len,
        )
    };
    (result == 0).then_some(cred.uid)
}

impl Broker {
    /// Creates the socket and its listener thread.
    pub fn start(events: UnboundedSender<Event>) -> io::Result<Self> {
        let dir = crate::host::runtime_dir()
            .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        remove_stale_sockets(&dir);
        let path = dir.join(format!("broker-{}.sock", std::process::id()));
        // A file left by an earlier process with the same pid.
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;

        let registry = Registry::default();
        let shared = registry.clone();
        thread::Builder::new()
            .name("termora-ssh-broker".into())
            .spawn(move || {
                // SAFETY: getuid has no preconditions.
                let uid = unsafe { libc::getuid() };
                for stream in listener.incoming().flatten() {
                    if peer_uid(&stream) != Some(uid) {
                        continue;
                    }
                    if let Err(error) = serve(stream, &shared, &events) {
                        log::debug!("ssh helper request failed: {error}");
                    }
                }
            })?;
        Ok(Self { path, registry })
    }

    pub fn socket_path(&self) -> &Path {
        &self.path
    }

    /// Registers a connection attempt and returns the token its helpers present.
    pub fn register(&self, connection: u64, secret: Option<SecUtf8>) -> io::Result<String> {
        let token = new_token()?;
        lock(&self.registry).insert(
            token.clone(),
            Entry {
                connection,
                pid: None,
                client: Client::Shell,
                secret,
            },
        );
        Ok(token)
    }

    /// Records the pid of the process started for `token`: `ssh` itself, or
    /// `sftp`, which starts the `ssh` that asks for the secret.
    pub fn set_pid(&self, token: &str, pid: Option<u32>, client: Client) {
        if let Some(entry) = lock(&self.registry).get_mut(token) {
            entry.pid = pid;
            entry.client = client;
        }
    }

    /// Ends an attempt; an unused secret is dropped (and zeroed) here.
    pub fn forget(&self, token: &str) {
        lock(&self.registry).remove(token);
    }

    /// Drops the secret once it is no longer needed, keeping the token valid.
    pub fn clear_secret(&self, token: &str) {
        if let Some(entry) = lock(&self.registry).get_mut(token) {
            entry.secret = None;
        }
    }
}

/// Removes sockets of processes that no longer run (e.g. killed by a signal,
/// so `Drop` never ran).
fn remove_stale_sockets(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let pid = name
            .to_str()
            .and_then(|n| n.strip_suffix(".sock"))
            // `broker-PID`, `sftp-PID-ID` and `tab-PID-ID`.
            .and_then(|n| n.split('-').nth(1))
            .and_then(|n| n.parse::<u32>().ok());
        if let Some(pid) = pid
            && !Path::new(&format!("/proc/{pid}")).exists()
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

impl Drop for Broker {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Parent of a process.
fn parent(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name before it, in parentheses, may contain anything.
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_ascii_whitespace().nth(1)?.parse().ok()
}

fn serve(
    stream: UnixStream,
    registry: &Registry,
    events: &UnboundedSender<Event>,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut line = String::new();
    BufReader::new((&stream).take(256)).read_line(&mut line)?;
    let mut words = line.split_ascii_whitespace();
    let reply = match (words.next(), words.next(), words.next(), words.next()) {
        (Some("ESTABLISHED"), Some(token), None, None) => {
            let connection = lock(registry).get(token).map(|e| e.connection);
            if let Some(connection) = connection {
                let _ = events.unbounded_send(Event::Established(connection));
            }
            "OK\n".to_string()
        }
        (Some("ASK"), Some(token), Some(ppid), None) => {
            let ppid = ppid.parse::<u32>().ok();
            let mut registry = lock(registry);
            match registry.get_mut(token) {
                // In Flatpak `ssh` runs on the host, in another pid namespace
                // than both the app and the helper: only the one-time token
                // can be checked there.
                Some(entry)
                    if crate::host::flatpak_id().is_some()
                        || (entry.pid.is_some()
                            && entry.pid
                                == match entry.client {
                                    Client::Shell => ppid,
                                    // A jump host's `ssh` is one level further.
                                    Client::Sftp => ppid.and_then(parent),
                                }) =>
                {
                    match entry.secret.take() {
                        Some(secret) => format!("SECRET {}\n", secret.unsecure()),
                        None => "NONE\n".to_string(),
                    }
                }
                _ => "NONE\n".to_string(),
            }
        }
        _ => "ERROR\n".to_string(),
    };
    let mut stream = stream;
    stream.write_all(reply.as_bytes())?;
    // The formatted reply may hold the secret: overwrite it before it is freed.
    let mut reply = reply.into_bytes();
    reply.iter_mut().for_each(|b| *b = 0);
    std::hint::black_box(&reply);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic::iced::futures::channel::mpsc;

    fn ask(path: &Path, line: &str) -> String {
        let mut stream = UnixStream::connect(path).unwrap();
        stream.write_all(line.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    #[test]
    fn secret_is_released_once_and_only_to_the_registered_parent() {
        let runtime = std::env::temp_dir().join(format!("termora-broker-{}", std::process::id()));
        std::fs::create_dir_all(&runtime).unwrap();
        // SAFETY: tests in this module do not read the variable concurrently.
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", &runtime) };
        let (tx, mut rx) = mpsc::unbounded();
        let broker = Broker::start(tx).unwrap();
        let path = broker.socket_path().to_path_buf();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let token = broker.register(7, Some(SecUtf8::from("hunter2"))).unwrap();
        assert_eq!(token.len(), 32);
        // Unknown pid: nothing is released.
        assert_eq!(ask(&path, &format!("ASK {token} 4242\n")), "NONE\n");
        broker.set_pid(&token, Some(4242), Client::Shell);
        assert_eq!(ask(&path, &format!("ASK {token} 999\n")), "NONE\n");
        assert_eq!(ask(&path, "ASK wrongtoken 4242\n"), "NONE\n");
        assert_eq!(
            ask(&path, &format!("ASK {token} 4242\n")),
            "SECRET hunter2\n"
        );
        assert_eq!(ask(&path, &format!("ASK {token} 4242\n")), "NONE\n");

        assert_eq!(ask(&path, &format!("ESTABLISHED {token}\n")), "OK\n");
        assert_eq!(rx.try_recv().unwrap(), Event::Established(7));
        broker.forget(&token);
        assert_eq!(ask(&path, &format!("ESTABLISHED {token}\n")), "OK\n");
        assert!(rx.try_recv().is_err(), "forgotten tokens emit nothing");

        // `sftp` is the registered process, and the `ssh` it starts asks.
        // This test stands for that `ssh`, so its parent is the `sftp`.
        let token = broker.register(8, Some("hunter3".into())).unwrap();
        let (ssh, sftp) = (std::process::id(), std::os::unix::process::parent_id());
        broker.set_pid(&token, Some(sftp), Client::Sftp);
        assert_eq!(ask(&path, &format!("ASK {token} {sftp}\n")), "NONE\n");
        assert_eq!(
            ask(&path, &format!("ASK {token} {ssh}\n")),
            "SECRET hunter3\n"
        );

        drop(broker);
        assert!(!path.exists());
        std::fs::remove_dir_all(&runtime).unwrap();
    }
}
