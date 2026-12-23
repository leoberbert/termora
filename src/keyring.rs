// SPDX-License-Identifier: GPL-3.0-only

//! What the window does while the keyring is being asked for a password.
//!
//! The answer may take as long as the user needs to unlock the keyring, so
//! everything it could apply to may be gone or different by then. A password
//! is only used for exactly what it was asked for.

use super::*;
use connections::credentials;

/// Tab whose connection is being made again, and the attempt it had.
pub(super) type Existing = Option<(pane_grid::Pane, segmented_button::Entity, u64)>;

/// A connection waiting for its password.
pub(super) struct Wait {
    attempt: u64,
    pub(super) name: String,
    existing: Existing,
    /// Tab whose file manager waits.
    sftp: Option<u64>,
}

/// What a failed lookup was for.
pub(super) enum Failed {
    Terminal {
        launch: Box<sessions::LaunchSpec>,
        existing: Existing,
    },
    Sftp {
        tab: u64,
        session_id: String,
        name: String,
    },
}

/// Lookups that failed for the same reason, in one dialog.
pub(super) struct Notice {
    text: String,
    failed: Vec<Failed>,
}

impl App {
    /// Reads the session secret from the keyring off the UI thread, if any,
    /// then starts `ssh` (in a new tab, or in place of `existing`).
    pub(super) fn prepare_ssh(
        &mut self,
        launch: sessions::LaunchSpec,
        credential: bool,
        existing: Existing,
    ) -> Task<Message> {
        if !credential {
            return self.launch_ssh(launch, None, existing);
        }
        if existing.is_some() {
            // Asking again replaces the question.
            self.keyring_waits.retain(|w| w.existing != existing);
        }
        let attempt = self.next_attempt();
        self.keyring_waits.push(Wait {
            attempt,
            name: launch.name.clone(),
            existing,
            sftp: None,
        });
        let session_id = launch.session_id.clone();
        cosmic::task::future(async move {
            let secret = credentials::load(session_id).await;
            Message::SshLaunch(attempt, Box::new(launch), existing, secret)
        })
    }

    pub(super) fn wait_for_sftp(&mut self, tab: u64, attempt: u64, name: String) {
        // Only a tab's latest request counts.
        self.keyring_waits.retain(|w| w.sftp != Some(tab));
        self.keyring_waits.push(Wait {
            attempt,
            name,
            existing: None,
            sftp: Some(tab),
        });
    }

    /// Ends a wait; `false` if it was cancelled or replaced.
    pub(super) fn end_wait(&mut self, attempt: u64) -> bool {
        let before = self.keyring_waits.len();
        self.keyring_waits.retain(|w| w.attempt != attempt);
        self.keyring_waits.len() != before
    }

    /// The tab is gone, and what was asked for it too.
    pub(super) fn forget_waits(&mut self, entity: segmented_button::Entity, tab: Option<u64>) {
        self.keyring_waits.retain(|w| {
            w.existing.is_none_or(|(_, e, _)| e != entity) && (tab.is_none() || w.sftp != tab)
        });
    }

    pub(super) fn cancel_waits(&mut self) {
        for wait in self.keyring_waits.drain(..) {
            if let Some(tab) = wait.sftp {
                self.sftp_attempts.remove(&tab);
            }
        }
    }

    /// The stored password belongs to the session as it is now: it must not
    /// go to the address the session had when it was asked for.
    pub(super) fn target_unchanged(
        &self,
        session_id: &str,
        target: &connections::ssh::SshTarget,
    ) -> bool {
        self.sessions.launch_spec(session_id).is_some_and(|spec| {
            matches!(&spec.kind, sessions::LaunchKind::Ssh { target: now, .. } if now == target)
        })
    }

