// SPDX-License-Identifier: GPL-3.0-only

//! Running programs on the host when Termora is sandboxed (Flatpak).
//!
//! Inside Flatpak the runtime only has a minimal userland, so shells, `ssh`
//! and `sftp` run on the host through `flatpak-spawn --host`. The host process
//! then uses the user's own shell, `~/.ssh` configuration, `known_hosts` and
//! agent. Outside a sandbox everything here is a no-op.
//!
//! Environment values never go into argv: a small `bash` wrapper writes the
//! named variables to a pipe read by `flatpak-spawn --env-fd`.

use alacritty_terminal::tty;
use std::os::unix::ffi::OsStrExt;
use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::LazyLock,
};

/// The Flatpak application id when running inside Flatpak.
pub fn flatpak_id() -> Option<&'static str> {
    static ID: LazyLock<Option<String>> = LazyLock::new(|| {
        Path::new("/.flatpak-info")
            .exists()
            .then(|| std::env::var("FLATPAK_ID").ok())
            .flatten()
    });
    ID.as_deref()
}

/// Variables the host process always needs from ours (set by `main`).
const ALWAYS_FORWARDED: [&str; 2] = ["TERM", "COLORTERM"];

/// Helper mode of this binary that starts `flatpak-spawn --host`.
pub const SPAWN_FLAG: &str = "--termora-host-spawn";

/// Rewrites a command so that it runs on the host; unchanged outside Flatpak.
/// `env` names the variables to forward; they must be set on the spawned
/// process itself (they are, when passed as the child's environment).
pub fn command(
    program: &str,
    args: &[String],
    env: &HashMap<String, String>,
) -> (String, Vec<String>) {
    if flatpak_id().is_none() {
        return (program.to_string(), args.to_vec());
    }
    wrap(program, args, env.keys().map(String::as_str))
}

/// [`command`] as a terminal shell. The helper releases the sandbox-side
/// controlling terminal, so Flatpak's session helper can make the terminal
/// the host process's controlling terminal (job control, `/dev/tty`).
pub fn shell(program: String, args: Vec<String>, env: &HashMap<String, String>) -> tty::Shell {
    if flatpak_id().is_none() {
        return tty::Shell::new(program, args);
    }
    let (program, args) = wrap(&program, &args, env.keys().map(String::as_str));
    tty::Shell::new(program, args)
}

/// The shell for terminals without an explicit command: the user's login
/// shell on the host in Flatpak, alacritty's default otherwise.
pub fn default_shell(env: &HashMap<String, String>) -> Option<tty::Shell> {
    flatpak_id()?;
    Some(shell(
        "/bin/sh".to_string(),
        vec![
            "-c".to_string(),
            r#"shell=$(getent passwd "$(id -u)" | cut -d: -f7); exec "${shell:-/bin/sh}""#
                .to_string(),
        ],
        env,
    ))
}

fn wrap<'a>(
    program: &str,
    args: &[String],
    names: impl Iterator<Item = &'a str>,
) -> (String, Vec<String>) {
    let mut names: Vec<&str> = ALWAYS_FORWARDED.into_iter().chain(names).collect();
    names.sort_unstable();
    names.dedup();
    let mut out = vec![SPAWN_FLAG.to_string(), names.join(" "), "--".to_string()];
    out.push(program.to_string());
    out.extend(args.iter().cloned());
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.into_os_string().into_string().ok())
        .unwrap_or_else(|| "termora".to_string());
    (exe, out)
}

/// `NAME=value\0` records for `flatpak-spawn --env-fd`, for the names set.
fn env_records(names: &str, lookup: impl Fn(&str) -> Option<OsString>) -> Vec<u8> {
    let mut out = Vec::new();
    for name in names.split(' ').filter(|n| !n.is_empty()) {
        if let Some(value) = lookup(name) {
            out.extend_from_slice(name.as_bytes());
            out.push(b'=');
            out.extend_from_slice(value.as_bytes());
            out.push(0);
        }
    }
    out
}

