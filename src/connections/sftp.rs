// SPDX-License-Identifier: GPL-3.0-only

//! SFTP through the OpenSSH `sftp` client.
//!
//! A file browser opens its own control connection (`ssh -M -N`, see
//! [`master_args`]); authentication happens there once, with the same rules as
//! a terminal connection. Every operation is then a short `sftp -b -` run over
//! that connection, so it does not authenticate again and fails on the first
//! error. Paths are quoted for the `sftp` command parser; nothing is passed to
//! a shell.

use super::ssh::SshTarget;
use cosmic::iced::futures::channel::oneshot;
use std::{
    io::{self, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mode: String,
    pub owner: String,
    pub group: String,
    /// As the server prints it (`Dec 22 14:10` or `Dec 22  2025`).
    pub modified: String,
    /// Orders `modified`: entries with a time (the last six months) after
    /// those with a year; then month, day and time.
    pub modified_key: u64,
}

/// Sort key of an `ls -l` date; unknown parts sort first.
fn date_key(month: &str, day: &str, time_or_year: &str) -> u64 {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let month = MONTHS
        .iter()
        .position(|m| month.to_lowercase().starts_with(m))
        .map_or(0, |m| m as u64 + 1);
    let day: u64 = day.parse().unwrap_or(0);
    let (year, minutes) = match time_or_year.split_once(':') {
        Some((h, m)) => (
            9999,
            h.parse::<u64>().unwrap_or(0) * 60 + m.parse::<u64>().unwrap_or(0),
        ),
        None => (time_or_year.parse().unwrap_or(0), 0),
    };
    ((year * 13 + month) * 32 + day) * 1440 + minutes
}

/// Arguments of the control connection. `control` is the socket path.
pub fn master_args(target: &SshTarget, control: &Path, hook: Option<&str>) -> Vec<String> {
    let mut args = target.args(hook);
    let destination = args.split_off(args.len() - 2);
    args.extend([
        "-M".into(),
        "-N".into(),
        "-T".into(),
        "-S".into(),
        control.to_string_lossy().into_owned(),
        "-o".into(),
        "ControlPersist=no".into(),
    ]);
    args.extend(destination);
    args
}

/// Quotes a path for the `sftp` command parser. Inside double quotes `sftp`
/// itself treats glob characters literally, so only `"` and `\\` are escaped
/// (escaping `*?[]` too would make them part of the name).
pub fn quote(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 2);
    out.push('"');
    for c in path.chars() {
        if matches!(c, '"' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The line that sends a local file or folder from an `sftp` prompt; `None`
/// for a name with line breaks, which would become commands of their own.
pub fn put_command(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    (!path.chars().any(char::is_control)).then(|| format!("put -r {}\n", quote(path)))
}

/// Joins a remote directory and a name.
pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// Parent of a remote directory (`/` stays `/`).
pub fn parent(dir: &str) -> String {
    let trimmed = dir.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => trimmed[..i].into(),
    }
}

/// Parses `ls -la` output, skipping `.` and `..`.
pub fn parse_listing(output: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        let bytes = line.as_bytes();
        if bytes.len() < 11 || !b"-dlcbps".contains(&bytes[0]) {
            continue;
        }
        // Eight columns, then the name (which may contain spaces).
        let mut rest = line;
        let mut columns = Vec::with_capacity(8);
        for _ in 0..8 {
            rest = rest.trim_start();
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            columns.push(&rest[..end]);
            rest = &rest[end..];
        }
        let name = rest
            .strip_prefix(' ')
            .unwrap_or(rest)
            .trim_start_matches(' ');
        if columns.len() < 8 || name.is_empty() || name == "." || name == ".." {
            continue;
        }
        entries.push(Entry {
            name: name.to_string(),
            is_dir: bytes[0] == b'd',
            size: columns[4].parse().unwrap_or(0),
            mode: columns[0].to_string(),
            owner: columns[2].to_string(),
            group: columns[3].to_string(),
            modified: format!("{} {} {}", columns[5], columns[6], columns[7]),
            modified_key: date_key(columns[5], columns[6], columns[7]),
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    entries
}

/// Arguments of one `sftp -b -` run over the control connection.
/// Without that connection it fails: `sftp` must not quietly make another one
/// of its own, which nobody asked for and the view would not know about.
pub fn batch_args(target: &SshTarget, control: &Path) -> Vec<String> {
    let mut args = vec![
        "-b".to_string(),
        "-".into(),
        "-o".into(),
        "ControlMaster=no".into(),
        "-o".into(),
        format!("ControlPath={}", control.display()),
        // Only used when there is no control connection to join.
        "-o".into(),
        "ProxyCommand=false".into(),
    ];
    let direct = SshTarget {
        // Would contradict the ProxyCommand; the control connection has it.
        proxy_jump: String::new(),
        ..target.clone()
    };
    args.extend(direct.args(None));
    args
}

/// Runs `sftp` with `commands` on stdin off the UI thread. Errors carry
/// `sftp`'s own message.
pub fn run(
    args: Vec<String>,
    commands: String,
) -> impl Future<Output = Result<String, String>> + use<> {
    let (reply, response) = oneshot::channel();
    let spawned = thread::Builder::new()
        .name("termora-sftp".into())
        .spawn(move || {
            let _ = reply.send(run_blocking(&args, &commands));
        });
    async move {
        spawned.map_err(|e| e.to_string())?;
        response
            .await
            .map_err(|_| "sftp worker stopped".to_string())?
    }
}

fn run_blocking(args: &[String], commands: &str) -> Result<String, String> {
    let (program, args) = crate::host::command("sftp", args, &Default::default());
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start sftp: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(commands.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(failure(&output))
    }
}

/// Last non-empty line of `sftp`'s stderr: its error message. Silence means
/// the shared connection went away under it (or that it was cancelled, which
/// the caller knows).
fn failure(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or("Connection closed")
        .to_string()
}

/// A file transfer as its own `sftp` process, so it can be cancelled.
pub struct Transfer {
    pub pid: u32,
    pub done: oneshot::Receiver<Result<Option<PathBuf>, String>>,
}

/// Where a download is written and where it goes once complete.
#[derive(Clone, Debug)]
pub struct Download {
    pub part: PathBuf,
    pub dest: PathBuf,
}

impl Download {
    /// Gives the complete file its name, without ever replacing another one:
    /// a name taken in the meantime gets a number.
    fn publish(&self) -> io::Result<PathBuf> {
        let dir = self.dest.parent().unwrap_or(Path::new("/"));
        let name = self
            .dest
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut dest = self.dest.clone();
        loop {
            match rename_new(&self.part, &dest) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    dest = free_local_path(dir, &name, |_| false);
                }
                other => return other.map(|()| dest),
            }
        }
    }
}

/// Renames, failing if `to` exists.
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let c = |p: &Path| CString::new(p.as_os_str().as_bytes());
    let (c_from, c_to) = (c(from)?, c(to)?);
    // SAFETY: both strings are valid and outlive the call.
    let done = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            c_from.as_ptr(),
            libc::AT_FDCWD,
            c_to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if done == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // Not every file system can do it in one step.
    if matches!(
        error.raw_os_error(),
        Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP)
    ) {
        if to.symlink_metadata().is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        return std::fs::rename(from, to);
    }
    Err(error)
}

