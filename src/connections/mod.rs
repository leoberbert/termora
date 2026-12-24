// SPDX-License-Identifier: GPL-3.0-only

//! Active connections, independent of the UI toolkit.
//!
//! A *session* is saved configuration; a [`Connection`] is one attempt to use it,
//! shown in one tab. Reconnecting starts a new attempt with a new id, so late
//! events from an old attempt cannot change the new one.

pub mod background;
pub mod broker;
pub mod credentials;
pub mod helper;
pub mod sftp;
pub mod ssh;
pub mod ssh_config;
pub mod tunnels;

#[cfg(test)]
mod e2e_tests;

use std::{
    process::ExitStatus,
    time::{Duration, Instant, SystemTime},
};

/// OpenSSH exits with 255 when the connection or authentication failed.
const SSH_ERROR: i32 = 255;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    /// `ssh` started; establishment not yet reported.
    Connecting,
    /// OpenSSH ran the `LocalCommand` hook after authenticating.
    Connected,
    /// `ssh` runs but establishment cannot be observed (no broker available).
    Unverified,
    /// The remote session ended normally.
    Closed,
    /// Never got through: unreachable, refused, timeout, host key or auth failure.
    Failed,
    /// Was connected and the transport broke (or ssh failed afterwards).
    Lost,
    /// `ssh` was killed by a signal.
    Killed,
    /// The user closed the tab while connected or connecting.
    Cancelled,
}

impl State {
    /// Symbolic icon for the tab bar; each state group has its own shape.
    pub fn icon_name(self) -> &'static str {
        match self {
            Self::Connecting => "network-transmit-symbolic",
            Self::Connected | Self::Unverified => "network-transmit-receive-symbolic",
            Self::Closed | Self::Cancelled | Self::Killed => "network-disconnected-symbolic",
            Self::Failed | Self::Lost => "network-error-symbolic",
        }
    }

    pub fn is_live(self) -> bool {
        matches!(self, Self::Connecting | Self::Connected | Self::Unverified)
    }
}

#[derive(Clone, Debug)]
pub struct Connection {
    pub id: u64,
    pub session_id: String,
    pub name: String,
    pub target: ssh::SshTarget,
    pub client: ssh::Client,
    /// Opened on production: it stays so, whatever becomes of the session.
    pub production: bool,
    /// Broker token of this attempt, if the broker is available.
    pub token: Option<String>,
    /// Socket where others may join this connection.
    pub control: Option<std::path::PathBuf>,
    pub state: State,
    pub started: Instant,
    /// Time from start to the established hook.
    pub connected_after: Option<Duration>,
    pub exit_code: Option<i32>,
    started_unix: i64,
    recorded: bool,
}

impl Connection {
    pub fn new(
        id: u64,
        session_id: String,
        name: String,
        target: ssh::SshTarget,
        client: ssh::Client,
        token: Option<String>,
    ) -> Self {
        Self {
            id,
            session_id,
            name,
            target,
            client,
            production: false,
            // `sftp` is recognized by its prompt, without the broker.
            state: if token.is_some() || client == ssh::Client::Sftp {
                State::Connecting
            } else {
                State::Unverified
            },
            token,
            control: None,
            started: Instant::now(),
            connected_after: None,
            exit_code: None,
            started_unix: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
            recorded: false,
        }
    }

    pub fn established(&mut self) {
        if self.state == State::Connecting {
            self.state = State::Connected;
            self.connected_after = Some(self.started.elapsed());
        }
    }

    /// Records how `ssh` exited.
    pub fn exited(&mut self, status: ExitStatus) {
        use std::os::unix::process::ExitStatusExt;
        if !self.state.is_live() {
            return;
        }
        self.exit_code = status.code();
        self.state = match status.code() {
            Some(SSH_ERROR) if self.state == State::Connected => State::Lost,
            Some(SSH_ERROR) => State::Failed,
            Some(_) => State::Closed,
            None if status.signal().is_some() => State::Killed,
            None => State::Lost,
        };
    }

    /// The tab was closed: an established session ends normally, an attempt
    /// still connecting counts as cancelled.
    pub fn cancelled(&mut self) {
        self.state = match self.state {
            State::Connected | State::Unverified => State::Closed,
            State::Connecting => State::Cancelled,
            other => other,
        };
    }

