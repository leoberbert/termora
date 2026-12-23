// SPDX-License-Identifier: GPL-3.0-only

//! `ssh` processes without a terminal: tunnels and SFTP control connections.
//!
//! They run in their own session, so OpenSSH cannot prompt on any terminal:
//! an unknown host key or a password that is not stored fails instead of
//! hanging. They receive `SIGTERM` if Termora exits, and report their exit
//! with the last lines OpenSSH wrote to stderr.

use super::broker::Event;
use cosmic::iced::futures::channel::mpsc::UnboundedSender;
use std::{
    collections::{HashMap, VecDeque},
    io::{self, BufRead, BufReader},
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    thread,
};

/// Follows `ssh -v` output of a tunnel group until every forwarding is set
/// up. Local and dynamic listeners are bound before the client enters its
/// session loop; remote ones are confirmed by the server afterwards.
/// Each jump host, whether the session or `~/.ssh/config` asks for it, is an
/// `ssh -v` on the same stderr: it announces the connection it carries and
/// enters its loop before the destination does.
#[derive(Debug)]
pub struct Readiness {
    remote: usize,
    /// Jump hosts that announced themselves.
    jumps: usize,
    entered: usize,
    replies: bool,
    reported: bool,
}

impl Readiness {
    pub fn new(remote_forwards: usize) -> Self {
        Self {
            remote: remote_forwards,
            jumps: 0,
            entered: 0,
            replies: false,
            reported: false,
        }
    }

    /// Feeds one stderr line; true exactly once, when all forwards are up.
    pub fn feed(&mut self, line: &str) -> bool {
        if line.contains("channel_connect_stdio_fwd") {
            self.jumps += 1;
        }
        if line.contains("Entering interactive session") {
            self.entered += 1;
        }
        if line.contains("forwarding_success: all expected forwarding replies received") {
            self.replies = true;
        }
        if !self.reported && self.entered > self.jumps && (self.remote == 0 || self.replies) {
            self.reported = true;
            return true;
        }
        false
    }
}

/// Diagnostics kept. A failure at a jump host is followed by what it causes
/// in the rest of the chain; the first lines tell why.
const TAIL: usize = 6;

/// Lines worth showing the user: OpenSSH errors and warnings, not the
/// `-v` trace or the transfer statistics printed on exit.
fn diagnostic(line: &str) -> bool {
    if line.starts_with("debug") {
        return line.contains("remote forward failure");
    }
    // One forwarded connection whose destination did not answer: the group
    // goes on, and this must not be taken for the reason it ended later.
    if (line.starts_with("channel ") && line.contains(": open failed:"))
        || line.starts_with("connect_to ")
    {
        return false;
    }
    !["Authenticated to ", "Transferred: ", "Bytes per second:"]
        .iter()
        .any(|p| line.starts_with(p))
}

/// Starts `program` and reports `Event::Exited { id, .. }` when it ends, and
/// `Event::Ready(id)` when `readiness` (for `ssh -v` tunnel groups) is met.
/// Returns the pid.
pub fn spawn(
    id: u64,
    program: &str,
    args: &[String],
    env: &HashMap<String, String>,
    events: UnboundedSender<Event>,
    mut readiness: Option<Readiness>,
) -> io::Result<u32> {
    let (program, args) = crate::host::command(program, args, env);
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            #[cfg(target_os = "linux")]
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    let pid = child.id();
    let stderr = child.stderr.take();
    thread::Builder::new()
        .name("termora-ssh-bg".into())
        .spawn(move || {
            let mut tail: VecDeque<String> = VecDeque::with_capacity(TAIL);
            if let Some(stderr) = stderr {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let line: String = line.trim().chars().take(300).collect();
                    if line.is_empty() {
                        continue;
                    }
                    if let Some(readiness) = &mut readiness
                        && readiness.feed(&line)
                    {
                        let _ = events.unbounded_send(Event::Ready(id));
                    }
                    if !diagnostic(&line) {
                        continue;
                    }
                    if tail.len() == TAIL {
                        tail.pop_front();
                    }
                    tail.push_back(line);
                }
            }
            let success = child.wait().is_ok_and(|s| s.success());
            let message = Vec::from(tail).join("\n");
            let _ = events.unbounded_send(Event::Exited {
                id,
                success,
                message,
            });
        })?;
    Ok(pid)
}