    pub(super) fn ssh_secret(
        &mut self,
        attempt: u64,
        launch: Box<sessions::LaunchSpec>,
        existing: Existing,
        secret: Result<Option<secstr::SecUtf8>, credentials::Error>,
    ) -> Task<Message> {
        if !self.end_wait(attempt) {
            return Task::none();
        }
        let unchanged = match &launch.kind {
            sessions::LaunchKind::Ssh { target, .. } => {
                self.target_unchanged(&launch.session_id, target)
            }
            sessions::LaunchKind::Local { .. } => false,
        };
        let text = match secret {
            Ok(secret) if unchanged => return self.launch_ssh(*launch, secret, existing),
            Ok(_) => fl!("keyring-session-changed"),
            Err(error) => error.to_string(),
        };
        self.keyring_failed(text, Failed::Terminal { launch, existing });
        Task::none()
    }

    pub(super) fn keyring_failed(&mut self, text: String, failed: Failed) {
        self.pane_model.unfocus_all_terminals();
        match &mut self.keyring_notice {
            Some(notice) if notice.text == text => notice.failed.push(failed),
            notice => {
                *notice = Some(Notice {
                    text,
                    failed: vec![failed],
                });
            }
        }
    }

    /// Reports a failure that has nothing to try again.
    #[cfg(feature = "password_manager")]
    fn keyring_error(&mut self, text: String) {
        self.pane_model.unfocus_all_terminals();
        self.keyring_notice = Some(Notice {
            text,
            failed: Vec::new(),
        });
    }

    /// Asks again, for the sessions as they are now.
    pub(super) fn keyring_retry(&mut self) -> Task<Message> {
        let Some(notice) = self.keyring_notice.take() else {
            return Task::none();
        };
        self.keyboard_to_terminal();
        let mut tasks = vec![self.update_focus()];
        for failed in notice.failed {
            tasks.push(match failed {
                Failed::Terminal {
                    existing: Some((pane, entity, id)),
                    ..
                } => {
                    // Unless the tab moved on in the meantime.
                    if self.terminal_id(pane, entity) == Some(id) {
                        self.reconnect(pane, entity, false)
                    } else {
                        Task::none()
                    }
                }
                Failed::Terminal { launch, .. } => {
                    match self.sessions.launch_spec(&launch.session_id) {
                        Some(spec) => {
                            let spec = spec.with_client(launch.client());
                            let credential = matches!(
                                spec.kind,
                                sessions::LaunchKind::Ssh {
                                    credential: true,
                                    ..
                                }
                            );
                            self.prepare_ssh(spec, credential, None)
                        }
                        None => Task::none(),
                    }
                }
                Failed::Sftp {
                    tab, session_id, ..
                } => match self.sessions.files_request(tab, &session_id) {
                    Some(request) if self.find_tab(tab).is_some() => {
                        self.handle_panel_request(request)
                    }
                    _ => Task::none(),
                },
            });
        }
        Task::batch(tasks)
    }

    /// Connects without the stored password: `ssh` asks in the terminal.
    pub(super) fn keyring_skip(&mut self) -> Task<Message> {
        let Some(notice) = self.keyring_notice.take() else {
            return Task::none();
        };
        self.keyboard_to_terminal();
        let mut tasks = vec![self.update_focus()];
        for failed in notice.failed {
            if let Failed::Terminal { launch, existing } = failed {
                tasks.push(self.launch_ssh(*launch, None, existing));
            }
        }
        Task::batch(tasks)
    }

    pub(super) fn keyring_dismiss(&mut self) -> Task<Message> {
        self.keyring_notice = None;
        self.keyboard_to_terminal();
        self.update_focus()
    }