/// Hidden name for a file still being written, next to its destination.
pub fn part_name() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    format!(
        ".termora-{now:x}-{:x}-{:x}.part",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Uploads under a temporary name; the final one appears only when the file
/// is complete, and never replaces another (`-l`: the server refuses).
pub fn upload_commands(local: &str, part: &str, remote: &str) -> String {
    format!(
        "put {} {}\nrename -l {} {}\n",
        quote(local),
        quote(part),
        quote(part),
        quote(remote)
    )
}

/// The command language is line based and has a local shell escape: a line
/// break in a name would start another command.
pub fn is_line(text: &str) -> bool {
    !text.contains(['\n', '\r', '\0'])
}

/// The control connection went away, as opposed to an error of the operation.
pub fn connection_lost(error: &str) -> bool {
    [
        "Connection closed",
        "Connection reset",
        "Connection to ",
        "Broken pipe",
        "lost connection",
        "Couldn't read packet",
        "mux_client",
        "Control socket",
    ]
    .iter()
    .any(|text| error.contains(text))
}

/// `download`: renamed to its destination when complete and removed by the
/// worker otherwise, whatever happened to the view that started it. Returns
/// the file's final path.
pub fn start_transfer(
    args: Vec<String>,
    command: String,
    download: Option<Download>,
) -> io::Result<Transfer> {
    let (program, args) = crate::host::command("sftp", &args, &Default::default());
    let mut process = Command::new(program);
    process
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // SAFETY: only an async-signal-safe call between fork and exec.
    unsafe {
        process.pre_exec(|| {
            // It must not go on alone if Termora dies.
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = process.spawn()?;
    let pid = child.id();
    let (reply, done) = oneshot::channel();
    let mut stdin = child.stdin.take();
    thread::Builder::new()
        .name("termora-sftp-transfer".into())
        .spawn(move || {
            if let Some(stdin) = stdin.as_mut() {
                let _ = stdin.write_all(command.as_bytes());
            }
            drop(stdin);
            let mut result = match child.wait_with_output() {
                Ok(output) if output.status.success() => Ok(None),
                Ok(output) => Err(failure(&output)),
                Err(e) => Err(e.to_string()),
            };
            if let Some(download) = download {
                if result.is_ok() {
                    result = download.publish().map(Some).map_err(|e| e.to_string());
                }
                if result.is_err() {
                    let _ = std::fs::remove_file(&download.part);
                }
            }
            let _ = reply.send(result);
        })?;
    Ok(Transfer { pid, done })
}

/// Local path for a download: `dir/name`, or `dir/name (n)` if taken.
/// A local path for `name` in `dir` that neither exists nor is `reserved`
/// (destinations of transfers that have not created their file yet).
pub fn free_local_path(dir: &Path, name: &str, reserved: impl Fn(&Path) -> bool) -> PathBuf {
    let free = |p: &Path| !p.exists() && !reserved(p);
    let candidate = dir.join(name);
    if free(&candidate) {
        return candidate;
    }
    (2..)
        .map(|n| dir.join(format!("{name} ({n})")))
        .find(|p| free(p))
        .unwrap_or(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_file_is_one_command() {
        let command = |path: &str| put_command(Path::new(path));
        assert_eq!(
            command("/tmp/a \"b\".txt").unwrap(),
            "put -r \"/tmp/a \\\"b\\\".txt\"\n"
        );
        assert!(command("/tmp/a\n!rm -rf x").is_none());
    }

    #[test]
    fn listing_reads_owner_group_and_orders_dates() {
        let out = "drwxr-xr-x    2 alice    devs         4096 Dec 22 14:10 logs\n\
                   -rw-r--r--    1 root     root           22 Jan  3  2024 old.conf\n";
        let entries = parse_listing(out);
        assert_eq!(
            (entries[0].owner.as_str(), entries[0].group.as_str()),
            ("alice", "devs")
        );
        assert_eq!(entries[1].owner, "root");
        // A time (recent) sorts after a year.
        assert!(entries[0].modified_key > entries[1].modified_key);
    }

    #[test]
    fn listing_keeps_names_with_spaces_and_sorts_dirs_first() {
        let out = "sftp> ls -la \"/srv\"\n\
drwxr-xr-x    4 root     root         4096 Dec 22 10:00 .\n\
drwxr-xr-x   20 root     root         4096 Dec 22 10:00 ..\n\
-rw-r--r--    1 deploy   deploy        123 Dec 21  2025 my  report.txt\n\
drwxr-x---    2 deploy   deploy       4096 Jan  3 09:14 Zeta dir\n\
-rw-------    1 deploy   deploy          0 Jan  3 09:14 .hidden\n";
        let entries = parse_listing(out);
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Zeta dir", ".hidden", "my  report.txt"]);
        assert!(entries[0].is_dir);
        assert_eq!(entries[2].size, 123);
        assert_eq!(entries[2].mode, "-rw-r--r--");
        assert_eq!(entries[2].modified, "Dec 21 2025");
    }

    #[test]
    fn paths_are_quoted_literally() {
        assert_eq!(quote(r#"a b*c"d\e[1]?"#), r#""a b*c\"d\\e[1]?""#);
        assert_eq!(join("/", "x"), "/x");
        assert_eq!(join("/srv", "x"), "/srv/x");
        assert_eq!(parent("/srv/app/"), "/srv");
        assert_eq!(parent("/srv"), "/");
        assert_eq!(parent("/"), "/");
    }

    #[test]
    fn master_runs_without_a_shell_and_ends_with_the_destination() {
        let t = SshTarget {
            host: "h".into(),
            ..SshTarget::default()
        };
        let args = master_args(&t, Path::new("/run/x.sock"), None);
        assert_eq!(args[args.len() - 2..], ["--", "h"]);
        assert!(args.windows(2).any(|w| w == ["-S", "/run/x.sock"]));
        let batch = batch_args(&t, Path::new("/run/x.sock"));
        assert!(batch.contains(&"ControlPath=/run/x.sock".to_string()));
        assert_eq!(batch[..2], ["-b", "-"]);
    }

    #[test]
    fn operations_never_open_a_connection_of_their_own() {
        let t = SshTarget {
            host: "h".into(),
            proxy_jump: "jump".into(),
            ..SshTarget::default()
        };
        let batch = batch_args(&t, Path::new("/run/x.sock")).join(" ");
        assert!(batch.contains("ProxyCommand=false"), "{batch}");
        assert!(!batch.contains("jump"), "{batch}");
    }

    #[test]
    fn a_finished_download_never_replaces_a_file() {
        let dir = std::env::temp_dir().join(format!("termora-publish-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let download = Download {
            part: dir.join(part_name()),
            dest: dir.join("a.log"),
        };
        std::fs::write(&download.part, "new").unwrap();
        // Created by someone else while the transfer ran.
        std::fs::write(&download.dest, "keep").unwrap();
        let published = download.publish().unwrap();
        assert_eq!(published, dir.join("a.log (2)"));
        assert_eq!(std::fs::read_to_string(&download.dest).unwrap(), "keep");
        assert_eq!(std::fs::read_to_string(&published).unwrap(), "new");
        assert!(!download.part.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