/// Runs the helper mode when this process was started as one: passes the
/// named variables through a pipe (never argv), gives up the sandbox-side
/// controlling terminal so the host process can take it, and replaces itself
/// with `flatpak-spawn --host`. Returns only on failure.
pub fn dispatch() -> Option<i32> {
    use std::os::unix::{ffi::OsStrExt as _, process::CommandExt};
    let mut args = std::env::args_os().skip(1);
    if args.next()?.as_bytes() != SPAWN_FLAG.as_bytes() {
        return None;
    }
    let names = args.next().unwrap_or_default();
    if args.next().is_none_or(|a| a != "--") {
        return Some(2);
    }
    let records = env_records(&names.to_string_lossy(), |n| std::env::var_os(n));
    let mut fds = [0; 2];
    // SAFETY: plain syscalls on fds owned here. The read end stays open
    // (without CLOEXEC) for flatpak-spawn; the payload fits the pipe buffer.
    unsafe {
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return Some(1);
        }
        let written = libc::write(fds[1], records.as_ptr().cast(), records.len());
        libc::close(fds[1]);
        if written != records.len() as isize {
            return Some(1);
        }
        if libc::isatty(0) == 1 {
            // Dropping the controlling terminal signals our own group.
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
            libc::ioctl(0, libc::TIOCNOTTY);
            libc::signal(libc::SIGHUP, libc::SIG_DFL);
        }
    }
    let mut command = std::process::Command::new("flatpak-spawn");
    command.args(["--host", "--watch-bus"]);
    command.arg(format!("--env-fd={}", fds[0]));
    if let Ok(dir) = std::env::current_dir() {
        command.arg(format!("--directory={}", dir.display()));
    }
    let error = command.args(args).exec();
    eprintln!("termora: flatpak-spawn: {error}");
    Some(127)
}

/// Directory for sockets and helper files shared by the app and processes it
/// starts (`0700`). In Flatpak this is the per-app runtime directory, which
/// the host sees at the same path.
pub fn runtime_dir() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())?;
    Some(match flatpak_id() {
        Some(id) => runtime.join("app").join(id),
        None => runtime.join(crate::identity::APP_ID),
    })
}

/// Path of an executable that runs this binary, usable by host processes
/// (`ssh` runs it as `LocalCommand` and `SSH_ASKPASS`).
pub fn helper_executable() -> Option<String> {
    let Some(id) = flatpak_id() else {
        // After an upgrade replaced the binary while Termora runs, Linux
        // reports "<path> (deleted)"; the file now at <path> is the new build.
        return std::env::current_exe()
            .ok()
            .and_then(|p| p.into_os_string().into_string().ok())
            .map(|p| match p.strip_suffix(" (deleted)") {
                Some(path) => path.to_string(),
                None => p,
            });
    };
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let dir = runtime_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("termora-helper");
    let script = format!(
        "#!/bin/sh\nexec flatpak run --command=termora {} \"$@\"\n",
        shlex::try_quote(id).ok()?
    );
    if std::fs::read_to_string(&path).ok().as_deref() != Some(script.as_str()) {
        let tmp = dir.join("termora-helper.tmp");
        let _ = std::fs::remove_file(&tmp);
        std::io::Write::write_all(
            &mut std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o700)
                .open(&tmp)
                .ok()?,
            script.as_bytes(),
        )
        .ok()?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700)).ok()?;
        std::fs::rename(&tmp, &path).ok()?;
    }
    path.into_os_string().into_string().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_travel_by_fd_not_argv() {
        let (_, args) = wrap(
            "ssh",
            &["-p".into(), "2 2".into(), "host".into()],
            ["SECRET_TOKEN", "UNSET_VAR"].into_iter(),
        );
        assert_eq!(
            args,
            [
                SPAWN_FLAG,
                "COLORTERM SECRET_TOKEN TERM UNSET_VAR",
                "--",
                "ssh",
                "-p",
                "2 2",
                "host"
            ]
        );
        let (_, args) = wrap("sftp", &[], std::iter::empty());
        assert_eq!(args, [SPAWN_FLAG, "COLORTERM TERM", "--", "sftp"]);

        let records = env_records(&args_names(), |n| match n {
            "SECRET_TOKEN" => Some("s3cr3t value".into()),
            "TERM" => Some("xterm-256color".into()),
            _ => None,
        });
        assert_eq!(records, b"SECRET_TOKEN=s3cr3t value\0TERM=xterm-256color\0");
    }

    fn args_names() -> String {
        "COLORTERM SECRET_TOKEN TERM UNSET_VAR".to_string()
    }
}