/// Resolves after `delay` without blocking the UI or keeping a runtime
/// timer: one short-lived thread per call, for rare one-off deadlines.
pub fn after(delay: std::time::Duration) -> impl Future<Output = ()> + use<> {
    use cosmic::iced::futures::channel::oneshot;
    let (done, wait) = oneshot::channel();
    let _ = thread::Builder::new()
        .name("termora-deadline".into())
        .spawn(move || {
            thread::sleep(delay);
            let _ = done.send(());
        });
    async move {
        let _ = wait.await;
    }
}

/// Asks a process to stop. One started by [`spawn`] leads its own session,
/// so everything it started (jump host `ssh` processes, a ProxyCommand) is
/// stopped with it; other children (SFTP transfers) are signalled alone.
pub fn stop(pid: u32) {
    let pid = pid as libc::pid_t;
    // SAFETY: plain signal delivery to our own child, which its waiter reaps,
    // so the id cannot be reused before it has exited.
    unsafe {
        if libc::getpgid(pid) == pid {
            libc::kill(-pid, libc::SIGTERM);
        } else {
            libc::kill(pid, libc::SIGTERM);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic::iced::futures::channel::mpsc;

    #[test]
    fn exit_and_stderr_tail_are_reported_without_a_terminal() {
        let (tx, mut rx) = mpsc::unbounded();
        // Prints TTY (changing the tail) if a controlling terminal were reachable.
        let script = "for i in 1 2 3 4 5 6 7; do echo line$i >&2; done; if (: </dev/tty) 2>/dev/null; then echo TTY >&2; fi; exit 3";
        spawn(
            5,
            "sh",
            &["-c".into(), script.into()],
            &HashMap::new(),
            tx,
            None,
        )
        .unwrap();
        let event = loop {
            match rx.try_recv() {
                Ok(event) => break event,
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        };
        assert_eq!(
            event,
            Event::Exited {
                id: 5,
                success: false,
                message: "line2\nline3\nline4\nline5\nline6\nline7".into()
            }
        );
    }

    #[test]
    fn readiness_waits_for_remote_replies() {
        let session = "debug1: Entering interactive session.";
        let replies = "debug1: forwarding_success: all expected forwarding replies received";
        let mut local = Readiness::new(0);
        assert!(!local.feed("debug1: Local forwarding listening on 127.0.0.1 port 8080."));
        assert!(local.feed(session));
        assert!(!local.feed(session), "reported once");

        let mut remote = Readiness::new(1);
        assert!(!remote.feed(session));
        assert!(remote.feed(replies));
        // Through a jump host, its own session comes first.
        let mut jumped = Readiness::new(0);
        assert!(!jumped.feed("debug1: channel_connect_stdio_fwd: 10.0.0.1:22"));
        assert!(!jumped.feed(session));
        assert!(jumped.feed(session));
        // A failure reply ends the process instead (ExitOnForwardFailure).
        let mut failed = Readiness::new(1);
        assert!(!failed.feed(session));
        assert!(!failed.feed("debug1: remote forward failure for: listen 127.0.0.1:22"));
    }

    #[test]
    fn only_diagnostics_reach_the_user() {
        assert!(diagnostic(
            "Error: remote port forwarding failed for listen port 22"
        ));
        assert!(diagnostic("bind [127.0.0.1]:8080: Address already in use"));
        assert!(!diagnostic(
            "channel 3: open failed: connect failed: Connection refused"
        ));
        assert!(diagnostic(
            "debug1: remote forward failure for: listen 127.0.0.1:22, connect 127.0.0.1:3000"
        ));
        assert!(!diagnostic(
            "debug1: Reading configuration data /etc/ssh/ssh_config"
        ));
        assert!(!diagnostic(
            "Transferred: sent 3664, received 3424 bytes, in 3.8 seconds"
        ));
        assert!(!diagnostic(
            "Authenticated to 127.0.0.1 ([127.0.0.1]:22222) using \"publickey\"."
        ));
    }
}
