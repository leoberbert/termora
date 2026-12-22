// SPDX-License-Identifier: GPL-3.0-only

//! Remote file browser shown in the sessions panel.
//!
//! The app opens the control connection (see `connections::sftp`); this view
//! lists directories and runs file operations over it, each off the UI
//! thread. Transfers are separate `sftp` processes, at most
//! [`MAX_RUNNING`] at a time, and can be cancelled.

use crate::{
    Message,
    connections::{
        background,
        sftp::{self, Entry},
        ssh::SshTarget,
    },
    fl,
};
use cosmic::{
    Element, Task,
    iced::{Alignment, Length},
    style, widget,
};
use std::path::PathBuf;

const MAX_RUNNING: usize = 2;

#[derive(Clone, Debug)]
pub enum SftpMessage {
    /// A text field took focus (the terminal must release the keyboard).
    InputFocus,
    Listed(Result<(String, Vec<Entry>), String>),
    PathInput(String),
    PathSubmit,
    Up,
    Refresh,
    ShowHidden(bool),
    Enter(String),
    Download(String),
    Upload,
    StartRename(String),
    StartMkdir,
    StartChmod(String),
    AskDelete(String),
    Input(String),
    Confirm,
    CancelMode,
    OpDone(Result<(), String>),
    TransferDone(u64, Result<String, String>),
    CancelTransfer(u64),
    ClearTransfers,
    Close,
    Surface(cosmic::surface::Action<SftpMessage>),
}

/// What the view asks the app to do.
pub enum SftpRequest {
    /// Pick local files to upload.
    PickUpload,
    Close,
}

#[derive(Clone, Debug)]
enum Mode {
    Browse,
    Rename { name: String, input: String },
    Mkdir { input: String },
    Chmod { name: String, input: String },
    Delete { name: String, is_dir: bool },
}

#[derive(Clone, Debug, PartialEq)]
enum TransferState {
    Queued,
    Running(u32),
    Done,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug)]
struct TransferRow {
    id: u64,
    label: String,
    upload: bool,
    local: PathBuf,
    total: u64,
    progress: f32,
    command: String,
    state: TransferState,
    cancel_requested: bool,
}

pub struct SftpView {
    pub session_id: String,
    name: String,
    target: SshTarget,
    control: PathBuf,
    ready: bool,
    error: Option<String>,
    cwd: String,
    path_input: String,
    entries: Vec<Entry>,
    show_hidden: bool,
    busy: bool,
    mode: Mode,
    transfers: Vec<TransferRow>,
    next_transfer: u64,
}

fn to_app(message: SftpMessage) -> Message {
    Message::Sessions(super::panel::SessionsMessage::Sftp(message))
}

/// `~/Downloads` if it exists, else the home directory.
fn download_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/tmp".into());
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