    /// History entry for an attempt that ended, returned only once.
    pub fn history_entry(&mut self) -> Option<crate::sessions::HistoryEntry> {
        let outcome = match self.state {
            State::Closed => "closed",
            State::Failed => "failed",
            State::Lost => "lost",
            State::Killed => "killed",
            State::Cancelled => "cancelled",
            State::Connecting | State::Connected | State::Unverified => return None,
        };
        if self.recorded {
            return None;
        }
        self.recorded = true;
        Some(crate::sessions::HistoryEntry {
            session_id: Some(self.session_id.clone()),
            session_name: match self.client {
                ssh::Client::Shell => self.name.clone(),
                ssh::Client::Sftp => format!("SFTP · {}", self.name),
            },
            target: self.target.display(),
            started_at: self.started_unix,
            duration_ms: self.started.elapsed().as_millis() as i64,
            connected_ms: self.connected_after.map(|d| d.as_millis() as i64),
            outcome: outcome.into(),
            exit_code: self.exit_code,
            when: String::new(),
        })
    }

    /// The terminal ended. Returns whether the tab should stay open so the user
    /// can read the error and reconnect.
    pub fn terminal_ended(&mut self) -> bool {
        if self.state.is_live() {
            // Exit without a status: treat as a broken connection.
            self.state = if self.state == State::Connected {
                State::Lost
            } else {
                State::Failed
            };
        }
        self.state != State::Closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    fn connection(hooked: bool) -> Connection {
        Connection::new(
            1,
            "s".into(),
            "n".into(),
            ssh::SshTarget::default(),
            ssh::Client::Shell,
            hooked.then(|| "t".into()),
        )
    }

    fn code(code: i32) -> ExitStatus {
        ExitStatus::from_raw(code << 8)
    }

    #[test]
    fn exit_status_is_classified_by_phase() {
        let mut c = connection(true);
        assert_eq!(c.state, State::Connecting);
        c.exited(code(255));
        assert_eq!(c.state, State::Failed);
        assert!(c.terminal_ended());

        let mut c = connection(true);
        c.established();
        assert_eq!(c.state, State::Connected);
        assert!(c.connected_after.is_some());
        c.exited(code(255));
        assert_eq!(c.state, State::Lost);
        assert!(c.terminal_ended());

        let mut c = connection(true);
        c.established();
        c.exited(code(1));
        assert_eq!(c.state, State::Closed);
        assert!(!c.terminal_ended(), "a normal logout closes the tab");

        let mut c = connection(false);
        assert_eq!(c.state, State::Unverified);
        c.established();
        assert_eq!(c.state, State::Unverified, "only hooked attempts report");
        c.exited(ExitStatus::from_raw(libc::SIGKILL));
        assert_eq!(c.state, State::Killed);

        let mut c = connection(true);
        assert!(c.terminal_ended(), "no status: keep the tab");
        assert_eq!(c.state, State::Failed);
    }

    #[test]
    fn an_sftp_terminal_waits_for_its_prompt() {
        // Without the broker too: the prompt does not depend on it.
        let mut c = Connection::new(
            1,
            "s".into(),
            "n".into(),
            ssh::SshTarget::default(),
            ssh::Client::Sftp,
            None,
        );
        assert_eq!(c.state, State::Connecting);
        c.established();
        assert_eq!(c.state, State::Connected);
        c.exited(code(0));
        assert!(!c.terminal_ended(), "`bye` closes the tab");
        assert_eq!(c.history_entry().unwrap().session_name, "SFTP · n");
    }

    #[test]
    fn history_is_written_once_per_attempt() {
        let mut c = connection(true);
        assert!(c.history_entry().is_none(), "still connecting");
        c.established();
        c.cancelled();
        let entry = c.history_entry().unwrap();
        assert_eq!(entry.outcome, "closed", "closing a connected tab ends it");
        assert!(entry.connected_ms.is_some());
        assert!(c.history_entry().is_none());
        // Closing the tab while still connecting cancels the attempt.
        let mut c = connection(true);
        c.cancelled();
        assert_eq!(c.history_entry().unwrap().outcome, "cancelled");
        // Closing the tab after it already failed keeps the failure.
        let mut c = connection(true);
        c.exited(code(255));
        c.cancelled();
        assert_eq!(c.history_entry().unwrap().outcome, "failed");
    }
}
