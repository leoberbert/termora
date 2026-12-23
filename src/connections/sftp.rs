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
pub fn batch_args(target: &SshTarget, control: &Path) -> Vec<String> {
    let mut args = vec![
        "-b".to_string(),
        "-".into(),
        "-o".into(),
        "ControlMaster=no".into(),
        "-o".into(),
        format!("ControlPath={}", control.display()),
    ];
    args.extend(target.args(None));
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
        Err(last_line(&output.stderr, "sftp failed"))
    }
}

/// Last non-empty line of `sftp`'s stderr: its error message.
fn last_line(stderr: &[u8], fallback: &str) -> String {
    String::from_utf8_lossy(stderr)
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

/// A file transfer as its own `sftp` process, so it can be cancelled.
pub struct Transfer {
    pub pid: u32,
    pub done: oneshot::Receiver<Result<String, String>>,
}

/// `partial`: the local file being written, removed by the worker unless the
/// transfer completes, whatever happened to the view that started it.
pub fn start_transfer(
    args: Vec<String>,
    command: String,
    partial: Option<PathBuf>,
) -> io::Result<Transfer> {
    let (program, args) = crate::host::command("sftp", &args, &Default::default());
    let mut child = Command::new(program)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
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
            let result = match child.wait_with_output() {
                Ok(output) if output.status.success() => Ok(String::new()),
                Ok(output) => Err(last_line(
                    &output.stderr,
                    "transfer failed or was cancelled",
                )),
                Err(e) => Err(e.to_string()),
            };
            if let Some(partial) = partial.filter(|_| result.is_err()) {
                // The path was free and reserved for this transfer.
                let _ = std::fs::remove_file(partial);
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
}
