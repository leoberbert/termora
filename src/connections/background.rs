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

/// Starts `program` and reports `Event::Exited { id, .. }` when it ends.
/// Returns the pid.
pub fn spawn(
    id: u64,
    program: &str,
    args: &[String],
    env: &HashMap<String, String>,
    events: UnboundedSender<Event>,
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
            let mut tail: VecDeque<String> = VecDeque::with_capacity(4);
            if let Some(stderr) = stderr {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let line: String = line.trim().chars().take(300).collect();
                    if line.is_empty() {
                        continue;
                    }
                    if tail.len() == 3 {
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

/// Asks a background process to stop.
pub fn stop(pid: u32) {
    // SAFETY: plain signal delivery; the pid belongs to our child, which the
    // waiter thread reaps, so it cannot be reused before it has exited.
    unsafe {
        libc::kill(pid as i32, libc::SIGTERM);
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
        let script = "for i in 1 2 3 4; do echo line$i >&2; done; if (: </dev/tty) 2>/dev/null; then echo TTY >&2; fi; exit 3";
        spawn(5, "sh", &["-c".into(), script.into()], &HashMap::new(), tx).unwrap();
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
                message: "line2\nline3\nline4".into()
            }
        );
    }
}