    pub(super) fn keyring_dialog<'a>(&self, notice: &'a Notice) -> Element<'a, Message> {
        let names = notice
            .failed
            .iter()
            .map(|failed| match failed {
                Failed::Terminal { launch, .. } => launch.name.clone(),
                Failed::Sftp { name, .. } => format!("SFTP · {name}"),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let mut dialog = widget::dialog().title(notice.text.clone());
        if notice.failed.is_empty() {
            return dialog
                .body(fl!("keyring-not-saved"))
                .primary_action(
                    widget::button::standard(fl!("settings-close"))
                        .on_press(Message::KeyringDismiss),
                )
                .into();
        }
        dialog = dialog
            .body(fl!("keyring-not-connected", names = names))
            .secondary_action(
                widget::button::standard(fl!("cancel")).on_press(Message::KeyringDismiss),
            )
            .primary_action(
                widget::button::suggested(fl!("keyring-retry")).on_press(Message::KeyringRetry),
            );
        // Files have no terminal to type a password in. A changed session
        // must be read again.
        let can_skip = notice.failed.iter().all(|failed| {
            matches!(failed, Failed::Terminal { launch, .. }
                if self.sessions.launch_spec(&launch.session_id).as_ref() == Some(&**launch))
        });
        if can_skip {
            dialog = dialog.tertiary_action(
                widget::button::text(fl!("keyring-skip")).on_press(Message::KeyringSkip),
            );
        }
        dialog.into()
    }

    /// Identity of a tab's terminal; a new connection attempt gets a new one.
    pub(super) fn terminal_id(
        &self,
        pane: pane_grid::Pane,
        entity: segmented_button::Entity,
    ) -> Option<u64> {
        let tabs = self.pane_model.panes.get(pane)?;
        match tabs.data::<connections::Connection>(entity) {
            Some(connection) => Some(connection.id),
            None => tabs.data::<LocalTerminal>(entity).map(|t| t.0),
        }
    }

    #[cfg(feature = "password_manager")]
    pub(super) fn password_destination(&self) -> Option<password_manager::Destination> {
        let pane = self.pane_model.focused();
        let entity = self.pane_model.panes.get(pane)?.active();
        Some(password_manager::Destination {
            pane,
            entity,
            terminal: self.terminal_id(pane, entity)?,
        })
    }

    #[cfg(feature = "password_manager")]
    pub(super) fn update_passwords(
        &mut self,
        msg: password_manager::PasswordManagerMessage,
    ) -> Task<Message> {
        use password_manager::{Answer, PasswordManagerMessage as M, Query};
        match msg {
            M::Answered(id, Query::Paste(_), Ok(Answer::Secret(password))) => {
                if self.password_mgr.take_answer(id) {
                    self.paste_password(password)
                } else {
                    Task::none()
                }
            }
            // Saved while leaving the page, which is not there to tell.
            M::Changed(_, Err(error))
                if !(self.settings_open && self.context_page == ContextPage::PasswordManager) =>
            {
                self.keyring_error(error.to_string());
                Task::none()
            }
            msg => self.password_mgr.update(msg),
        }
    }

    /// Types the password into the terminal it was asked for, or nowhere.
    #[cfg(feature = "password_manager")]
    fn paste_password(&mut self, password: secstr::SecUtf8) -> Task<Message> {
        // Another question came up over the page meanwhile.
        if self.prompt_open() {
            self.password_mgr.cancelled(None);
            return Task::none();
        }
        let destination = self.password_mgr.destination;
        let terminal = destination.and_then(|d| {
            let tabs = self.pane_model.panes.get(d.pane)?;
            let live = tabs
                .data::<connections::Connection>(d.entity)
                .is_none_or(|c| c.state.is_live());
            (live
                && tabs.active() == d.entity
                && self.terminal_id(d.pane, d.entity) == Some(d.terminal))
            .then(|| tabs.data::<Mutex<Terminal>>(d.entity))
            .flatten()
        });
        let Some(terminal) = terminal else {
            self.password_mgr
                .fail(fl!("keyring-destination-gone"), None);
            return Task::none();
        };
        let terminal = terminal.lock().unwrap();
        terminal.paste(password.into_unsecure());
        terminal.input_scroll(b"\n".as_slice());
        drop(terminal);
        self.close_context()
    }
}