fn size_label(size: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

impl SftpView {
    pub fn new(session_id: String, name: String, target: SshTarget, control: PathBuf) -> Self {
        Self {
            session_id,
            name,
            target,
            control,
            ready: false,
            error: None,
            cwd: String::new(),
            path_input: String::new(),
            entries: Vec::new(),
            show_hidden: false,
            busy: false,
            mode: Mode::Browse,
            transfers: Vec::new(),
            next_transfer: 1,
        }
    }

    fn args(&self) -> Vec<String> {
        sftp::batch_args(&self.target, &self.control)
    }

    /// The control connection is up: list the remote home directory.
    pub fn connected(&mut self) -> Task<cosmic::Action<Message>> {
        self.ready = true;
        self.error = None;
        self.list(None)
    }

    pub fn failed(&mut self, message: String) {
        self.ready = false;
        self.error = Some(if message.is_empty() {
            fl!("sftp-connection-closed")
        } else {
            message
        });
    }

    fn list(&mut self, path: Option<String>) -> Task<cosmic::Action<Message>> {
        self.busy = true;
        let mut commands = String::new();
        if let Some(path) = path {
            commands.push_str(&format!("cd {}\n", sftp::quote(&path)));
        }
        commands.push_str("pwd\nls -la\n");
        let work = sftp::run(self.args(), commands);
        cosmic::task::future(async move {
            let result = work.await.map(|out| {
                let cwd = out
                    .lines()
                    .find_map(|l| l.strip_prefix("Remote working directory: "))
                    .unwrap_or("/")
                    .to_string();
                (cwd, sftp::parse_listing(&out))
            });
            to_app(SftpMessage::Listed(result))
        })
    }

    fn operation(&mut self, commands: String) -> Task<cosmic::Action<Message>> {
        self.busy = true;
        let work = sftp::run(self.args(), commands);
        cosmic::task::future(async move { to_app(SftpMessage::OpDone(work.await.map(|_| ()))) })
    }

    fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// Remote name for an upload that does not overwrite an existing entry.
    fn free_remote_name(&self, name: &str) -> String {
        if self.entry(name).is_none() {
            return name.to_string();
        }
        (2..)
            .map(|n| format!("{name} ({n})"))
            .find(|candidate| self.entry(candidate).is_none())
            .unwrap_or_else(|| name.to_string())
    }

    pub fn upload(&mut self, paths: Vec<PathBuf>) -> Task<cosmic::Action<Message>> {
        for path in paths {
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            let remote = sftp::join(&self.cwd, &self.free_remote_name(&name));
            let total = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let command = format!(
                "put {} {}\n",
                sftp::quote(&path.to_string_lossy()),
                sftp::quote(&remote)
            );
            self.queue(name, true, path, total, command);
        }
        self.pump()
    }

    fn queue(&mut self, label: String, upload: bool, local: PathBuf, total: u64, command: String) {
        self.transfers.push(TransferRow {
            id: self.next_transfer,
            label,
            upload,
            local,
            total,
            progress: 0.0,
            command,
            state: TransferState::Queued,
            cancel_requested: false,
        });
        self.next_transfer += 1;
    }

    /// Starts queued transfers up to the concurrency limit.
    fn pump(&mut self) -> Task<cosmic::Action<Message>> {
        let mut tasks = Vec::new();
        let args = self.args();
        let mut running = self
            .transfers
            .iter()
            .filter(|t| matches!(t.state, TransferState::Running(_)))
            .count();
        for row in &mut self.transfers {
            if running >= MAX_RUNNING {
                break;
            }
            if row.state != TransferState::Queued {
                continue;
            }
            match sftp::start_transfer(args.clone(), row.command.clone()) {
                Ok(transfer) => {
                    row.state = TransferState::Running(transfer.pid);
                    running += 1;
                    let id = row.id;
                    let done = transfer.done;
                    tasks.push(cosmic::task::future(async move {
                        let result = done
                            .await
                            .unwrap_or_else(|_| Err("transfer worker stopped".into()));
                        to_app(SftpMessage::TransferDone(id, result))
                    }));
                }
                Err(error) => row.state = TransferState::Failed(error.to_string()),
            }
        }
        Task::batch(tasks)
    }

    pub fn has_active_transfers(&self) -> bool {
        self.transfers
            .iter()
            .any(|t| matches!(t.state, TransferState::Running(_)))
    }

    /// Updates download progress from the size of the local file.
    pub fn tick(&mut self) {
        for row in &mut self.transfers {
            if matches!(row.state, TransferState::Running(_)) && !row.upload && row.total > 0 {
                let current = std::fs::metadata(&row.local).map(|m| m.len()).unwrap_or(0);
                row.progress = (current as f32 / row.total as f32).min(1.0);
            }
        }
    }

    /// Stops every running transfer (the view is closing).
    pub fn stop_all(&mut self) {
        for row in &mut self.transfers {
            if let TransferState::Running(pid) = row.state {
                row.cancel_requested = true;
                background::stop(pid);
            }
        }
    }

    pub fn update(
        &mut self,
        message: SftpMessage,
    ) -> (Task<cosmic::Action<Message>>, Option<SftpRequest>) {
        let task = match message {
            // Handled by the app (keyboard focus leaves the terminal).
            SftpMessage::InputFocus => Task::none(),
            SftpMessage::Listed(result) => {
                self.busy = false;
                match result {
                    Ok((cwd, entries)) => {
                        self.cwd = cwd.clone();
                        self.path_input = cwd;
                        self.entries = entries;
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
                Task::none()
            }
            SftpMessage::PathInput(text) => {
                self.path_input = text;
                Task::none()
            }
            SftpMessage::PathSubmit => {
                let path = self.path_input.trim().to_string();
                self.list(Some(path))
            }
            SftpMessage::Up => {
                let parent = sftp::parent(&self.cwd);
                self.list(Some(parent))
            }
            SftpMessage::Refresh => {
                let cwd = self.cwd.clone();
                self.list(Some(cwd))
            }
            SftpMessage::ShowHidden(show) => {
                self.show_hidden = show;
                Task::none()
            }
            SftpMessage::Enter(name) => {
                let path = sftp::join(&self.cwd, &name);
                self.list(Some(path))
            }
            SftpMessage::Download(name) => {
                let Some(entry) = self.entry(&name).cloned() else {
                    return (Task::none(), None);
                };
                let local = sftp::free_local_path(&download_dir(), &name);
                let command = format!(
                    "get {} {}\n",
                    sftp::quote(&sftp::join(&self.cwd, &name)),
                    sftp::quote(&local.to_string_lossy())
                );
                self.queue(name, false, local, entry.size, command);
                self.pump()
            }
            SftpMessage::Upload => return (Task::none(), Some(SftpRequest::PickUpload)),
            SftpMessage::StartRename(name) => {
                self.mode = Mode::Rename {
                    input: name.clone(),
                    name,
                };
                Task::none()
            }
            SftpMessage::StartMkdir => {
                self.mode = Mode::Mkdir {
                    input: String::new(),
                };
                Task::none()
            }
            SftpMessage::StartChmod(name) => {
                self.mode = Mode::Chmod {
                    input: String::new(),
                    name,
                };
                Task::none()
            }
            SftpMessage::AskDelete(name) => {
                let is_dir = self.entry(&name).is_some_and(|e| e.is_dir);
                self.mode = Mode::Delete { name, is_dir };
                Task::none()
            }
            SftpMessage::Input(text) => {
                match &mut self.mode {
                    Mode::Rename { input, .. }
                    | Mode::Mkdir { input }
                    | Mode::Chmod { input, .. } => *input = text,
                    _ => {}
                }
                Task::none()
            }
            SftpMessage::Confirm => {
                let commands = match &self.mode {
                    Mode::Rename { name, input } => {
                        let input = input.trim();
                        if input.is_empty() || input.contains('/') {
                            self.error = Some(fl!("sftp-invalid-name"));
                            return (Task::none(), None);
                        }
                        format!(
                            "rename {} {}\n",
                            sftp::quote(&sftp::join(&self.cwd, name)),
                            sftp::quote(&sftp::join(&self.cwd, input))
                        )
                    }
                    Mode::Mkdir { input } => {
                        let input = input.trim();
                        if input.is_empty() || input.contains('/') {
                            self.error = Some(fl!("sftp-invalid-name"));
                            return (Task::none(), None);
                        }
                        format!("mkdir {}\n", sftp::quote(&sftp::join(&self.cwd, input)))
                    }
                    Mode::Chmod { name, input } => {
                        let input = input.trim();
                        let valid = (3..=4).contains(&input.len())
                            && input.chars().all(|c| ('0'..='7').contains(&c));
                        if !valid {
                            self.error = Some(fl!("sftp-invalid-mode"));
                            return (Task::none(), None);
                        }
                        format!(
                            "chmod {input} {}\n",
                            sftp::quote(&sftp::join(&self.cwd, name))
                        )
                    }
                    Mode::Delete { name, is_dir } => format!(
                        "{} {}\n",
                        if *is_dir { "rmdir" } else { "rm" },
                        sftp::quote(&sftp::join(&self.cwd, name))
                    ),
                    Mode::Browse => return (Task::none(), None),
                };
                self.mode = Mode::Browse;
                self.operation(commands)
            }
            SftpMessage::CancelMode => {
                self.mode = Mode::Browse;
                Task::none()
            }
            SftpMessage::OpDone(result) => {
                self.busy = false;
                if let Err(error) = result {
                    self.error = Some(error);
                }
                let cwd = self.cwd.clone();
                self.list(Some(cwd))
            }
            SftpMessage::TransferDone(id, result) => {
                let mut refresh = false;
                if let Some(row) = self.transfers.iter_mut().find(|t| t.id == id) {
                    row.state = match result {
                        Ok(_) => {
                            row.progress = 1.0;
                            refresh = row.upload;
                            TransferState::Done
                        }
                        Err(_) if row.cancel_requested => TransferState::Cancelled,
                        Err(error) => TransferState::Failed(error),
                    };
                    if !row.upload && row.state != TransferState::Done {
                        // Do not leave a partial download behind.
                        let _ = std::fs::remove_file(&row.local);
                    }
                }
                let next = self.pump();
                if refresh {
                    let cwd = self.cwd.clone();
                    Task::batch([next, self.list(Some(cwd))])
                } else {
                    next
                }
            }
            SftpMessage::CancelTransfer(id) => {
                if let Some(row) = self.transfers.iter_mut().find(|t| t.id == id) {
                    match row.state {
                        TransferState::Running(pid) => {
                            row.cancel_requested = true;
                            background::stop(pid);
                        }
                        TransferState::Queued => row.state = TransferState::Cancelled,
                        _ => {}
                    }
                }
                Task::none()
            }
            SftpMessage::ClearTransfers => {
                self.transfers.retain(|t| {
                    matches!(t.state, TransferState::Queued | TransferState::Running(_))
                });
                Task::none()
            }
            SftpMessage::Close => {
                self.stop_all();
                return (Task::none(), Some(SftpRequest::Close));
            }
            SftpMessage::Surface(action) => cosmic::task::message(cosmic::Action::Surface(
                action.map(|m| Message::Sessions(super::panel::SessionsMessage::Sftp(m))),
            )),
        };
        (task, None)
    }

    pub fn view<'a>(
        &'a self,
        window_id: Option<cosmic::iced::window::Id>,
    ) -> Element<'a, SftpMessage> {
        let spacing = cosmic::theme::active().cosmic().spacing;
        let mut column = widget::column::with_capacity(8).spacing(spacing.space_xs);
        column = column.push(
            widget::row::with_capacity(2)
                .push(
                    widget::text::heading(fl!("sftp-title", name = self.name.as_str()))
                        .width(Length::Fill),
                )
                .push(widget::button::text(fl!("sftp-close")).on_press(SftpMessage::Close))
                .align_y(Alignment::Center),
        );
        if let Some(error) = &self.error {
            column = column.push(widget::text::caption(error.clone()));
        }
        if !self.ready {
            if self.error.is_none() {
                column = column.push(widget::text::caption(fl!("sftp-connecting")));
            }
            return column.into();
        }
        column = column
            .push(
                widget::text_input("", &self.path_input)
                    .on_focus(SftpMessage::InputFocus)
                    .on_input(SftpMessage::PathInput)
                    .on_submit(|_| SftpMessage::PathSubmit),
            )
            .push(
                widget::row::with_capacity(4)
                    .push(
                        widget::button::icon(widget::icon::from_name("go-up-symbolic"))
                            .tooltip(fl!("sftp-up"))
                            .on_press(SftpMessage::Up),
                    )
                    .push(
                        widget::button::icon(widget::icon::from_name("view-refresh-symbolic"))
                            .tooltip(fl!("sftp-refresh"))
                            .on_press(SftpMessage::Refresh),
                    )
                    .push(widget::button::text(fl!("sftp-mkdir")).on_press(SftpMessage::StartMkdir))
                    .push(widget::button::text(fl!("sftp-upload")).on_press(SftpMessage::Upload))
                    .align_y(cosmic::iced::Alignment::Center)
                    .spacing(0),
            )
            .push(
                widget::checkbox(self.show_hidden)
                    .label(fl!("sftp-hidden"))
                    .on_toggle(SftpMessage::ShowHidden),
            );

        let form = |label: String, input: &'a str, ok: String| -> Element<'a, SftpMessage> {
            widget::column::with_capacity(3)
                .push(widget::text::caption(label))
                .push(
                    widget::text_input("", input)
                        .on_focus(SftpMessage::InputFocus)
                        .on_input(SftpMessage::Input)
                        .on_submit(|_| SftpMessage::Confirm),
                )
                .push(
                    widget::row::with_capacity(2)
                        .push(widget::button::suggested(ok).on_press(SftpMessage::Confirm))
                        .push(
                            widget::button::standard(fl!("cancel"))
                                .on_press(SftpMessage::CancelMode),
                        )
                        .spacing(spacing.space_xs),
                )
                .spacing(4)
                .into()
        };
        match &self.mode {
            Mode::Browse => {}
            Mode::Rename { name, input } => {
                column = column.push(form(
                    fl!("sftp-rename-label", name = name.as_str()),
                    input,
                    fl!("sftp-rename"),
                ))
            }
            Mode::Mkdir { input } => {
                column = column.push(form(fl!("sftp-mkdir-label"), input, fl!("sftp-mkdir")))
            }
            Mode::Chmod { name, input } => {
                let current = self.entry(name).map(|e| e.mode.clone()).unwrap_or_default();
                column = column.push(form(
                    fl!("sftp-chmod-label", name = name.as_str(), mode = current),
                    input,
                    fl!("sftp-chmod"),
                ))
            }
            Mode::Delete { name, is_dir } => {
                column = column.push(
                    widget::column::with_capacity(2)
                        .push(widget::text::body(if *is_dir {
                            fl!("sftp-delete-dir-body", name = name.as_str())
                        } else {
                            fl!("sftp-delete-file-body", name = name.as_str())
                        }))
                        .push(
                            widget::row::with_capacity(2)
                                .push(
                                    widget::button::destructive(fl!("sessions-delete"))
                                        .on_press(SftpMessage::Confirm),
                                )
                                .push(
                                    widget::button::standard(fl!("cancel"))
                                        .on_press(SftpMessage::CancelMode),
                                )
                                .spacing(spacing.space_xs),
                        )
                        .spacing(4),
                )
            }
        }

        let mut list = widget::column::with_capacity(self.entries.len()).spacing(2);
        if self.busy {
            list = list.push(widget::text::caption(fl!("sessions-loading")));
        }
        for entry in self
            .entries
            .iter()
            .filter(|e| self.show_hidden || !e.name.starts_with('.'))
        {
            let label = if entry.is_dir {
                format!("▸ {}/", entry.name)
            } else {
                format!("{}  · {}", entry.name, size_label(entry.size))
            };
            let name = entry.name.clone();
            let mut menu = Vec::with_capacity(4);
            if !entry.is_dir {
                menu.push((fl!("sftp-download"), SftpMessage::Download(name.clone())));
            }
            menu.push((fl!("sftp-rename"), SftpMessage::StartRename(name.clone())));
            menu.push((fl!("sftp-chmod"), SftpMessage::StartChmod(name.clone())));
            menu.push((fl!("sessions-delete"), SftpMessage::AskDelete(name.clone())));
            let press = if entry.is_dir {
                SftpMessage::Enter(name)
            } else {
                SftpMessage::Download(name)
            };
            let button = widget::tooltip(
                widget::button::custom(widget::text::body(label))
                    .on_press(press)
                    .class(style::Button::MenuItem)
                    .padding([4, 8])
                    .width(Length::Fill),
                widget::text::caption(format!("{}  {}", entry.mode, entry.modified)),
                widget::tooltip::Position::Bottom,
            );
            let items = menu
                .into_iter()
                .map(|(label, message)| {
                    widget::menu::Tree::new(Element::from(
                        widget::menu::menu_button(vec![widget::text(label).into()])
                            .on_press(message),
                    ))
                })
                .collect();
            let mut context = widget::context_menu(button, Some(items))
                .item_width(widget::menu::ItemWidth::Uniform(200))
                .on_surface_action(SftpMessage::Surface);
            if let Some(window_id) = window_id {
                context = context.window_id(window_id);
            }
            list = list.push(context);
        }
        column = column.push(widget::scrollable(list).height(Length::Fill));

        if !self.transfers.is_empty() {
            let mut transfers = widget::column::with_capacity(self.transfers.len() + 1).spacing(4);
            for row in &self.transfers {
                let (status, cancel) = match &row.state {
                    TransferState::Queued => (fl!("sftp-queued"), true),
                    TransferState::Running(_) if row.upload => {
                        (fl!("sftp-uploading", size = size_label(row.total)), true)
                    }
                    TransferState::Running(_) => (format!("{:.0}%", row.progress * 100.0), true),
                    TransferState::Done => (fl!("sftp-done"), false),
                    TransferState::Failed(error) => (error.clone(), false),
                    TransferState::Cancelled => (fl!("sftp-cancelled"), false),
                };
                let arrow = if row.upload { "↑" } else { "↓" };
                let mut line = widget::row::with_capacity(2)
                    .push(
                        widget::text::caption(format!("{arrow} {} · {status}", row.label))
                            .width(Length::Fill),
                    )
                    .align_y(Alignment::Center);
                if cancel {
                    line = line.push(
                        widget::button::text(fl!("cancel"))
                            .on_press(SftpMessage::CancelTransfer(row.id)),
                    );
                }
                transfers = transfers.push(line);
                if matches!(row.state, TransferState::Running(_)) && !row.upload {
                    transfers =
                        transfers.push(widget::progress_bar::determinate_linear(row.progress));
                }
            }
            if !self.has_active_transfers() {
                transfers = transfers.push(
                    widget::button::text(fl!("sftp-clear")).on_press(SftpMessage::ClearTransfers),
                );
            }
            column = column.push(transfers);
        }
        column.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_human_readable() {
        assert_eq!(size_label(512), "512 B");
        assert_eq!(size_label(1536), "1.5 KiB");
        assert_eq!(size_label(3 * 1024 * 1024 * 1024), "3.0 GiB");
    }

    #[test]
    fn uploads_do_not_overwrite_existing_names() {
        let mut view = SftpView::new(
            "s".into(),
            "n".into(),
            SshTarget::default(),
            PathBuf::from("/x"),
        );
        view.entries = vec![
            Entry {
                name: "a.txt".into(),
                is_dir: false,
                size: 1,
                mode: String::new(),
                modified: String::new(),
            },
            Entry {
                name: "a.txt (2)".into(),
                is_dir: false,
                size: 1,
                mode: String::new(),
                modified: String::new(),
            },
        ];
        assert_eq!(view.free_remote_name("a.txt"), "a.txt (3)");
        assert_eq!(view.free_remote_name("b"), "b");
    }
}
