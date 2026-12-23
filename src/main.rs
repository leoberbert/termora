// Copyright 2023 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

use alacritty_terminal::{event::Event as TermEvent, term, term::color::Colors as TermColors, tty};
use cosmic::iced::clipboard::dnd::DndAction;
use cosmic::iced::core::keyboard::key::Named;
use cosmic::iced::keyboard::key::Physical;
use cosmic::widget::menu::action::MenuAction;
use cosmic::widget::menu::key_bind::KeyBind;
use cosmic::widget::pane_grid::Pane;
use cosmic::widget::segmented_button::{InsertPosition, ReorderEvent};
use cosmic::{
    Application, ApplicationExt, Element, action,
    app::{Core, Settings, Task},
    cosmic_config::{self, ConfigSet, CosmicConfigEntry},
    cosmic_theme::{self, Density},
    executor,
    iced::{
        self, Alignment, Color, Event, Length, Limits, Padding, Subscription,
        advanced::graphics::text::font_system,
        clipboard, event,
        futures::SinkExt,
        keyboard::{Event as KeyEvent, Key, Modifiers},
        mouse::{Button as MouseButton, Event as MouseEvent},
        stream, window,
    },
    style,
    widget::{
        self, About, ContextDrawer, DndDestination, PaneGrid, about, button, context_drawer,
        pane_grid, segmented_button,
    },
};
use cosmic::{Apply, surface};
use cosmic_files::dialog::{Dialog, DialogKind, DialogMessage, DialogResult, DialogSettings};
use cosmic_text::{Family, Stretch, Weight, fontdb::FaceInfo};
use localize::LANGUAGE_SORTER;
use std::{
    any::TypeId,
    cell::Cell,
    cmp,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    env,
    error::Error,
    fs,
    io::IsTerminal,
    path::PathBuf,
    process,
    rc::Rc,
    sync::{LazyLock, Mutex, atomic::Ordering},
    time::Duration,
};
use tokio::sync::mpsc;

use config::{
    AppTheme, CONFIG_VERSION, ColorScheme, ColorSchemeId, ColorSchemeKind, Config, Profile,
    ProfileId,
};
mod config;
mod mouse_reporter;

use icon_cache::IconCache;
mod icon_cache;

use key_bind::key_binds;
mod key_bind;

mod shortcuts;

mod broadcast;
mod commands;
mod connections;
mod design;
mod history;
mod host;
mod identity;
mod localize;
mod sessions;
mod tree_view;

use menu::menu_bar;
mod menu;

use terminal::{Terminal, TerminalPaneGrid, TerminalScroll};
mod terminal;

use terminal_box::terminal_box;

use crate::dnd::DndDrop;
use crate::menu::MenuState;
mod terminal_box;

#[cfg(feature = "password_manager")]
mod password_manager;
mod terminal_theme;

mod dnd;

use clap_lex::RawArgs;

static ICON_CACHE: LazyLock<Mutex<IconCache>> = LazyLock::new(|| Mutex::new(IconCache::new()));

/// Width range of a terminal tab, so a few tabs do not stretch across wide
/// windows and many tabs stay readable before overflowing.
const TAB_MIN_WIDTH: u16 = 120;
const TAB_MAX_WIDTH: u16 = 200;

pub fn icon_cache_get(name: &'static str, size: u16) -> widget::icon::Icon {
    let mut icon_cache = ICON_CACHE.lock().unwrap();
    icon_cache.get(name, size)
}

/// Runs application with these settings
#[rustfmt::skip]
fn main() -> Result<(), Box<dyn Error>> {
    // OpenSSH re-executes this binary as a LocalCommand/askpass helper.
    if let Some(code) = connections::helper::dispatch() {
        process::exit(code);
    }
    if let Some(code) = host::dispatch() {
        process::exit(code);
    }
    let raw_args = RawArgs::from_args();
    let mut cursor = raw_args.cursor();

    let mut shell_program_opt = None;
    let mut shell_args = Vec::new();
    let mut daemonize = std::io::stdin().is_terminal();
    let mut working_directory = None;
    // Parse the arguments using clap_lex
    while let Some(arg) = raw_args.next_os(&mut cursor) {
        match arg.to_str() {
            Some("--help") | Some("-h") => {
                print_help();
                return Ok(());
            }
            Some("--version") | Some("-V") => {
                println!(
                    "{} {}",
                    env!("CARGO_PKG_NAME"),
                    env!("CARGO_PKG_VERSION"),
                );
                return Ok(());
            }
            Some(arg_str @ "--working-directory") | Some(arg_str @ "-w") => {
                if let Some(dir_arg) = raw_args.next_os(&mut cursor) {
                    working_directory = Some(PathBuf::from(dir_arg));
                } else {
                    eprintln!("Missing argument for {arg_str}");
                    process::exit(1);
                }
            }
            Some("--no-daemon") => {
                daemonize = false;
            }
            Some("-e") | Some("--command") | Some("--") => {
                // Handle the '--command' or '-e' flag
                break;
            }
            _ => {
                //TODO: should this throw an error?
                log::warn!("ignored argument {:?}", arg);
            }
        }
    }
    // After flags, process remaining shell program and args
    while let Some(arg) = raw_args.next_os(&mut cursor) {
        if shell_program_opt.is_some() {
            shell_args.push(arg.to_string_lossy().to_string());
        } else {
            shell_program_opt = Some(arg.to_string_lossy().to_string());
        }
    }

    // Platform-specific daemonization logic

    #[cfg(all(unix, not(target_os = "redox")))]
    if daemonize {
        match fork::daemon(true, true) {
            Ok(fork::Fork::Child) => (),
            Ok(fork::Fork::Parent(_child_pid)) => process::exit(0),
            Err(err) => {
                eprintln!("failed to daemonize: {:?}", err);
                process::exit(1);
            }
        }
    }

    localize::localize();

    let (config_handler, config) = match cosmic_config::Config::new(App::APP_ID, CONFIG_VERSION) {
        Ok(config_handler) => {
            let config = match Config::get_entry(&config_handler) {
                Ok(ok) => ok,
                Err((errs, config)) => {
                    log::info!("errors loading config: {:?}", errs);
                    config
                }
            };
            (Some(config_handler), config)
        }
        Err(err) => {
            log::error!("failed to create config handler: {}", err);
            (None, Config::default())
        }
    };

    let shortcuts_config = shortcuts::ShortcutsConfig::new(config.shortcuts_custom.clone());

    let shell = shell_program_opt
        .map(|shell_program| host::shell(shell_program, shell_args, &HashMap::new()));
    let startup_options = Some(tty::Options {
        shell,
        working_directory,
        ..tty::Options::default()
    });

    // Terminal config setup
    let term_config = term::Config {
        scrolling_history: 100_000,
        ..term::Config::default()
    };
    // Set up environmental variables for terminal
    tty::setup_env();
    // Override TERM for better compatibility
    unsafe {
        env::set_var("TERM", "xterm-256color");
    }

    // Set settings
    let mut settings = Settings::default();
    settings = settings.theme(config.ui_theme());
    settings = settings.size_limits(Limits::NONE.min_width(360.0).min_height(180.0));

    // Flags
    let flags = Flags {
        config_handler,
        config,
        shortcuts_config,
        startup_options,
        term_config,
    };

    // Run the cosmic app
    cosmic::app::run::<App>(settings, flags)?;

    Ok(())
}

fn print_help() {
    println!(
        r#"{}
Terminal emulator derived from COSMIC Terminal.

Project home page: https://github.com/leoberbert/termora
Options:
  --help                          Show this message
  --version                       Show the version of the application
  -w, --working-directory <dir>   Set the working directory for the terminal
  --no-daemon                     Run in the foreground
  -e, --command <program> [args]  Run a program in the terminal"#,
        identity::APP_NAME,
    );
}

#[derive(Clone, Debug)]
pub struct Flags {
    config_handler: Option<cosmic_config::Config>,
    config: Config,
    shortcuts_config: shortcuts::ShortcutsConfig,
    startup_options: Option<tty::Options>,
    term_config: term::Config,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    About,
    ClearScrollback,
    ColorSchemes(ColorSchemeKind),
    Copy,
    CopyUrlByMenu,
    CopyOrSigint,
    CopyPrimary,
    Find,
    KeyboardShortcuts,
    LaunchUrlByMenu,
    PaneFocusDown,
    PaneFocusLeft,
    PaneFocusRight,
    PaneFocusUp,
    PaneSplitHorizontal,
    PaneSplitVertical,
    PaneToggleMaximized,
    Paste,
    PastePrimary,
    ProfileOpen(ProfileId),
    Profiles,
    SelectAll,
    Settings,
    #[cfg(feature = "password_manager")]
    PasswordManager,
    ShowHeaderBar(bool),
    TabActivate0,
    TabActivate1,
    TabActivate2,
    TabActivate3,
    TabActivate4,
    TabActivate5,
    TabActivate6,
    TabActivate7,
    TabActivate8,
    TabClose,
    TabNew,
    TabNewNoProfile,
    TabNext,
    TabPrev,
    TabMoveLeft,
    TabMoveRight,
    ToggleFullscreen,
    ToggleSessions,
    ToggleBroadcast,
    WindowClose,
    WindowNew,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

impl Action {
    fn message(&self, entity_opt: Option<segmented_button::Entity>) -> Message {
        match self {
            Self::About => Message::ToggleContextPage(ContextPage::About),
            Self::ClearScrollback => Message::ClearScrollback(entity_opt),
            Self::ColorSchemes(color_scheme_kind) => {
                Message::ToggleContextPage(ContextPage::ColorSchemes(*color_scheme_kind))
            }
            Self::Copy => Message::Copy(entity_opt),
            Self::CopyUrlByMenu => Message::CopyUrlByMenu,
            Self::CopyOrSigint => Message::CopyOrSigint(entity_opt),
            Self::CopyPrimary => Message::CopyPrimary(entity_opt),
            Self::Find => Message::Find(true),
            Self::KeyboardShortcuts => Message::ToggleContextPage(ContextPage::KeyboardShortcuts),
            Self::LaunchUrlByMenu => Message::LaunchUrlByMenu,
            Self::PaneFocusDown => Message::PaneFocusAdjacent(pane_grid::Direction::Down),
            Self::PaneFocusLeft => Message::PaneFocusAdjacent(pane_grid::Direction::Left),
            Self::PaneFocusRight => Message::PaneFocusAdjacent(pane_grid::Direction::Right),
            Self::PaneFocusUp => Message::PaneFocusAdjacent(pane_grid::Direction::Up),
            Self::PaneSplitHorizontal => Message::PaneSplit(pane_grid::Axis::Horizontal),
            Self::PaneSplitVertical => Message::PaneSplit(pane_grid::Axis::Vertical),
            Self::PaneToggleMaximized => Message::PaneToggleMaximized,
            #[cfg(feature = "password_manager")]
            Self::PasswordManager => Message::ToggleContextPage(ContextPage::PasswordManager),
            Self::Paste => Message::Paste(entity_opt),
            Self::PastePrimary => Message::PastePrimary(entity_opt),
            Self::ProfileOpen(profile_id) => Message::ProfileOpen(*profile_id),
            Self::Profiles => Message::ToggleContextPage(ContextPage::Profiles),
            Self::SelectAll => Message::SelectAll(entity_opt),
            Self::Settings => Message::ToggleContextPage(ContextPage::Settings),
            Self::ShowHeaderBar(show_headerbar) => Message::ShowHeaderBar(*show_headerbar),
            Self::TabActivate0 => Message::TabActivateJump(0),
            Self::TabActivate1 => Message::TabActivateJump(1),
            Self::TabActivate2 => Message::TabActivateJump(2),
            Self::TabActivate3 => Message::TabActivateJump(3),
            Self::TabActivate4 => Message::TabActivateJump(4),
            Self::TabActivate5 => Message::TabActivateJump(5),
            Self::TabActivate6 => Message::TabActivateJump(6),
            Self::TabActivate7 => Message::TabActivateJump(7),
            Self::TabActivate8 => Message::TabActivateJump(8),
            Self::TabClose => Message::TabClose(entity_opt),
            Self::TabNew => Message::TabNew,
            Self::TabNewNoProfile => Message::TabNewNoProfile,
            Self::TabNext => Message::TabNext,
            Self::TabPrev => Message::TabPrev,
            Self::TabMoveLeft => Message::TabMoveLeft,
            Self::TabMoveRight => Message::TabMoveRight,
            Self::ToggleFullscreen => Message::ToggleFullscreen,
            Self::ToggleSessions => Message::ToggleSessions,
            Self::ToggleBroadcast => Message::BroadcastToggle,
            Self::WindowClose => Message::WindowClose,
            Self::WindowNew => Message::WindowNew,
            Self::ZoomIn => Message::ZoomIn,
            Self::ZoomOut => Message::ZoomOut,
            Self::ZoomReset => Message::ZoomReset,
        }
    }
}

impl MenuAction for Action {
    type Message = Message;

    fn message(&self) -> Message {
        self.message(None)
    }
}

/// Messages that are used specifically by our [`App`].
#[derive(Clone, Debug)]
pub enum Message {
    AppTheme(AppTheme),
    ClearScrollback(Option<segmented_button::Entity>),
    ColorSchemeCollapse,
    ColorSchemeDelete(ColorSchemeKind, ColorSchemeId),
    ColorSchemeExpand(ColorSchemeKind, Option<ColorSchemeId>),
    ColorSchemeExport(ColorSchemeKind, Option<ColorSchemeId>),
    ColorSchemeExportResult(ColorSchemeKind, Option<ColorSchemeId>, DialogResult),
    ColorSchemeImport(ColorSchemeKind),
    ColorSchemeImportResult(ColorSchemeKind, DialogResult),
    ColorSchemeRename(ColorSchemeKind, ColorSchemeId, String),
    ColorSchemeRenameSubmit,
    ColorSchemeTabActivate(widget::segmented_button::Entity),
    Config(Box<Config>),
    Copy(Option<segmented_button::Entity>),
    CopyOrSigint(Option<segmented_button::Entity>),
    CopyPrimary(Option<segmented_button::Entity>),
    CopyUrlByMenu,
    DefaultBoldFontWeight(usize),
    DefaultDimFontWeight(usize),
    DefaultFont(usize),
    DefaultFontSize(usize),
    DefaultFontStretch(usize),
    DefaultFontWeight(usize),
    DefaultZoomStep(usize),
    DialogMessage(Box<DialogMessage>), // DialogMessage is huge, so we use a box to make the size of this enum smaller on the stack
    Drop(Option<(pane_grid::Pane, segmented_button::Entity, DndDrop)>),
    Find(bool),
    FindNext,
    FindPrevious,
    FindSearchValueChanged(String),
    MiddleClick(pane_grid::Pane, Option<segmented_button::Entity>),
    FocusFollowMouse(bool),
    Key(Modifiers, Physical, Key),
    /// A navigation key no widget captured; the session tree takes it when focused.
    TreeKey(tree_view::Nav, Modifiers, Physical, Key),
    /// Escape consumed by a focused field (libcosmic's `on_escape` only sees
    /// unused keys).
    FieldEscape,
    LaunchUrl(String),
    LaunchUrlByMenu,
    Modifiers(Modifiers),
    ShortcutCaptureCancel,
    ShortcutCaptureStart(shortcuts::KeyBindAction),
    ShortcutConflictCancel,
    ShortcutConflictReplace,
    ShortcutRemove(shortcuts::Binding, shortcuts::BindingSource),
    ShortcutReset(shortcuts::KeyBindAction),
    ShortcutSearch(String),
    MouseEnter(pane_grid::Pane),
    Opacity(u8),
    PaneClicked(pane_grid::Pane),
    PaneDragged(pane_grid::DragEvent),
    PaneFocusAdjacent(pane_grid::Direction),
    PaneResized(pane_grid::ResizeEvent),
    PaneSplit(pane_grid::Axis),
    PaneToggleMaximized,
    #[cfg(feature = "password_manager")]
    PasswordManager(password_manager::PasswordManagerMessage),
    #[cfg(feature = "password_manager")]
    PasswordPaste(secstr::SecUtf8, pane_grid::Pane, segmented_button::Entity),
    Paste(Option<segmented_button::Entity>),
    PastePrimary(Option<segmented_button::Entity>),
    PasteValue(Option<segmented_button::Entity>, String),
    Sessions(sessions::panel::SessionsMessage),
    ToggleSessions,
    /// Activity bar: show a side panel view (or hide the panel if it is shown).
    Activity(sessions::panel::View),
    PanelDragStart,
    SftpDragStart,
    /// Reveal the SFTP browser (status bar transfers indicator).
    ShowFiles,
    /// Status bar tunnel counter: open the Tunnels view.
    ShowTunnels,
    /// `ssh -G` was read for a tunnel group about to start.
    TunnelConfigChecked(Box<BackgroundLaunch>, bool, Result<Vec<String>, String>),
    /// A tunnel group did not confirm its forwardings in time.
    TunnelStartTimeout(u64),
    /// Closing with tunnel groups running asks first.
    AskExit(bool),
    ExitConfirm,
    ExitCancel,
    SftpWidthReset,
    PanelDragMove(f32, f32),
    FilesDragStart,
    FilesHeightReset,
    /// Ctrl+Shift+E: show or hide the file manager.
    ToggleFiles,
    FilesRight(bool),
    PanelDragEnd,
    PanelWidthReset,
    WindowSize(f32, f32),
    /// The keyring lookup for an SSH launch finished.
    SshLaunch(
        Box<sessions::LaunchSpec>,
        Option<(pane_grid::Pane, segmented_button::Entity, u64)>,
        Result<Option<secstr::SecUtf8>, String>,
    ),
    SshReconnect(pane_grid::Pane, segmented_button::Entity),
    ReconnectConfirm,
    ReconnectCancel,
    BackgroundLaunch(
        Box<BackgroundLaunch>,
        Result<Option<secstr::SecUtf8>, String>,
    ),
    SessionsDialogResult(sessions::panel::Purpose, DialogResult),
    BroadcastToggle,
    Broadcast(broadcast::Message),
    Commands(commands::panel::Message),
    History(history::panel::Message),
    CommandHistory(bool),
    CommandHistoryDays(usize),
    CommandHistoryEntries(usize),
    /// A panel or bar text field took focus: terminals release the keyboard.
    FieldFocus,
    ConnectionEvent(connections::broker::Event),
    ConnectionEventTx(iced::futures::channel::mpsc::UnboundedSender<connections::broker::Event>),
    ProfileCollapse(ProfileId),
    ProfileCommand(ProfileId, String),
    ProfileDirectory(ProfileId, String),
    ProfileExpand(ProfileId),
    ProfileHold(ProfileId, bool),
    ProfileName(ProfileId, String),
    ProfileNew,
    ProfileOpen(ProfileId),
    ProfileRemove(ProfileId),
    ProfileSyntaxTheme(ProfileId, ColorSchemeKind, usize),
    ProfileTabTitle(ProfileId, String),
    ReorderTab(Pane, ReorderEvent),
    Surface(surface::Action<Message>),
    SelectAll(Option<segmented_button::Entity>),
    ShowAdvancedFontSettings(bool),
    ShowHeaderBar(bool),
    ShowPaneBorders(bool),
    UiDensity(Density),
    SyntaxTheme(ColorSchemeKind, usize),
    SystemThemeChange,
    TabNewInheritWorkingDirectory(bool),
    TabActivate(segmented_button::Entity),
    TabActivateJump(usize),
    TabClose(Option<segmented_button::Entity>),
    /// Tab ids are only unique inside their pane.
    TabCloseIn(pane_grid::Pane, segmented_button::Entity),
    TabContextAction(segmented_button::Entity, Action),
    TabContextMenu(pane_grid::Pane, Option<MenuState>),
    TabNew,
    TabNewNoProfile,
    TabNext,
    TabPrev,
    TabMoveLeft,
    TabMoveRight,
    TermEvent(pane_grid::Pane, segmented_button::Entity, TermEvent),
    TermEventTx(mpsc::UnboundedSender<(pane_grid::Pane, segmented_button::Entity, TermEvent)>),
    ToggleFullscreen,
    ToggleContextPage(ContextPage),
    UpdateDefaultProfile((bool, ProfileId)),
    UseBrightBold(bool),
    WindowClose,
    WindowNew,
    WindowFocused,
    WindowUnfocused,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContextPage {
    About,
    ColorSchemes(ColorSchemeKind),
    KeyboardShortcuts,
    Profiles,
    Settings,
    #[cfg(feature = "password_manager")]
    PasswordManager,
}

#[derive(Clone, Debug)]
struct ShortcutConflict {
    binding: shortcuts::Binding,
    existing_action: shortcuts::KeyBindAction,
    new_action: shortcuts::KeyBindAction,
}

/// The [`App`] stores application-specific state.
pub struct App {
    core: Core,
    about: About,
    pane_model: TerminalPaneGrid,
    config_handler: Option<cosmic_config::Config>,
    config: Config,
    shortcuts_config: shortcuts::ShortcutsConfig,
    key_binds: HashMap<KeyBind, Action>,
    app_themes: Vec<String>,
    densities: Vec<String>,
    font_names: Vec<String>,
    font_size_names: Vec<String>,
    font_sizes: Vec<u16>,
    font_name_faces_map: BTreeMap<String, Vec<FaceInfo>>,
    all_font_weights_vals_names_map: BTreeMap<u16, String>,
    all_font_stretches_vals_names_map: BTreeMap<Stretch, String>,
    curr_font_weight_names: Vec<String>,
    curr_font_weights: Vec<u16>,
    curr_font_stretch_names: Vec<String>,
    curr_font_stretches: Vec<Stretch>,
    zoom_step_names: Vec<String>,
    zoom_steps: Vec<u16>,
    theme_names_dark: Vec<String>,
    theme_names_light: Vec<String>,
    themes: HashMap<(String, ColorSchemeKind), TermColors>,
    context_page: ContextPage,
    dialog_opt: Option<Dialog<Message>>,
    terminal_ids: HashMap<pane_grid::Pane, widget::Id>,
    find: bool,
    find_search_id: widget::Id,
    find_search_value: String,
    term_event_tx_opt:
        Option<mpsc::UnboundedSender<(pane_grid::Pane, segmented_button::Entity, TermEvent)>>,
    startup_options: Option<tty::Options>,
    term_config: term::Config,
    color_scheme_errors: Vec<String>,
    color_scheme_expanded: Option<(ColorSchemeKind, Option<ColorSchemeId>)>,
    color_scheme_renaming: Option<(ColorSchemeKind, ColorSchemeId, String)>,
    color_scheme_rename_id: widget::Id,
    color_scheme_tab_model: widget::segmented_button::SingleSelectModel,
    profile_expanded: Option<ProfileId>,
    show_advanced_font_settings: bool,
    shortcut_capture: Option<shortcuts::KeyBindAction>,
    shortcut_conflict: Option<ShortcutConflict>,
    shortcut_search_focus: Cell<bool>,
    shortcut_search_id: widget::Id,
    shortcut_search_regex: Option<regex::Regex>,
    shortcut_search_value: String,
    modifiers: Modifiers,
    #[cfg(feature = "password_manager")]
    password_mgr: password_manager::PasswordManager,
    sessions: sessions::panel::SessionsPanel,
    /// Panel width while its resize handle is dragged.
    panel_drag: Option<f32>,
    /// Closing the window was asked while tunnels run; `true` when it came
    /// from closing the last tab (a new tab replaces it if the user stays).
    exit_prompt: Option<bool>,
    /// Width of the docked SFTP panel while its handle is dragged.
    sftp_drag: Option<f32>,
    /// Bottom file manager drag: pointer y when it started (set by the first
    /// move), height then, current height.
    files_drag: Option<(Option<f32>, f32, f32)>,
    /// A panel control (tree, field, file browser) has the keyboard; terminal
    /// refocusing (e.g. on title changes) must not take it back.
    panel_focus: bool,
    window_width: f32,
    window_height: f32,
    /// Started with the first SSH connection.
    ssh_broker: Option<connections::broker::Broker>,
    connection_event_tx:
        Option<iced::futures::channel::mpsc::UnboundedSender<connections::broker::Event>>,
    next_connection_id: u64,
    /// Tunnels and SFTP control connections, by attempt id.
    background: HashMap<u64, BackgroundRun>,
    broadcast: broadcast::Broadcast,
    commands: commands::panel::CommandsPanel,
    history: history::panel::HistoryPanel,
    /// Latest start of each tunnel group and of the file manager.
    tunnel_attempts: HashMap<String, u64>,
    sftp_attempt: u64,
    reconnect_prompt: Option<ReconnectPrompt>,
}

/// Identifies a local terminal (stored as tab data), from the same counter as
/// connection ids. SSH terminals are identified by their connection.
struct LocalTerminal(u64);

/// Reconnecting would lead to another destination than the tab had.
struct ReconnectPrompt {
    pane: pane_grid::Pane,
    entity: segmented_button::Entity,
    from: String,
    to: String,
}

#[derive(Default)]
struct SshHooks {
    token: Option<String>,
    local_command: Option<String>,
    env: HashMap<String, String>,
}

struct BackgroundRun {
    session_id: String,
    pid: u32,
    token: Option<String>,
    /// Control socket, for SFTP runs.
    sftp: Option<PathBuf>,
    stopping: bool,
    /// Stopped because its forwardings were not confirmed in time.
    timed_out: bool,
}

/// How long a tunnel group may take to confirm its forwardings, on top of
/// the session's own connect timeout.
const TUNNEL_START_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub enum BackgroundLaunch {
    Tunnels {
        /// Tells this start from a later one of the same group.
        attempt: u64,
        session_id: String,
        name: String,
        target: connections::ssh::SshTarget,
        tunnels: Vec<connections::tunnels::Tunnel>,
    },
    Sftp {
        attempt: u64,
        session_id: String,
        name: String,
        target: connections::ssh::SshTarget,
    },
}

/// Icon currently shown for a tab's connection state.
struct TabIcon(&'static str);

impl App {
    fn theme_names(&self, color_scheme_kind: ColorSchemeKind) -> &Vec<String> {
        match color_scheme_kind {
            ColorSchemeKind::Dark => &self.theme_names_dark,
            ColorSchemeKind::Light => &self.theme_names_light,
        }
    }

    fn update_color_schemes(&mut self) {
        self.themes = terminal_theme::terminal_themes();
        for &color_scheme_kind in &[ColorSchemeKind::Dark, ColorSchemeKind::Light] {
            for (color_scheme_name, color_scheme_id) in
                self.config.color_scheme_names(color_scheme_kind)
            {
                if let Some(color_scheme) = self
                    .config
                    .color_schemes(color_scheme_kind)
                    .get(&color_scheme_id)
                    && self
                        .themes
                        .insert(
                            (color_scheme_name.clone(), color_scheme_kind),
                            color_scheme.into(),
                        )
                        .is_some()
                {
                    log::warn!(
                        "custom {:?} color scheme {:?} replaces builtin one",
                        color_scheme_kind,
                        color_scheme_name
                    );
                }
            }
        }

        self.theme_names_dark.clear();
        self.theme_names_light.clear();
        for (name, color_scheme_kind) in self.themes.keys() {
            match *color_scheme_kind {
                ColorSchemeKind::Dark => {
                    self.theme_names_dark.push(name.clone());
                }
                ColorSchemeKind::Light => {
                    self.theme_names_light.push(name.clone());
                }
            }
        }
        self.theme_names_dark
            .sort_by(|a, b| LANGUAGE_SORTER.compare(a, b));
        self.theme_names_light
            .sort_by(|a, b| LANGUAGE_SORTER.compare(a, b));
    }

    fn reset_terminal_panes_zoom(&mut self) {
        for (_pane, tab_model) in self.pane_model.panes.iter() {
            for entity in tab_model.iter() {
                if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                    let mut terminal = terminal.lock().unwrap();
                    terminal.set_zoom_adj(0);
                }
            }
        }
    }

    fn reset_active_pane_zoom(&mut self) {
        if let Some(tab_model) = self.pane_model.active() {
            for entity in tab_model.iter() {
                if tab_model.is_active(entity)
                    && let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity)
                {
                    terminal.lock().unwrap().set_zoom_adj(0);
                }
            }
        }
    }

    fn save_shortcuts_custom(&mut self) {
        self.config.shortcuts_custom = self.shortcuts_config.custom.clone();
        match &self.config_handler {
            Some(config_handler) => {
                if let Err(err) =
                    config_handler.set("shortcuts_custom", &self.config.shortcuts_custom)
                {
                    log::warn!("failed to save shortcuts custom config: {}", err);
                }
            }
            None => {
                log::warn!("failed to save shortcuts custom config: no config handler");
            }
        }
        self.key_binds = key_binds(&self.shortcuts_config);
    }

    fn apply_shortcut_binding(
        &mut self,
        binding: shortcuts::Binding,
        action: shortcuts::KeyBindAction,
    ) {
        self.shortcuts_config.custom.0.insert(binding, action);
        self.save_shortcuts_custom();
    }

    fn begin_shortcut_conflict(&mut self, conflict: ShortcutConflict) {
        self.shortcut_conflict = Some(conflict);
    }

    fn clear_shortcut_conflict(&mut self) {
        self.shortcut_conflict = None;
    }

    fn shortcut_page_toggle(&mut self) {
        self.shortcut_capture = None;
        self.clear_shortcut_conflict();
        self.shortcut_search_focus.set(self.core.show_context());
        self.shortcut_search_regex = None;
        self.shortcut_search_value.clear();
    }

    fn update_config(&mut self) -> Task<Message> {
        let theme = self.config.ui_theme();

        // Update color schemes
        self.update_color_schemes();

        // Update terminal window background color
        {
            let color = Color::from(theme.cosmic().background(theme.transparent).base);
            let bytes = color.into_rgba8();
            let data = u32::from(bytes[2])
                | (u32::from(bytes[1]) << 8)
                | (u32::from(bytes[0]) << 16)
                | 0xFF000000;
            terminal::WINDOW_BG_COLOR.store(data, Ordering::SeqCst);
        }

        // Set config of all tabs
        let color_scheme_kind = self.config.color_scheme_kind(&theme);
        for (_pane, tab_model) in self.pane_model.panes.iter() {
            for entity in tab_model.iter() {
                if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                    let mut terminal = terminal.lock().unwrap();
                    terminal.set_config(&self.config, color_scheme_kind, &self.themes);
                }
            }
        }

        // Set headerbar state
        self.core.window.show_headerbar = self.config.show_headerbar;

        // Update application theme
        cosmic::command::set_theme(theme)
    }

    fn update_render_active_pane_zoom(&mut self, zoom_message: Message) -> Task<Message> {
        // skip writing config to fs when zoom in/ out
        // recalculate the pane due to the changes of zoom_adj value
        // but only for the active pane/tab
        let color_scheme_kind = self.config.color_scheme_kind(self.core.system_theme());
        if let Some(tab_model) = self.pane_model.active() {
            for entity in tab_model.iter() {
                if tab_model.is_active(entity)
                    && let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity)
                {
                    let mut terminal = terminal.lock().unwrap();
                    let current_zoom_adj = terminal.zoom_adj();
                    match zoom_message {
                        Message::ZoomIn => {
                            terminal.set_zoom_adj(current_zoom_adj.saturating_add(1))
                        }
                        Message::ZoomOut => {
                            terminal.set_zoom_adj(current_zoom_adj.saturating_sub(1))
                        }
                        _ => {}
                    }
                    terminal.set_config(&self.config, color_scheme_kind, &self.themes);
                }
            }
        }
        Task::none()
    }

    fn save_color_schemes(&mut self, color_scheme_kind: ColorSchemeKind) -> Task<Message> {
        // Optimized for just saving color_schemes
        if let Some(ref config_handler) = self.config_handler
            && let Err(err) = config_handler.set(
                match color_scheme_kind {
                    ColorSchemeKind::Dark => "color_schemes_dark",
                    ColorSchemeKind::Light => "color_schemes_light",
                },
                self.config.color_schemes(color_scheme_kind),
            )
        {
            log::error!("failed to save config: {}", err);
        }
        self.update_color_schemes();
        Task::none()
    }

    fn save_profiles(&mut self) -> Task<Message> {
        // Optimized for just saving profiles
        if let Some(ref config_handler) = self.config_handler {
            match config_handler.set("profiles", &self.config.profiles) {
                Ok(()) => {}
                Err(err) => {
                    log::error!("failed to save config: {}", err);
                }
            }
        }
        Task::none()
    }

    fn update_focus(&self) -> Task<Message> {
        if self.find {
            widget::text_input::focus(self.find_search_id.clone())
        } else if self.core.show_context() {
            // Right now we only care about the KeyboardShortcuts context page, so we use a simple if.
            // In the future if we are to care about other conext pages, we could switch this to a match
            // statement instead to be cleaner.
            if self.context_page == ContextPage::KeyboardShortcuts
                && self.shortcut_search_focus.get()
            {
                self.shortcut_search_focus.set(false);
                return widget::text_input::focus(self.shortcut_search_id.clone());
            }

            Task::none()
        } else if self.panel_focus {
            Task::none()
        } else if let Some(terminal_id) = self.terminal_ids.get(&self.pane_model.focused()).cloned()
        {
            widget::text_input::focus(terminal_id)
        } else {
            Task::none()
        }
    }

    // Call this any time the tab changes
    fn update_title(&mut self, pane: Option<pane_grid::Pane>) -> Task<Message> {
        let pane = pane.unwrap_or(self.pane_model.focused());
        if let Some(tab_model) = self.pane_model.panes.get(pane) {
            let active = tab_model.active();
            // The window title keeps the shell's full title; tabs show it compact.
            let title = tab_model
                .data::<FullTitle>(active)
                .map(|t| t.0.as_str())
                .or_else(|| tab_model.text(active));
            let (header_title, window_title) = match title {
                Some(tab_title) => (
                    tab_title.to_string(),
                    format!("{tab_title} — {}", identity::APP_NAME),
                ),
                None => (String::new(), identity::APP_NAME.to_string()),
            };
            self.set_header_title(header_title);
            Task::batch([
                if let Some(window_id) = self.core.main_window_id() {
                    self.set_window_title(window_title, window_id)
                } else {
                    Task::none()
                },
                self.update_focus(),
            ])
        } else {
            log::error!("Failed to get the specific pane");
            Task::batch([
                if let Some(window_id) = self.core.main_window_id() {
                    self.set_window_title(identity::APP_NAME.to_string(), window_id)
                } else {
                    Task::none()
                },
                self.update_focus(),
            ])
        }
    }

    fn set_curr_font_weights_and_stretches(&mut self) {
        // check if config font_name is available first, if not, set it to first name in list
        if !self.font_names.contains(&self.config.font_name) {
            log::error!("'{}' is not in the font list", self.config.font_name);
            log::error!("setting font name to '{}'", self.font_names[0]);
            let _ = self.update(Message::DefaultFont(0));
        }

        let curr_font_faces = &self.font_name_faces_map[&self.config.font_name];

        self.curr_font_stretches = curr_font_faces
            .iter()
            .map(|face| face.stretch)
            .collect::<BTreeSet<_>>() // remove duplicates and sort
            .into_iter()
            .collect();

        self.curr_font_stretch_names = self
            .curr_font_stretches
            .iter()
            .map(|stretch| &self.all_font_stretches_vals_names_map[stretch])
            .cloned()
            .collect::<Vec<_>>();

        if !self
            .curr_font_stretches
            .contains(&self.config.typed_font_stretch())
        {
            self.config.font_stretch = Stretch::Normal.to_number();
        }

        let curr_weights = |conf_stretch| {
            curr_font_faces
                .iter()
                .filter(|face| face.stretch == conf_stretch)
                .map(|face| face.weight.0)
                .collect::<BTreeSet<_>>() // remove duplicates and sort
                .into_iter()
                .collect()
        };

        self.curr_font_weights = curr_weights(self.config.typed_font_stretch());

        if self.curr_font_weights.is_empty() {
            // stretch fallback
            self.config.font_stretch = Stretch::Normal.to_number();
        }

        self.curr_font_weights = curr_weights(self.config.typed_font_stretch());
        assert!(!self.curr_font_weights.is_empty());

        self.curr_font_weight_names = self
            .curr_font_weights
            .iter()
            .map(|weight| &self.all_font_weights_vals_names_map[weight])
            .cloned()
            .collect::<Vec<_>>();

        if !self.curr_font_weights.contains(&self.config.font_weight) {
            self.config.font_weight = Weight::NORMAL.0;
        }

        if !self
            .curr_font_weights
            .contains(&self.config.dim_font_weight)
        {
            self.config.dim_font_weight = Weight::NORMAL.0;
        }

        if !self
            .curr_font_weights
            .contains(&self.config.bold_font_weight)
        {
            self.config.bold_font_weight = Weight::NORMAL.0;
        }
    }

    fn color_schemes(&self, color_scheme_kind: ColorSchemeKind) -> Element<'_, Message> {
        let cosmic_theme::Spacing { space_xxxs, .. } = self.core().system_theme().cosmic().spacing;

        let mut sections = Vec::with_capacity(3 + self.color_scheme_errors.len());

        sections.push(
            widget::tab_bar::horizontal(&self.color_scheme_tab_model)
                .on_activate(Message::ColorSchemeTabActivate)
                .into(),
        );

        let mut section = widget::settings::section();
        let builtin_name = format!("COSMIC {:?}", color_scheme_kind);
        let color_scheme_names = self.config.color_scheme_names(color_scheme_kind);
        for (color_scheme_name, color_scheme_id_opt) in std::iter::once((builtin_name, None)).chain(
            color_scheme_names
                .into_iter()
                .map(|(name, id)| (name, Some(id))),
        ) {
            let expanded =
                self.color_scheme_expanded == Some((color_scheme_kind, color_scheme_id_opt));
            let renaming = match &self.color_scheme_renaming {
                Some((kind, id, value))
                    if kind == &color_scheme_kind && Some(id) == color_scheme_id_opt.as_ref() =>
                {
                    Some(value)
                }
                _ => None,
            };

            let button = if expanded {
                widget::button::custom(icon_cache_get("view-more-symbolic", 16))
                    .on_press(Message::ColorSchemeCollapse)
            } else {
                widget::button::custom(icon_cache_get("view-more-symbolic", 16)).on_press(
                    Message::ColorSchemeExpand(color_scheme_kind, color_scheme_id_opt),
                )
            }
            .class(style::Button::Icon);

            let mut popover = widget::popover(named(button, fl!("color-scheme-options")));
            if expanded {
                let menu = menu::color_scheme_menu(
                    color_scheme_kind,
                    color_scheme_id_opt,
                    &color_scheme_name,
                );
                popover = popover
                    .popup(menu)
                    .position(widget::popover::Position::Bottom);
            }

            let item = match renaming {
                Some(value) => widget::settings::item_row(vec![
                    widget::text_input("", value)
                        .id(self.color_scheme_rename_id.clone())
                        .on_input(move |value| {
                            Message::ColorSchemeRename(
                                color_scheme_kind,
                                color_scheme_id_opt.expect("trying to rename builtin color scheme"),
                                value,
                            )
                        })
                        .on_submit(|_| Message::ColorSchemeRenameSubmit)
                        .into(),
                    popover.into(),
                ]),
                None => widget::settings::item::builder(color_scheme_name).control(popover),
            };
            section = section.add(item);
        }
        sections.push(section.into());

        sections.push(
            widget::row::with_children(vec![
                widget::space::horizontal().into(),
                widget::button::standard(fl!("import"))
                    .on_press(Message::ColorSchemeImport(color_scheme_kind))
                    .into(),
            ])
            .into(),
        );

        for error in &self.color_scheme_errors {
            sections.push(
                widget::row::with_children(vec![
                    icon_cache_get("dialog-error-symbolic", 16)
                        .class(style::Svg::Custom(Rc::new(|theme| {
                            let cosmic = theme.cosmic();
                            widget::svg::Style {
                                color: Some(cosmic.destructive_text_color().into()),
                            }
                        })))
                        .into(),
                    widget::text::body(error)
                        .class(style::Text::Custom(|theme| {
                            let cosmic = theme.cosmic();
                            //TODO: re-export in libcosmic
                            iced::widget::text::Style {
                                color: Some(cosmic.destructive_text_color().into()),
                                ..Default::default()
                            }
                        }))
                        .into(),
                ])
                .spacing(space_xxxs)
                .into(),
            );
        }

        widget::settings::view_column(sections).into()
    }

    fn keyboard_shortcuts(&self) -> Element<'_, Message> {
        let cosmic_theme::Spacing {
            space_xxs,
            space_s,
            space_m,
            space_l,
            space_xl,
            ..
        } = self.core().system_theme().cosmic().spacing;

        let pad_action = [space_xxs, space_m];
        let div_action = space_s;
        let pad_binding = [space_xxs, space_xl];
        let div_binding = space_l;

        let mut groups = Vec::new();
        //TODO: fix text input focus going outside bounds
        groups.push(widget::space::horizontal().into());
        groups.push(
            widget::text_input::search_input(fl!("type-to-search"), &self.shortcut_search_value)
                .id(self.shortcut_search_id.clone())
                .on_input(Message::ShortcutSearch)
                .into(),
        );

        for group in shortcuts::shortcut_groups() {
            let mut list = widget::list::list_column();

            let mut found_actions = false;
            for action in group.actions {
                let action_label = shortcuts::action_label(action);
                if let Some(regex) = &self.shortcut_search_regex
                    && regex.find(&action_label).is_none()
                {
                    continue;
                }
                found_actions = true;

                let (bindings, changed) = self.shortcuts_config.bindings_for_action(action);

                let mut buttons = widget::row::with_capacity(2);
                if changed {
                    buttons = buttons.push(widget::tooltip(
                        widget::button::custom(icon_cache_get("edit-undo-symbolic", 16))
                            .class(style::Button::Icon)
                            .on_press(Message::ShortcutReset(action)),
                        widget::text::body(fl!("reset-to-default")),
                        widget::tooltip::Position::Top,
                    ));
                }
                buttons = buttons.push(widget::tooltip(
                    widget::button::custom(icon_cache_get("list-add-symbolic", 16))
                        .class(style::Button::Icon)
                        .on_press(Message::ShortcutCaptureStart(action)),
                    widget::text::body(fl!("add-another-keybinding")),
                    widget::tooltip::Position::Top,
                ));

                list = list.list_item_padding(pad_action);
                list = list.divider_padding(div_action);
                list = list.add(widget::settings::item_row(vec![
                    widget::text::heading(action_label)
                        .width(Length::Fill)
                        .into(),
                    buttons.into(),
                ]));

                if bindings.is_empty() {
                    list = list.list_item_padding(pad_binding);
                    list = list.add(widget::text::body(fl!("no-shortcuts")));
                    list = list.divider_padding(div_binding);
                } else {
                    for resolved in bindings {
                        list = list.list_item_padding(pad_binding);
                        list = list.add(
                            widget::settings::item::builder(shortcuts::binding_display(
                                &resolved.binding,
                            ))
                            .control(named(
                                widget::button::custom(icon_cache_get("edit-delete-symbolic", 16))
                                    .class(style::Button::Icon)
                                    .on_press(Message::ShortcutRemove(
                                        resolved.binding.clone(),
                                        resolved.source,
                                    )),
                                fl!("shortcut-remove"),
                            )),
                        );
                        list = list.divider_padding(div_binding);
                    }
                }

                if self.shortcut_capture == Some(action) {
                    list = list.list_item_padding(pad_binding);
                    list = list.add(
                        widget::settings::item_row(vec![
                            widget::text::body(fl!("shortcut-capture-hint"))
                                .width(Length::Fill)
                                .into(),
                            widget::button::text(fl!("cancel"))
                                .on_press(Message::ShortcutCaptureCancel)
                                .into(),
                        ])
                        .spacing(space_xxs),
                    );
                    list = list.divider_padding(div_binding);
                }
            }

            if found_actions {
                groups.push(
                    widget::settings::section::with_column(list)
                        .title(group.title)
                        .into(),
                );
            }
        }

        widget::settings::view_column(groups).into()
    }

    fn profiles(&self) -> Element<'_, Message> {
        let cosmic_theme::Spacing {
            space_s,
            space_xs,
            space_xxs,
            space_xxxs,
            ..
        } = self.core().system_theme().cosmic().spacing;

        let mut sections = Vec::with_capacity(2);

        if !self.config.profiles.is_empty() {
            let mut profiles_section = widget::settings::section();
            for (profile_name, profile_id) in self.config.profile_names() {
                let Some(profile) = self.config.profiles.get(&profile_id) else {
                    continue;
                };

                let expanded = self.profile_expanded == Some(profile_id);

                profiles_section = profiles_section.add(
                    widget::settings::item::builder(profile_name).control(
                        widget::row::with_children(vec![
                            named(
                                widget::button::custom(icon_cache_get("edit-delete-symbolic", 16))
                                    .on_press(Message::ProfileRemove(profile_id))
                                    .class(style::Button::Icon),
                                fl!("profile-remove"),
                            ),
                            named(
                                if expanded {
                                    widget::button::custom(icon_cache_get("go-up-symbolic", 16))
                                        .on_press(Message::ProfileCollapse(profile_id))
                                } else {
                                    widget::button::custom(icon_cache_get("go-down-symbolic", 16))
                                        .on_press(Message::ProfileExpand(profile_id))
                                }
                                .class(style::Button::Icon),
                                expand_label(expanded),
                            ),
                        ])
                        .align_y(Alignment::Center)
                        .spacing(space_xxs),
                    ),
                );

                if expanded {
                    let dark_selected = self
                        .theme_names_dark
                        .iter()
                        .position(|theme_name| theme_name == &profile.syntax_theme_dark);
                    let light_selected = self
                        .theme_names_light
                        .iter()
                        .position(|theme_name| theme_name == &profile.syntax_theme_light);

                    let expanded_section = widget::settings::section()
                        .add(
                            widget::column::with_children(vec![
                                widget::column::with_children(vec![
                                    widget::text(fl!("name")).into(),
                                    widget::text_input("", &profile.name)
                                        .on_input(move |text| {
                                            Message::ProfileName(profile_id, text)
                                        })
                                        .on_paste(move |text| {
                                            Message::ProfileName(profile_id, text)
                                        })
                                        .into(),
                                ])
                                .spacing(space_xxxs)
                                .into(),
                                widget::column::with_children(vec![
                                    widget::text(fl!("command-line")).into(),
                                    widget::text_input("", &profile.command)
                                        .on_input(move |text| {
                                            Message::ProfileCommand(profile_id, text)
                                        })
                                        .on_paste(move |text| {
                                            Message::ProfileCommand(profile_id, text)
                                        })
                                        .into(),
                                ])
                                .spacing(space_xxxs)
                                .into(),
                                widget::column::with_children(vec![
                                    widget::text(fl!("working-directory")).into(),
                                    widget::text_input("", &profile.working_directory)
                                        .on_input(move |text| {
                                            Message::ProfileDirectory(profile_id, text)
                                        })
                                        .on_paste(move |text| {
                                            Message::ProfileDirectory(profile_id, text)
                                        })
                                        .into(),
                                ])
                                .spacing(space_xxxs)
                                .into(),
                                widget::column::with_children(vec![
                                    widget::text(fl!("tab-title")).into(),
                                    widget::text_input("", &profile.tab_title)
                                        .on_input(move |text| {
                                            Message::ProfileTabTitle(profile_id, text)
                                        })
                                        .on_paste(move |text| {
                                            Message::ProfileTabTitle(profile_id, text)
                                        })
                                        .into(),
                                    widget::text::caption(fl!("tab-title-description")).into(),
                                ])
                                .spacing(space_xxxs)
                                .into(),
                            ])
                            .padding([0, space_s])
                            .spacing(space_xs),
                        )
                        .add(
                            //TODO: rename to color-scheme-dark?
                            widget::settings::item::builder(fl!("syntax-dark")).control(
                                widget::dropdown::popup_dropdown(
                                    &self.theme_names_dark,
                                    dark_selected,
                                    move |theme_i| {
                                        Message::ProfileSyntaxTheme(
                                            profile_id,
                                            ColorSchemeKind::Dark,
                                            theme_i,
                                        )
                                    },
                                    self.core.main_window_id().unwrap_or(window::Id::RESERVED),
                                    Message::Surface,
                                    |a| a,
                                ),
                            ),
                        )
                        .add(
                            //TODO: rename to color-scheme-light?
                            widget::settings::item::builder(fl!("syntax-light")).control(
                                widget::dropdown(
                                    &self.theme_names_light,
                                    light_selected,
                                    move |theme_i| {
                                        Message::ProfileSyntaxTheme(
                                            profile_id,
                                            ColorSchemeKind::Light,
                                            theme_i,
                                        )
                                    },
                                ),
                            ),
                        )
                        .add(
                            widget::settings::item::builder(fl!("make-default")).control(
                                widget::toggler(
                                    self.get_default_profile().is_some_and(|p| p == profile_id),
                                )
                                .on_toggle(move |t| Message::UpdateDefaultProfile((t, profile_id))),
                            ),
                        )
                        .add(
                            widget::row::with_children(vec![
                                widget::column::with_children(vec![
                                    widget::text(fl!("hold")).into(),
                                    widget::text::caption(fl!("remain-open")).into(),
                                ])
                                .spacing(space_xxxs)
                                .into(),
                                widget::space::horizontal().into(),
                                widget::toggler(profile.drain_on_exit)
                                    .on_toggle(move |t| Message::ProfileHold(profile_id, t))
                                    .into(),
                            ])
                            .align_y(Alignment::Center)
                            .padding([0, space_s]),
                        );

                    let padding = Padding {
                        top: 0.0,
                        bottom: 0.0,
                        left: space_s.into(),
                        right: space_s.into(),
                    };
                    profiles_section =
                        profiles_section.add(widget::container(expanded_section).padding(padding))
                }
            }
            sections.push(profiles_section.into());
        }

        let add_profile = widget::row::with_children(vec![
            widget::space::horizontal().into(),
            widget::button::standard(fl!("add-profile"))
                .on_press(Message::ProfileNew)
                .into(),
        ]);
        sections.push(add_profile.into());

        widget::settings::view_column(sections).into()
    }

    fn settings(&self) -> Element<'_, Message> {
        let t = self.core().system_theme();
        let app_theme_selected = AppTheme::ALL
            .iter()
            .position(|t| *t == self.config.app_theme)
            .unwrap_or(0);
        let dark_selected = self
            .theme_names_dark
            .iter()
            .position(|theme_name| theme_name == &self.config.syntax_theme_dark);
        let light_selected = self
            .theme_names_light
            .iter()
            .position(|theme_name| theme_name == &self.config.syntax_theme_light);
        let font_selected = {
            let mut font_system = font_system().write().unwrap();
            let current_font_name = font_system.raw().db().family_name(&Family::Monospace);
            self.font_names
                .iter()
                .position(|font_name| font_name == current_font_name)
        };
        let font_size_selected = self
            .font_sizes
            .iter()
            .position(|font_size| font_size == &self.config.font_size);
        let font_stretch_selected = self
            .curr_font_stretches
            .iter()
            .position(|font_stretch| font_stretch == &self.config.typed_font_stretch());
        let font_weight_selected = self
            .curr_font_weights
            .iter()
            .position(|font_weight| font_weight == &self.config.font_weight);
        let dim_font_weight_selected = self
            .curr_font_weights
            .iter()
            .position(|font_weight| font_weight == &self.config.dim_font_weight);
        let bold_font_weight_selected = self
            .curr_font_weights
            .iter()
            .position(|font_weight| font_weight == &self.config.bold_font_weight);
        let zoom_step_selected = self
            .zoom_steps
            .iter()
            .position(|zoom_step| zoom_step == &self.config.font_size_zoom_step_mul_100);

        let appearance_section = widget::settings::section()
            .title(fl!("appearance"))
            .add(
                widget::settings::item::builder(fl!("theme")).control(widget::dropdown(
                    &self.app_themes,
                    Some(app_theme_selected),
                    move |index| {
                        Message::AppTheme(
                            AppTheme::ALL
                                .get(index)
                                .copied()
                                .unwrap_or(AppTheme::System),
                        )
                    },
                )),
            )
            .add(
                widget::settings::item::builder(fl!("files-position"))
                    .description(fl!("files-position-description"))
                    .toggler(self.config.files_right, Message::FilesRight),
            )
            .add(
                widget::settings::item::builder(fl!("density"))
                    .description(fl!("density-description"))
                    .control(widget::dropdown(
                        &self.densities,
                        Some(match self.config.density {
                            Density::Compact => 0,
                            Density::Standard => 1,
                            Density::Spacious => 2,
                        }),
                        |index| {
                            Message::UiDensity(match index {
                                0 => Density::Compact,
                                2 => Density::Spacious,
                                _ => Density::Standard,
                            })
                        },
                    )),
            )
            .add(
                //TODO: rename to color-scheme-dark?
                widget::settings::item::builder(fl!("syntax-dark")).control(widget::dropdown(
                    &self.theme_names_dark,
                    dark_selected,
                    move |index| Message::SyntaxTheme(ColorSchemeKind::Dark, index),
                )),
            )
            .add(
                //TODO: rename to color-scheme-light?
                widget::settings::item::builder(fl!("syntax-light")).control(widget::dropdown(
                    &self.theme_names_light,
                    light_selected,
                    move |index| Message::SyntaxTheme(ColorSchemeKind::Light, index),
                )),
            )
            .add(
                widget::settings::item::builder(fl!("default-zoom-step")).control(
                    widget::dropdown(&self.zoom_step_names, zoom_step_selected, |index| {
                        Message::DefaultZoomStep(index)
                    }),
                ),
            )
            .add_maybe((!t.transparent).then(|| {
                widget::settings::item::builder(fl!("opacity"))
                    .description(format!("{}%", self.config.opacity))
                    .control(widget::slider(0..=100, self.config.opacity, |opacity| {
                        Message::Opacity(opacity)
                    }))
            }));

        let mut font_section = widget::settings::section()
            .title(fl!("font"))
            .add(
                widget::settings::item::builder(fl!("default-font")).control(widget::dropdown(
                    &self.font_names,
                    font_selected,
                    Message::DefaultFont,
                )),
            )
            .add(
                widget::settings::item::builder(fl!("default-font-size")).control(
                    widget::dropdown(&self.font_size_names, font_size_selected, |index| {
                        Message::DefaultFontSize(index)
                    }),
                ),
            )
            .add(
                widget::settings::item::builder(fl!("advanced-font-settings")).control(named(
                    if self.show_advanced_font_settings {
                        widget::button::custom(icon_cache_get("go-up-symbolic", 16))
                            .on_press(Message::ShowAdvancedFontSettings(false))
                    } else {
                        widget::button::custom(icon_cache_get("go-down-symbolic", 16))
                            .on_press(Message::ShowAdvancedFontSettings(true))
                    }
                    .class(style::Button::Icon),
                    expand_label(self.show_advanced_font_settings),
                )),
            );

        let advanced_font_settings = || {
            let section = widget::settings::section()
                .add(
                    widget::settings::item::builder(fl!("default-font-stretch")).control(
                        widget::dropdown(
                            &self.curr_font_stretch_names,
                            font_stretch_selected,
                            Message::DefaultFontStretch,
                        ),
                    ),
                )
                .add(
                    widget::settings::item::builder(fl!("default-font-weight")).control(
                        widget::dropdown(
                            &self.curr_font_weight_names,
                            font_weight_selected,
                            Message::DefaultFontWeight,
                        ),
                    ),
                )
                .add(
                    widget::settings::item::builder(fl!("default-dim-font-weight")).control(
                        widget::dropdown(
                            &self.curr_font_weight_names,
                            dim_font_weight_selected,
                            Message::DefaultDimFontWeight,
                        ),
                    ),
                )
                .add(
                    widget::settings::item::builder(fl!("default-bold-font-weight")).control(
                        widget::dropdown(
                            &self.curr_font_weight_names,
                            bold_font_weight_selected,
                            Message::DefaultBoldFontWeight,
                        ),
                    ),
                )
                .add(
                    widget::settings::item::builder(fl!("use-bright-bold"))
                        .toggler(self.config.use_bright_bold, Message::UseBrightBold),
                );
            let padding = Padding {
                top: 0.0,
                bottom: 0.0,
                left: 12.0,
                right: 12.0,
            };
            widget::container(section).padding(padding)
        };

        if self.show_advanced_font_settings {
            font_section = font_section.add(advanced_font_settings());
        }

        let splits_section = widget::settings::section()
            .title(fl!("splits"))
            .add(
                widget::settings::item::builder(fl!("focus-follow-mouse"))
                    .toggler(self.config.focus_follow_mouse, Message::FocusFollowMouse),
            )
            .add(
                widget::settings::item::builder(fl!("show-pane-borders"))
                    .toggler(self.config.show_pane_borders, Message::ShowPaneBorders),
            );

        let advanced_section = widget::settings::section()
            .title(fl!("advanced"))
            .add(
                widget::settings::item::builder(fl!("show-headerbar"))
                    .description(fl!("show-header-description"))
                    .toggler(self.config.show_headerbar, Message::ShowHeaderBar),
            )
            .add(
                widget::settings::item::builder(fl!("tab-new-inherit-working-directory"))
                    .description(fl!("tab-new-inherit-working-directory-description"))
                    .toggler(
                        self.config.tab_new_inherit_working_directory,
                        Message::TabNewInheritWorkingDirectory,
                    ),
            );

        let history_section = widget::settings::section()
            .title(fl!("settings-history"))
            .add(
                widget::settings::item::builder(fl!("settings-history-record"))
                    .description(fl!("settings-history-record-description"))
                    .toggler(self.config.command_history, Message::CommandHistory),
            )
            .add(
                widget::settings::item::builder(fl!("settings-history-days"))
                    .description(fl!("settings-history-days-description"))
                    .control(widget::dropdown(
                        config::HISTORY_DAYS
                            .map(|days| fl!("settings-history-days-value", days = days))
                            .to_vec(),
                        config::HISTORY_DAYS
                            .iter()
                            .position(|d| *d == self.config.command_history_days),
                        Message::CommandHistoryDays,
                    )),
            )
            .add(
                widget::settings::item::builder(fl!("settings-history-entries")).control(
                    widget::dropdown(
                        config::HISTORY_ENTRIES.map(|n| n.to_string()).to_vec(),
                        config::HISTORY_ENTRIES
                            .iter()
                            .position(|n| *n == self.config.command_history_entries),
                        Message::CommandHistoryEntries,
                    ),
                ),
            )
            .add(
                widget::settings::item::builder(fl!("settings-history-clear"))
                    .description(fl!("settings-history-clear-description"))
                    .control(
                        widget::button::standard(fl!("history-clear-action"))
                            .on_press(Message::History(history::panel::Message::AskClear)),
                    ),
            );

        widget::settings::view_column(vec![
            appearance_section.into(),
            font_section.into(),
            splits_section.into(),
            history_section.into(),
            advanced_section.into(),
        ])
        .into()
    }
    fn get_default_profile(&self) -> Option<ProfileId> {
        self.config.default_profile
    }

    fn active_terminal_working_directory(&self) -> Option<PathBuf> {
        let tab_model = self.pane_model.active()?;
        let entity = tab_model.active();
        let terminal = tab_model.data::<Mutex<Terminal>>(entity)?;
        let terminal = terminal.lock().unwrap();
        terminal.working_directory()
    }

    fn create_and_focus_new_terminal(
        &mut self,
        pane: pane_grid::Pane,
        profile_id_opt: Option<ProfileId>,
        inherit_working_directory: bool,
    ) -> Task<Message> {
        let inherited_working_directory = inherit_working_directory
            .then(|| self.active_terminal_working_directory())
            .flatten();
        self.pane_model.set_focus(pane);
        self.keyboard_to_terminal();
        match &self.term_event_tx_opt {
            Some(term_event_tx) => {
                let color_scheme_kind = self.config.color_scheme_kind(self.core.system_theme());
                let colors = self.terminal_colors(profile_id_opt).copied();
                match colors {
                    Some(colors) => {
                        let current_pane = self.pane_model.focused();
                        if let Some(tab_model) = self.pane_model.active_mut() {
                            let (options, tab_title_override) = if let Some(profile) =
                                profile_id_opt
                                    .and_then(|profile_id| self.config.profiles.get(&profile_id))
                            {
                                // Merge profile and startup options, preferring startup options
                                let startup_options =
                                    self.startup_options.take().unwrap_or_default();
                                let options = tty::Options {
                                    shell: startup_options.shell.or_else(|| {
                                        if let Some(mut args) = shlex::split(&profile.command)
                                            && !args.is_empty()
                                        {
                                            let command = args.remove(0);
                                            return Some(host::shell(
                                                command,
                                                args,
                                                &HashMap::new(),
                                            ));
                                        }
                                        None
                                    }),
                                    working_directory: startup_options
                                        .working_directory
                                        .or_else(|| inherited_working_directory.clone())
                                        .or_else(|| {
                                            (!profile.working_directory.is_empty())
                                                .then(|| profile.working_directory.clone().into())
                                        }),
                                    drain_on_exit: startup_options.drain_on_exit
                                        || profile.drain_on_exit,
                                    ..startup_options
                                };
                                let tab_title_override = if profile.tab_title.is_empty() {
                                    None
                                } else {
                                    Some(profile.tab_title.clone())
                                };
                                (options, tab_title_override)
                            } else {
                                let mut options = self.startup_options.take().unwrap_or_default();
                                if options.working_directory.is_none() {
                                    options.working_directory = inherited_working_directory.clone();
                                }
                                (options, None)
                            };

                            let entity = tab_model
                                .insert()
                                .text(
                                    tab_title_override
                                        .clone()
                                        .unwrap_or_else(|| fl!("new-terminal")),
                                )
                                .closable()
                                .activate()
                                .id();
                            match Terminal::new(
                                current_pane,
                                entity,
                                term_event_tx.clone(),
                                self.term_config.clone(),
                                options,
                                &self.config,
                                colors,
                                profile_id_opt,
                                tab_title_override,
                            ) {
                                Ok(mut terminal) => {
                                    terminal.set_config(
                                        &self.config,
                                        color_scheme_kind,
                                        &self.themes,
                                    );
                                    tab_model
                                        .data_set::<Mutex<Terminal>>(entity, Mutex::new(terminal));
                                    tab_model
                                        .data_set(entity, LocalTerminal(self.next_connection_id));
                                    self.next_connection_id += 1;
                                }
                                Err(err) if profile_id_opt.is_some() => {
                                    // Create a tab without a profile if the selected
                                    // profile doesn't work
                                    let name = profile_id_opt
                                        .and_then(|id| self.config.profiles.get(&id))
                                        .map(|profile| profile.name.as_str())
                                        .unwrap_or_default();
                                    log::error!(
                                        "failed to open terminal with profile `{}`: {}",
                                        name,
                                        err
                                    );

                                    // TabClose focuses the nearest tab which would be incorrect
                                    // in this specific case as it would unfocus the new tab
                                    // created by TabNewNoProfile
                                    // TabClose can also cause the terminal app to close if it
                                    // closes the only open tab. This would close cosmic term
                                    // if launched with an invalid profile (issue #274)
                                    tab_model.remove(entity);
                                    return self.update(Message::TabNewNoProfile);
                                }
                                Err(err) => {
                                    log::error!("failed to open terminal: {}", err);
                                    // Clean up partially created tab
                                    return self.close_tab(current_pane, entity);
                                }
                            }
                        } else {
                            log::error!("Found no active pane");
                        }
                    }
                    None => {
                        log::error!(
                            "failed to find terminal theme {:?}",
                            self.config.syntax_theme(color_scheme_kind, profile_id_opt)
                        );
                        //TODO: fall back to known good theme
                    }
                }
            }
            None => {
                log::warn!("tried to create new tab before having event channel");
            }
        }
        self.update_title(Some(pane))
    }
}

impl App {
    /// Vertical bar with one icon per side panel view and settings at the bottom.
    fn activity_bar(&self) -> Element<'_, Message> {
        let active = self
            .config
            .show_sessions
            .then(|| self.sessions.current_view());
        let item = |icon: &'static str, label: String, selected: bool, message: Message| {
            let indicator = widget::container(widget::Space::new().width(2).height(20)).class(
                cosmic::theme::Container::custom(move |t: &cosmic::Theme| {
                    cosmic::iced::widget::container::Style {
                        background: selected.then(|| Color::from(t.cosmic().accent.base).into()),
                        ..Default::default()
                    }
                }),
            );
            let button = widget::button::custom(widget::icon::from_name(icon).size(20))
                .on_press(message)
                .padding(8)
                .class(design::activity_button(selected));
            widget::row::with_capacity(2)
                .push(indicator)
                .push(widget::tooltip(
                    button,
                    widget::text::body(label),
                    widget::tooltip::Position::Right,
                ))
                .spacing(4)
                .align_y(Alignment::Center)
        };
        let mut column = widget::column::with_capacity(9)
            .spacing(4)
            .padding([6, 0])
            .height(Length::Fill);
        for view in sessions::panel::View::ALL {
            column = column.push(item(
                view.icon(),
                view.title(),
                active == Some(view),
                Message::Activity(view),
            ));
        }
        column = column
            .push(widget::Space::new().width(1).height(Length::Fill))
            .push(item(
                "preferences-system-symbolic",
                fl!("activity-settings"),
                self.core.show_context() && self.context_page == ContextPage::Settings,
                Message::ToggleContextPage(ContextPage::Settings),
            ));
        widget::container(column)
            .width(Length::Fixed(design::ACTIVITY_BAR_WIDTH))
            .height(Length::Fill)
            .class(cosmic::theme::Container::custom(design::activity_bar_style))
            .into()
    }

    /// Invisible grab area at the panel's edge with a 1 px divider; double
    /// click restores the default width.
    /// Room for the docked SFTP panel; otherwise it opens in the side panel.
    fn sftp_docked(&self) -> bool {
        if !self.config.files_right || !self.sessions.sftp_visible() {
            return false;
        }
        let left = if self.config.show_sessions {
            f32::from(self.config.panel_width) + design::RESIZE_HANDLE_WIDTH
        } else {
            0.0
        };
        let right = f32::from(config::SFTP_WIDTH_MIN) + design::RESIZE_HANDLE_WIDTH;
        self.window_width - design::ACTIVITY_BAR_WIDTH - left - right >= 360.0
    }

    /// The file manager sits below the terminal (the default position).
    fn files_bottom(&self) -> bool {
        !self.config.files_right && self.sessions.sftp_visible()
    }

    /// The file manager can share the bottom panel, even if hidden now.
    fn files_bottom_available(&self) -> bool {
        !self.config.files_right && self.sessions.has_sftp()
    }

    /// Height of the central area (window minus header and status bar).
    fn central_height(&self) -> f32 {
        (self.window_height - 48.0 - 25.0).max(200.0)
    }

    /// Bottom panel height: the saved share of the central area for the tool
    /// shown, at most 65 %, keeping 220 px of terminal if possible.
    fn files_height(&self) -> f32 {
        let central = self.central_height();
        let wanted = self.files_drag.map_or_else(
            || {
                let percent = if self.broadcast.open {
                    self.config.broadcast_height
                } else {
                    self.config.files_height
                };
                central * f32::from(percent) / 100.0
            },
            |(_, _, h)| h,
        );
        let max = (central * 0.65).min(central - 220.0).max(180.0);
        // 210 px shows a useful number of rows; 180 px only when tight, or for
        // the broadcast composer with its one-line result.
        let min: f32 = if !self.broadcast.open && max >= 210.0 {
            210.0
        } else {
            180.0
        };
        wanted.clamp(min.min(max), max)
    }

    fn sftp_width(&self) -> f32 {
        let left = if self.config.show_sessions {
            f32::from(self.config.panel_width) + design::RESIZE_HANDLE_WIDTH
        } else {
            0.0
        };
        // Never squeeze the terminal under 360 px.
        let max = (self.window_width - design::ACTIVITY_BAR_WIDTH - left - 360.0)
            .max(f32::from(config::SFTP_WIDTH_MIN));
        self.sftp_drag
            .unwrap_or(f32::from(self.config.sftp_width))
            .min(max)
    }

    /// Horizontal grab bar above the bottom file manager.
    fn files_handle(&self) -> Element<'_, Message> {
        let active = self.files_drag.is_some();
        let line = widget::container(widget::Space::new().width(Length::Fill).height(1))
            .class(cosmic::theme::Container::custom(design::handle_style(
                active,
            )))
            .center_y(Length::Fixed(design::RESIZE_HANDLE_WIDTH));
        let grip = widget::container(
            widget::container(widget::Space::new().width(36).height(4))
                .class(cosmic::theme::Container::custom(design::grip_style(active))),
        )
        .center(Length::Fill);
        widget::mouse_area(
            widget::container(cosmic::iced::widget::stack![line, grip])
                .height(Length::Fixed(design::RESIZE_HANDLE_WIDTH))
                .width(Length::Fill)
                .class(cosmic::theme::Container::custom(design::side_panel_style)),
        )
        .on_press(Message::FilesDragStart)
        .on_double_click(Message::FilesHeightReset)
        .interaction(iced::mouse::Interaction::ResizingVertically)
        .into()
    }

    fn resize_handle(&self, right: bool) -> Element<'_, Message> {
        let active = if right {
            self.sftp_drag.is_some()
        } else {
            self.panel_drag.is_some()
        };
        let line = widget::container(widget::Space::new().width(1).height(Length::Fill)).class(
            cosmic::theme::Container::custom(design::handle_style(active)),
        );
        widget::mouse_area(
            widget::container(line)
                .width(Length::Fixed(design::RESIZE_HANDLE_WIDTH))
                .height(Length::Fill)
                .center_x(Length::Fixed(design::RESIZE_HANDLE_WIDTH))
                .class(cosmic::theme::Container::custom(design::side_panel_style)),
        )
        .on_press(if right {
            Message::SftpDragStart
        } else {
            Message::PanelDragStart
        })
        .on_double_click(if right {
            Message::SftpWidthReset
        } else {
            Message::PanelWidthReset
        })
        .interaction(iced::mouse::Interaction::ResizingHorizontally)
        .into()
    }

    /// Tab icons mirror each SSH tab's connection state, so the state is
    /// visible in the tab bar by shape and not only in the connection bar.
    fn sync_connection_icons(&mut self) {
        for (_, tabs) in self.pane_model.panes.iter_mut() {
            let updates: Vec<_> = tabs
                .iter()
                .filter_map(|entity| {
                    let name = tabs
                        .data::<connections::Connection>(entity)?
                        .state
                        .icon_name();
                    let current = tabs.data::<TabIcon>(entity).map(|i| i.0);
                    (current != Some(name)).then_some((entity, name))
                })
                .collect();
            for (entity, name) in updates {
                tabs.icon_set(entity, widget::icon::from_name(name).size(16).icon());
                tabs.data_set(entity, TabIcon(name));
            }
        }
        // Sessions with an established connection, for the tree's markers.
        let mut connected = HashSet::new();
        for (_, tabs) in self.pane_model.panes.iter() {
            for entity in tabs.iter() {
                if let (Some(opened), Some(connection)) = (
                    tabs.data::<sessions::OpenedSession>(entity),
                    tabs.data::<connections::Connection>(entity),
                ) && matches!(
                    connection.state,
                    connections::State::Connected | connections::State::Unverified
                ) {
                    connected.insert(opened.0.clone());
                }
            }
        }
        self.sessions.set_connected(connected);
    }

    fn update_message(&mut self, message: Message) -> Task<Message> {
        // Helper for updating config values efficiently
        macro_rules! config_set {
            ($name: ident, $value: expr) => {
                match &self.config_handler {
                    Some(config_handler) => {
                        if let Err(err) =
                            paste::paste! { self.config.[<set_ $name>](config_handler, $value) }
                        {
                            log::warn!("failed to save config {:?}: {}", stringify!($name), err);
                        }
                    }
                    None => {
                        self.config.$name = $value;
                        log::warn!(
                            "failed to save config {:?}: no config handler",
                            stringify!($name)
                        );
                    }
                }
            };
        }
        match message {
            Message::UiDensity(density) => {
                if density != self.config.density {
                    config_set!(density, density);
                    return self.update_config();
                }
            }
            Message::AppTheme(app_theme) => {
                config_set!(app_theme, app_theme);
                return self.update_config();
            }
            Message::ClearScrollback(entity_opt) => {
                if let Some(tab_model) = self.pane_model.active() {
                    let entity = entity_opt.unwrap_or_else(|| tab_model.active());
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let terminal = terminal.lock().unwrap();
                        let mut term = terminal.term.lock();
                        term.grid_mut().clear_history();
                    }
                }
            }
            Message::ColorSchemeCollapse => {
                self.color_scheme_expanded = None;
            }
            Message::ColorSchemeDelete(color_scheme_kind, color_scheme_id) => {
                self.color_scheme_expanded = None;
                self.config
                    .color_schemes_mut(color_scheme_kind)
                    .remove(&color_scheme_id);
                return self.save_color_schemes(color_scheme_kind);
            }
            Message::ColorSchemeExport(color_scheme_kind, color_scheme_id_opt) => {
                self.color_scheme_expanded = None;
                if let Some(color_scheme_name) = match color_scheme_id_opt {
                    Some(color_scheme_id) => self
                        .config
                        .color_schemes(color_scheme_kind)
                        .get(&color_scheme_id)
                        .map(|color_scheme| color_scheme.name.clone()),
                    None => Some(format!("COSMIC {:?}", color_scheme_kind)),
                } && self.dialog_opt.is_none()
                {
                    let (dialog, command) = Dialog::new(
                        DialogSettings::new().kind(DialogKind::SaveFile {
                            filename: format!("{}.ron", color_scheme_name),
                        }),
                        |msg| Message::DialogMessage(Box::new(msg)),
                        move |result| {
                            Message::ColorSchemeExportResult(
                                color_scheme_kind,
                                color_scheme_id_opt,
                                result,
                            )
                        },
                    );
                    self.dialog_opt = Some(dialog);
                    return command;
                }
            }
            Message::ColorSchemeExportResult(color_scheme_kind, color_scheme_id_opt, result) => {
                //TODO: show errors in UI
                self.dialog_opt = None;
                if let DialogResult::Open(paths) = result {
                    let path = &paths[0];
                    match color_scheme_id_opt {
                        Some(color_scheme_id) => {
                            if let Some(color_scheme) = self
                                .config
                                .color_schemes(color_scheme_kind)
                                .get(&color_scheme_id)
                            {
                                match ron::ser::to_string_pretty(
                                    &color_scheme,
                                    ron::ser::PrettyConfig::new(),
                                ) {
                                    Ok(ron) => {
                                        if let Err(err) = fs::write(path, ron) {
                                            log::error!(
                                                "failed to export {:?} to {:?}: {}",
                                                color_scheme_id,
                                                path,
                                                err
                                            );
                                        }
                                    }
                                    Err(err) => {
                                        log::error!(
                                            "failed to serialize color scheme {:?}: {}",
                                            color_scheme_id,
                                            err
                                        );
                                    }
                                }
                            } else {
                                log::error!("failed to find color scheme {:?}", color_scheme_id);
                            }
                        }
                        None => {
                            let name = format!("COSMIC {:?}", color_scheme_kind);
                            let color_scheme = match color_scheme_kind {
                                ColorSchemeKind::Dark => ColorScheme::from((
                                    name.as_str(),
                                    &terminal_theme::cosmic_dark(),
                                )),
                                ColorSchemeKind::Light => ColorScheme::from((
                                    name.as_str(),
                                    &terminal_theme::cosmic_light(),
                                )),
                            };
                            //TODO: do not duplicate code
                            match ron::ser::to_string_pretty(
                                &color_scheme,
                                ron::ser::PrettyConfig::new(),
                            ) {
                                Ok(ron) => {
                                    if let Err(err) = fs::write(path, ron) {
                                        log::error!(
                                            "failed to export {:?} to {:?}: {}",
                                            color_scheme.name,
                                            path,
                                            err
                                        );
                                    }
                                }
                                Err(err) => {
                                    log::error!(
                                        "failed to serialize color scheme {:?}: {}",
                                        color_scheme.name,
                                        err
                                    );
                                }
                            }
                        }
                    }
                }
            }
            Message::ColorSchemeExpand(color_scheme_kind, color_scheme_id_opt) => {
                self.color_scheme_expanded = Some((color_scheme_kind, color_scheme_id_opt));
            }
            Message::ColorSchemeImport(color_scheme_kind) => {
                if self.dialog_opt.is_none() {
                    self.color_scheme_errors.clear();
                    let (dialog, command) = Dialog::new(
                        DialogSettings::new().kind(DialogKind::OpenMultipleFiles),
                        |msg| Message::DialogMessage(Box::new(msg)),
                        move |result| Message::ColorSchemeImportResult(color_scheme_kind, result),
                    );
                    self.dialog_opt = Some(dialog);
                    return command;
                }
            }
            Message::ColorSchemeImportResult(color_scheme_kind, result) => {
                self.dialog_opt = None;
                if let DialogResult::Open(paths) = result {
                    self.color_scheme_errors.clear();
                    for path in &paths {
                        let mut file = match fs::File::open(path) {
                            Ok(ok) => ok,
                            Err(err) => {
                                self.color_scheme_errors
                                    .push(format!("Failed to open {path:?}: {err}"));
                                continue;
                            }
                        };
                        match ron::de::from_reader::<_, ColorScheme>(&mut file) {
                            Ok(color_scheme) => {
                                // Get next color_scheme ID
                                let color_scheme_id = self
                                    .config
                                    .color_schemes(color_scheme_kind)
                                    .last_key_value()
                                    .map(|(id, _)| ColorSchemeId(id.0 + 1))
                                    .unwrap_or_default();
                                self.config
                                    .color_schemes_mut(color_scheme_kind)
                                    .insert(color_scheme_id, color_scheme);
                            }
                            Err(err) => {
                                self.color_scheme_errors
                                    .push(format!("Failed to parse {path:?}: {err}"));
                            }
                        }
                    }
                    return self.save_color_schemes(color_scheme_kind);
                }
            }
            Message::ColorSchemeRename(color_scheme_kind, color_scheme_id, color_scheme_name) => {
                self.color_scheme_expanded = None;
                let focus = self.color_scheme_renaming.is_none();
                self.color_scheme_renaming =
                    Some((color_scheme_kind, color_scheme_id, color_scheme_name));
                if focus {
                    return widget::text_input::focus(self.color_scheme_rename_id.clone());
                }
            }
            Message::ColorSchemeRenameSubmit => {
                if let Some((color_scheme_kind, color_scheme_id, color_scheme_name)) =
                    self.color_scheme_renaming.take()
                    && let Some(color_scheme) = self
                        .config
                        .color_schemes_mut(color_scheme_kind)
                        .get_mut(&color_scheme_id)
                {
                    color_scheme.name = color_scheme_name;
                    return self.save_color_schemes(color_scheme_kind);
                }
            }
            Message::ColorSchemeTabActivate(entity) => {
                if let Some(color_scheme_kind) =
                    self.color_scheme_tab_model.data::<ColorSchemeKind>(entity)
                {
                    let context_page = ContextPage::ColorSchemes(*color_scheme_kind);
                    if self.context_page != context_page {
                        return self.update(Message::ToggleContextPage(context_page));
                    }
                }
            }
            Message::Config(config) => {
                if *config != self.config {
                    let shortcuts_changed = config.shortcuts_custom != self.config.shortcuts_custom;
                    log::info!("update config");
                    //TODO: update syntax theme by clearing tabs, only if needed
                    let sessions_changed = config.show_sessions != self.config.show_sessions;
                    self.config = *config;
                    if self.panel_drag.is_none() {
                        self.sessions.set_width(f32::from(self.config.panel_width));
                    }
                    if sessions_changed && self.config.show_sessions {
                        return Task::batch([self.sessions.ensure_loaded(), self.update_config()]);
                    }
                    if shortcuts_changed {
                        self.shortcuts_config =
                            shortcuts::ShortcutsConfig::new(self.config.shortcuts_custom.clone());
                        self.key_binds = key_binds(&self.shortcuts_config);
                    }
                    self.set_curr_font_weights_and_stretches();
                    return self.update_config();
                }
            }
            Message::Copy(entity_opt) => {
                if let Some(tab_model) = self.pane_model.active() {
                    let entity = entity_opt.unwrap_or_else(|| tab_model.active());
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let terminal = terminal.lock().unwrap();
                        let term = terminal.term.lock();
                        if let Some(text) = term.selection_to_string() {
                            return Task::batch([clipboard::write(text), self.update_focus()]);
                        }
                    }
                } else {
                    log::warn!("Failed to get focused pane");
                }
                return self.update_focus();
            }
            Message::CopyOrSigint(entity_opt) => {
                if let Some(tab_model) = self.pane_model.active() {
                    let entity = entity_opt.unwrap_or_else(|| tab_model.active());
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let mut terminal = terminal.lock().unwrap();
                        let mut term = terminal.term.lock();
                        if let Some(text) = term.selection_to_string() {
                            // Clear selection (to allow next Ctrl+C to signal)
                            term.selection = None;
                            drop(term);
                            // Mark as dirty
                            terminal.needs_update = true;
                            drop(terminal);
                            return Task::batch([clipboard::write(text), self.update_focus()]);
                        } else {
                            // Drop the lock for term so that input_scroll doesn't block forever
                            drop(term);
                            // 0x03 is ^C
                            terminal.input_scroll(b"\x03".as_slice());
                        }
                    }
                } else {
                    log::warn!("Failed to get focused pane");
                }
                return self.update_focus();
            }
            Message::ToggleFullscreen => {
                if let Some(window_id) = self.core.main_window_id() {
                    return cosmic::command::toggle_maximize(window_id);
                }
            }
            Message::CopyPrimary(entity_opt) => {
                // Left button released anywhere: a panel resize ends here even
                // when a widget under the pointer captured the release.
                if entity_opt.is_none()
                    && (self.panel_drag.is_some()
                        || self.sftp_drag.is_some()
                        || self.files_drag.is_some())
                {
                    return self.update(Message::PanelDragEnd);
                }
                if let Some(tab_model) = self.pane_model.active() {
                    let entity = entity_opt.unwrap_or_else(|| tab_model.active());
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let terminal = terminal.lock().unwrap();
                        let term = terminal.term.lock();
                        if let Some(text) = term.selection_to_string() {
                            return Task::batch([
                                clipboard::write_primary(text),
                                self.update_focus(),
                            ]);
                        }
                    }
                } else {
                    log::warn!("Failed to get focused pane");
                }
            }
            Message::DefaultFont(index) => {
                font_system().write().unwrap().raw().shape_run_cache.trim(0);
                match self.font_names.get(index) {
                    Some(font_name) => {
                        if font_name != &self.config.font_name {
                            // Update font name from config
                            {
                                let mut font_system = font_system().write().unwrap();
                                font_system.raw().db_mut().set_monospace_family(font_name);
                            }
                            let panes: Vec<_> = self.pane_model.panes.iter().collect();
                            for (_pane, tab_model) in panes {
                                let entities: Vec<_> = tab_model.iter().collect();
                                for entity in entities {
                                    if let Some(terminal) =
                                        tab_model.data::<Mutex<Terminal>>(entity)
                                    {
                                        let mut terminal = terminal.lock().unwrap();
                                        terminal.update_cell_size();
                                    }
                                }
                            }

                            config_set!(font_name, font_name.to_string());
                            config_set!(font_weight, self.config.font_weight);
                            self.set_curr_font_weights_and_stretches();

                            return self.update_config();
                        }
                    }
                    None => {
                        log::warn!("failed to find font with index {}", index);
                    }
                }
            }
            Message::DefaultFontSize(index) => match self.font_sizes.get(index) {
                Some(font_size) => {
                    config_set!(font_size, *font_size);
                    self.reset_terminal_panes_zoom(); // reset zoom
                    return self.update_config();
                }
                None => {
                    log::warn!("failed to find font with index {}", index);
                }
            },
            Message::DefaultFontStretch(index) => match self.curr_font_stretches.get(index) {
                Some(font_stretch) => {
                    config_set!(font_stretch, font_stretch.to_number());
                    self.set_curr_font_weights_and_stretches();
                    return self.update_config();
                }
                None => {
                    log::warn!("failed to find font weight with index {}", index);
                }
            },
            Message::DefaultFontWeight(index) => match self.curr_font_weights.get(index) {
                Some(font_weight) => {
                    config_set!(font_weight, *font_weight);
                    return self.update_config();
                }
                None => {
                    log::warn!("failed to find font weight with index {}", index);
                }
            },
            Message::DefaultDimFontWeight(index) => match self.curr_font_weights.get(index) {
                Some(font_weight) => {
                    config_set!(dim_font_weight, *font_weight);
                    return self.update_config();
                }
                None => {
                    log::warn!("failed to find dim font weight with index {}", index);
                }
            },
            Message::DefaultBoldFontWeight(index) => match self.curr_font_weights.get(index) {
                Some(font_weight) => {
                    config_set!(bold_font_weight, *font_weight);
                    return self.update_config();
                }
                None => {
                    log::warn!("failed to find bold font weight with index {}", index);
                }
            },
            Message::DefaultZoomStep(index) => match self.zoom_steps.get(index) {
                Some(zoom_step) => {
                    config_set!(font_size_zoom_step_mul_100, *zoom_step);
                    self.reset_terminal_panes_zoom(); // reset zoom
                    return self.update_config();
                }
                None => {
                    log::warn!("failed to find zoom step with index {}", index);
                }
            },
            Message::DialogMessage(dialog_message) => {
                if let Some(dialog) = &mut self.dialog_opt {
                    // DialogMessage is boxed, so we need to dereference it before updating
                    return dialog.update(*dialog_message);
                }
            }
            Message::Drop(Some((pane, entity, data))) => {
                self.pane_model.set_focus(pane);
                if let Ok(value) = shlex::try_join(data.paths.iter().filter_map(|p| p.to_str())) {
                    return Task::batch([
                        self.update_focus(),
                        cosmic::task::message(action::app(Message::PasteValue(
                            Some(entity),
                            value,
                        ))),
                    ]);
                }
            }
            Message::Drop(None) => {}
            Message::Find(find) => {
                self.find = find;
                if find {
                    if let Some(tab_model) = self.pane_model.active() {
                        let entity = tab_model.active();
                        if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                            let terminal = terminal.lock().unwrap();
                            let term = terminal.term.lock();
                            if let Some(text) = term.selection_to_string() {
                                self.find_search_value = text;
                            }
                        }
                    } else {
                        log::warn!("Failed to get focused pane");
                    }
                } else {
                    self.find_search_value.clear();
                }

                // Focus correct input
                return self.update_focus();
            }
            Message::FindNext => {
                if !self.find_search_value.is_empty()
                    && let Some(tab_model) = self.pane_model.active()
                {
                    let entity = tab_model.active();
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let mut terminal = terminal.lock().unwrap();
                        terminal.search(&self.find_search_value, true);
                    }
                }

                // Focus correct input
                return self.update_focus();
            }
            Message::FindPrevious => {
                if !self.find_search_value.is_empty()
                    && let Some(tab_model) = self.pane_model.active()
                {
                    let entity = tab_model.active();
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let mut terminal = terminal.lock().unwrap();
                        terminal.search(&self.find_search_value, false);
                    }
                }

                // Focus correct input
                return self.update_focus();
            }
            Message::FindSearchValueChanged(value) => {
                self.find_search_value = value;
            }
            Message::MiddleClick(pane, entity_opt) => {
                self.pane_model.set_focus(pane);
                return Task::batch([
                    self.update_focus(),
                    clipboard::read_primary().map(move |value_opt| match value_opt {
                        Some(value) => action::app(Message::PasteValue(entity_opt, value)),
                        None => action::none(),
                    }),
                ]);
            }
            Message::FocusFollowMouse(focus_follow_mouse) => {
                config_set!(focus_follow_mouse, focus_follow_mouse);
            }
            Message::TreeKey(nav, modifiers, physical, key) => {
                if self.modal_open() {
                    return Task::none();
                }
                if self.sessions_tree_focused() {
                    return self.update(Message::Sessions(sessions::panel::SessionsMessage::Nav(
                        nav,
                    )));
                }
                if self.commands_tree_focused() {
                    return self.update_commands(commands::panel::Message::Nav(nav));
                }
                if self.history_focused() {
                    return self.update_history(history::panel::Message::Nav(nav));
                }
                return self.update(Message::Key(modifiers, physical, key));
            }
            Message::FieldEscape => {
                if self.modal_open() {
                    return self.on_escape();
                }
            }
            Message::Key(modifiers, physical, key) => {
                if self.modal_open() {
                    return Task::none();
                }
                // Hard-coded keys
                match key {
                    // A panel field has the keyboard and handles these itself.
                    Key::Named(Named::Copy | Named::Paste) if self.field_has_keyboard() => {
                        return Task::none();
                    }
                    Key::Named(Named::Copy) => {
                        return self.update(Message::Copy(None));
                    }
                    Key::Named(Named::Paste) => {
                        return self.update(Message::Paste(None));
                    }
                    Key::Named(Named::Escape) => {
                        // Handled by on_escape
                        return Task::none();
                    }
                    _ => {}
                }

                // Handle shortcut capture
                if let Some(action) = self.shortcut_capture {
                    if let Some(binding) = shortcuts::binding_from_key(modifiers, key) {
                        self.shortcut_capture = None;
                        if let Some(existing_action) =
                            self.shortcuts_config.action_for_binding(&binding)
                        {
                            if existing_action != action {
                                self.begin_shortcut_conflict(ShortcutConflict {
                                    binding,
                                    existing_action,
                                    new_action: action,
                                });
                                return Task::none();
                            }
                            return Task::none();
                        }
                        self.apply_shortcut_binding(binding, action);
                    }
                    return Task::none();
                }

                // Fixed: show or hide the file manager.
                if modifiers.control()
                    && modifiers.shift()
                    && !modifiers.alt()
                    && matches!(&key, Key::Character(c) if c.eq_ignore_ascii_case("e"))
                    && self.sessions.has_sftp()
                {
                    return self.update(Message::ToggleFiles);
                }

                // Handle configurable keys
                for (key_bind, action) in &self.key_binds {
                    if key_bind.matches(modifiers, &key, Some(&physical)) {
                        // Ctrl+C or Ctrl+Shift+V in a panel field must not
                        // interrupt or paste into the terminal behind it.
                        // Copy stays available with the find bar, for what
                        // was selected with the pointer.
                        if (self.field_has_keyboard()
                            && matches!(
                                action,
                                Action::CopyOrSigint
                                    | Action::Paste
                                    | Action::PastePrimary
                                    | Action::SelectAll
                            ))
                            || ((self.panel_focus || self.core.show_context())
                                && matches!(action, Action::Copy))
                            // Selecting a word in a field is not a change of pane.
                            || (self.field_has_keyboard()
                                && !self.list_has_keyboard()
                                && matches!(
                                    action,
                                    Action::PaneFocusDown
                                        | Action::PaneFocusLeft
                                        | Action::PaneFocusRight
                                        | Action::PaneFocusUp
                                ))
                        {
                            return Task::none();
                        }
                        return self.update(action.message(None));
                    }
                }
            }
            Message::LaunchUrl(url) => {
                if let Err(err) = open::that_detached(&url) {
                    log::warn!("failed to open {:?}: {}", url, err);
                }
            }
            Message::CopyUrlByMenu => {
                if let Some(tab_model) = self.pane_model.active() {
                    let entity = tab_model.active();
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let mut terminal = terminal.lock().unwrap();
                        if let Some(url) =
                            terminal.context_menu.as_ref().and_then(|m| m.link.as_ref())
                        {
                            let url = url.to_owned();
                            terminal.context_menu = None;
                            terminal.active_regex_match = None;
                            terminal.needs_update = true;

                            return Task::batch([clipboard::write(url), self.update_focus()]);
                        }
                    }
                }
            }
            Message::LaunchUrlByMenu => {
                if let Some(tab_model) = self.pane_model.active() {
                    let entity = tab_model.active();
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let mut terminal = terminal.lock().unwrap();
                        if let Some(url) =
                            terminal.context_menu.as_ref().and_then(|m| m.link.as_ref())
                            && let Err(err) = open::that_detached(url)
                        {
                            log::warn!("failed to open {:?}: {}", url, err);
                        }
                        terminal.context_menu = None;
                        terminal.active_regex_match = None;
                        terminal.needs_update = true;
                    }
                }
            }
            Message::Modifiers(modifiers) => {
                self.modifiers = modifiers;
            }
            Message::MouseEnter(pane) => {
                self.pane_model.set_focus(pane);
                self.keyboard_to_terminal();
                return self.update_focus();
            }
            Message::ShortcutCaptureCancel => {
                self.shortcut_capture = None;
            }
            Message::ShortcutCaptureStart(action) => {
                self.shortcut_capture = Some(action);
            }
            Message::ShortcutConflictCancel => {
                self.clear_shortcut_conflict();
            }
            Message::ShortcutConflictReplace => {
                if let Some(conflict) = self.shortcut_conflict.clone() {
                    self.apply_shortcut_binding(conflict.binding, conflict.new_action);
                }
                self.clear_shortcut_conflict();
            }
            Message::ShortcutRemove(binding, source) => {
                match source {
                    shortcuts::BindingSource::Default => {
                        self.shortcuts_config
                            .custom
                            .0
                            .insert(binding, shortcuts::KeyBindAction::Disable);
                    }
                    shortcuts::BindingSource::Custom => {
                        self.shortcuts_config.custom.0.remove(&binding);
                    }
                }
                self.save_shortcuts_custom();
            }
            Message::ShortcutReset(reset_action) => {
                self.shortcuts_config.reset_action(reset_action);
                self.save_shortcuts_custom();
            }
            Message::ShortcutSearch(search) => {
                self.shortcut_search_focus.set(true);
                self.shortcut_search_regex = None;
                if !search.is_empty() {
                    let pattern = regex::escape(&search);
                    match regex::RegexBuilder::new(&pattern)
                        .case_insensitive(true)
                        .build()
                    {
                        Ok(regex) => {
                            self.shortcut_search_regex = Some(regex);
                        }
                        Err(err) => {
                            log::warn!("failed to parse regex {:?}: {}", pattern, err);
                        }
                    };
                }
                self.shortcut_search_value = search;
                return self.update_focus();
            }
            Message::Opacity(opacity) => {
                config_set!(opacity, cmp::min(100, opacity));
            }
            Message::PaneClicked(pane) => {
                self.pane_model.set_focus(pane);
                self.keyboard_to_terminal();
                let title_task = self.update_title(Some(pane));
                return Task::batch([self.update_focus(), title_task]);
            }
            Message::PaneSplit(axis) => {
                let result = self.pane_model.panes.split(
                    axis,
                    self.pane_model.focused(),
                    segmented_button::ModelBuilder::default().build(),
                );
                if let Some((pane, _)) = result {
                    self.terminal_ids.insert(pane, widget::Id::unique());
                    let command =
                        self.create_and_focus_new_terminal(pane, self.get_default_profile(), false);
                    self.pane_model.panes_created += 1;
                    return command;
                }
            }
            Message::PaneToggleMaximized => {
                if self.pane_model.panes.maximized().is_some() {
                    self.pane_model.panes.restore();
                } else {
                    self.pane_model.panes.maximize(self.pane_model.focused());
                }
                return self.update_focus();
            }
            Message::PaneFocusAdjacent(direction) => {
                if let Some(adjacent) = self
                    .pane_model
                    .panes
                    .adjacent(self.pane_model.focused(), direction)
                {
                    self.pane_model.set_focus(adjacent);
                    self.keyboard_to_terminal();
                    return self.update_title(Some(adjacent));
                }
            }
            Message::PaneResized(pane_grid::ResizeEvent { split, ratio }) => {
                self.pane_model.panes.resize(split, ratio);
            }
            Message::PaneDragged(pane_grid::DragEvent::Dropped { pane, target }) => {
                self.pane_model.panes.drop(pane, target);
            }
            Message::PaneDragged(_) => {}
            Message::Activity(view) => {
                // With room on the right, Files shows or hides the docked
                // browser and the side panel keeps its view.
                if view == sessions::panel::View::Files && self.sessions.has_sftp() {
                    let covered = self.broadcast.open && !self.config.files_right;
                    let was_visible = self.sessions.sftp_visible() && !covered;
                    if covered {
                        self.broadcast.open = false;
                    }
                    self.sessions.show_sftp();
                    if self.files_bottom() || self.sftp_docked() {
                        if was_visible {
                            self.sessions.toggle_sftp();
                            self.keyboard_to_terminal();
                            return self.update_focus();
                        }
                        return Task::none();
                    }
                }
                // The active view's icon hides the panel; any other shows it.
                let show = !(self.config.show_sessions && self.sessions.current_view() == view);
                self.sessions.set_view(view);
                if view.key() != self.config.panel_view {
                    config_set!(panel_view, view.key().to_string());
                }
                let toggle = if show != self.config.show_sessions {
                    self.update(Message::ToggleSessions)
                } else {
                    Task::none()
                };
                if show && view == sessions::panel::View::Broadcast {
                    return Task::batch([toggle, self.update_broadcast(broadcast::Message::Open)]);
                }
                return toggle;
            }
            Message::PanelDragStart => {
                self.panel_drag = Some(f32::from(self.config.panel_width));
            }
            Message::ShowFiles => {
                return self.show_files(sessions::sftp_view::FilesTab::Transfers);
            }
            Message::SftpDragStart => {
                self.sftp_drag = Some(self.sftp_width());
            }
            Message::SftpWidthReset => {
                self.sftp_drag = None;
                config_set!(sftp_width, config::SFTP_WIDTH_DEFAULT);
            }
            Message::FilesDragStart => {
                let h = self.files_height();
                self.files_drag = Some((None, h, h));
            }
            Message::FilesHeightReset => {
                self.files_drag = None;
                if self.broadcast.open {
                    config_set!(broadcast_height, config::BROADCAST_HEIGHT_DEFAULT);
                } else {
                    config_set!(files_height, config::FILES_HEIGHT_DEFAULT);
                }
            }
            Message::ToggleFiles => {
                if self.broadcast.open && self.files_bottom_available() {
                    self.broadcast.open = false;
                    self.sessions.show_sftp();
                } else if self.sessions.has_sftp() {
                    self.sessions.toggle_sftp();
                    if !self.sessions.sftp_visible() {
                        self.keyboard_to_terminal();
                        return self.update_focus();
                    }
                }
            }
            Message::FilesRight(right) => {
                config_set!(files_right, right);
            }
            Message::PanelDragMove(x, y) => {
                if let Some((anchor, start, _)) = self.files_drag {
                    let anchor = anchor.unwrap_or(y);
                    self.files_drag = Some((Some(anchor), start, start + anchor - y));
                }
                if self.sftp_drag.is_some() {
                    let width = (self.window_width - x - design::RESIZE_HANDLE_WIDTH / 2.0).clamp(
                        f32::from(config::SFTP_WIDTH_MIN),
                        f32::from(config::SFTP_WIDTH_MAX),
                    );
                    self.sftp_drag = Some(width);
                }
                if self.panel_drag.is_some() {
                    let width = (x - design::ACTIVITY_BAR_WIDTH).clamp(
                        f32::from(config::PANEL_WIDTH_MIN),
                        f32::from(config::PANEL_WIDTH_MAX),
                    );
                    self.panel_drag = Some(width);
                    self.sessions.set_width(width);
                }
            }
            Message::PanelDragEnd => {
                if self.files_drag.is_some() {
                    let height = self.files_height();
                    self.files_drag = None;
                    let percent =
                        ((height / self.central_height() * 100.0).round() as u16).clamp(10, 90);
                    if self.broadcast.open {
                        if percent != self.config.broadcast_height {
                            config_set!(broadcast_height, percent);
                        }
                    } else if percent != self.config.files_height {
                        config_set!(files_height, percent);
                    }
                }
                if let Some(width) = self.sftp_drag.take() {
                    let width = width.round() as u16;
                    if width != self.config.sftp_width {
                        config_set!(sftp_width, width);
                    }
                }
                // Written once, when the drag ends.
                if let Some(width) = self.panel_drag.take() {
                    let width = width.round() as u16;
                    if width != self.config.panel_width {
                        config_set!(panel_width, width);
                    }
                }
            }
            Message::WindowSize(width, height) => {
                self.window_height = height;
                self.window_width = width;
            }
            Message::PanelWidthReset => {
                self.panel_drag = None;
                self.sessions
                    .set_width(f32::from(config::PANEL_WIDTH_DEFAULT));
                config_set!(panel_width, config::PANEL_WIDTH_DEFAULT);
            }
            Message::ToggleSessions => {
                let show = !self.config.show_sessions;
                config_set!(show_sessions, show);
                let load = if show {
                    self.sessions.ensure_loaded()
                } else {
                    Task::none()
                };
                // The composer below keeps the keyboard.
                if !show && !self.broadcast.open {
                    self.keyboard_to_terminal();
                }
                return Task::batch([load, self.update_focus()]);
            }
            Message::SshLaunch(launch, existing, secret) => match secret {
                Ok(secret) => return self.launch_ssh(*launch, secret, existing),
                Err(error) => self.sessions.report_error(error),
            },
            Message::SshReconnect(pane, entity) => return self.reconnect(pane, entity, false),
            Message::ReconnectConfirm => {
                if let Some(prompt) = self.reconnect_prompt.take() {
                    return self.reconnect(prompt.pane, prompt.entity, true);
                }
            }
            Message::ReconnectCancel => {
                self.reconnect_prompt = None;
                self.keyboard_to_terminal();
                return self.update_focus();
            }
            Message::ConnectionEventTx(tx) => {
                self.connection_event_tx = Some(tx);
            }
            Message::BackgroundLaunch(launch, secret) => {
                if !self.still_wanted(&launch) {
                    return Task::none();
                }
                return match secret {
                    Ok(secret) => self.launch_background(*launch, secret),
                    Err(error) => self.background_failed(&launch, error),
                };
            }
            Message::SessionsDialogResult(purpose, result) => {
                self.dialog_opt = None;
                let paths = match result {
                    DialogResult::Open(paths) => paths,
                    DialogResult::Cancel => Vec::new(),
                };
                return self.update(Message::Sessions(sessions::panel::SessionsMessage::Picked(
                    purpose, paths,
                )));
            }
            Message::BroadcastToggle => return self.toggle_broadcast(),
            Message::Broadcast(message) => return self.update_broadcast(message),
            Message::Commands(message) => return self.update_commands(message),
            Message::History(message) => return self.update_history(message),
            Message::CommandHistory(on) => {
                config_set!(command_history, on);
            }
            Message::CommandHistoryDays(index) => {
                if let Some(days) = config::HISTORY_DAYS.get(index) {
                    config_set!(command_history_days, *days);
                    return self.history.prune(self.retention());
                }
            }
            Message::CommandHistoryEntries(index) => {
                if let Some(entries) = config::HISTORY_ENTRIES.get(index) {
                    config_set!(command_history_entries, *entries);
                    return self.history.prune(self.retention());
                }
            }
            Message::FieldFocus => {
                self.panel_focus = true;
                self.pane_model.unfocus_all_terminals();
                return unfocus_widgets(self.terminal_ids.values().cloned().collect());
            }
            Message::ConnectionEvent(connections::broker::Event::Exited {
                id,
                success,
                message,
            }) => {
                if let Some(run) = self.background.remove(&id) {
                    if let (Some(broker), Some(token)) = (&self.ssh_broker, &run.token) {
                        broker.forget(token);
                    }
                    if let Some(control) = &run.sftp {
                        let _ = fs::remove_file(control);
                        if self.sessions.sftp_session() == Some(run.session_id.as_str())
                            && !run.stopping
                        {
                            self.sessions.sftp_failed(message);
                        }
                    } else {
                        // Stopped on request ends quietly; otherwise it either
                        // never came up or dropped after being confirmed.
                        let status = (!run.stopping).then(|| {
                            let details = if message.is_empty() {
                                if success {
                                    fl!("tunnels-ended")
                                } else {
                                    fl!("tunnels-exit-error")
                                }
                            } else {
                                message
                            };
                            if run.timed_out {
                                sessions::panel::TunnelStatus::Failed(
                                    sessions::panel::TunnelError {
                                        summary: fl!("tunnels-start-timeout"),
                                        details,
                                    },
                                )
                            } else if self.sessions.tunnel_status(&run.session_id)
                                == Some(&sessions::panel::TunnelStatus::Running)
                            {
                                sessions::panel::TunnelStatus::Lost(
                                    sessions::panel::TunnelError::lost(details),
                                )
                            } else {
                                sessions::panel::TunnelStatus::Failed(
                                    sessions::panel::TunnelError::new(details),
                                )
                            }
                        });
                        return self.sessions.set_tunnel_status(run.session_id, status);
                    }
                }
            }
            Message::ConnectionEvent(connections::broker::Event::Established(id))
                if self.background.contains_key(&id) =>
            {
                let Some(run) = self.background.get(&id) else {
                    return Task::none();
                };
                if let (Some(broker), Some(token)) = (&self.ssh_broker, &run.token) {
                    broker.clear_secret(token);
                }
                // Tunnel groups wait for `Ready`: authentication alone does
                // not mean the forwardings are set up.
                if run.sftp.is_some()
                    && !run.stopping
                    && self.sessions.sftp_session() == Some(run.session_id.as_str())
                {
                    return self.sessions.sftp_connected();
                }
            }
            Message::ConnectionEvent(connections::broker::Event::Ready(id)) => {
                if let Some(run) = self.background.get(&id)
                    && run.sftp.is_none()
                    && !run.stopping
                {
                    return self.sessions.set_tunnel_status(
                        run.session_id.clone(),
                        Some(sessions::panel::TunnelStatus::Running),
                    );
                }
            }
            Message::ConnectionEvent(connections::broker::Event::Established(id)) => {
                for tabs in self.pane_model.panes.iter_mut().map(|(_, tabs)| tabs) {
                    let entities: Vec<_> = tabs.iter().collect();
                    for entity in entities {
                        if let Some(connection) = tabs.data_mut::<connections::Connection>(entity)
                            && connection.id == id
                        {
                            connection.established();
                            // The secret is not needed after authentication.
                            if let (Some(broker), Some(token)) =
                                (&self.ssh_broker, &connection.token)
                            {
                                broker.clear_secret(token);
                            }
                        }
                    }
                }
            }
            Message::Sessions(msg) => {
                if matches!(
                    msg,
                    sessions::panel::SessionsMessage::InputFocus
                        | sessions::panel::SessionsMessage::Sftp(
                            sessions::sftp_view::SftpMessage::InputFocus
                        )
                ) {
                    self.sessions.blur_tree();
                    return self.update(Message::FieldFocus);
                }
                if matches!(
                    msg,
                    sessions::panel::SessionsMessage::Sftp(
                        sessions::sftp_view::SftpMessage::ShowBroadcast
                    )
                ) {
                    return self.update_broadcast(broadcast::Message::Open);
                }
                let take_focus = matches!(
                    &msg,
                    sessions::panel::SessionsMessage::Sftp(m) if m.takes_focus()
                );
                if take_focus {
                    self.sessions.blur_tree();
                }
                let hides_files = matches!(
                    &msg,
                    sessions::panel::SessionsMessage::Sftp(
                        sessions::sftp_view::SftpMessage::Hide
                            | sessions::sftp_view::SftpMessage::Close
                    )
                );
                let reload = matches!(msg, sessions::panel::SessionsMessage::Reload);
                let was_busy = self.sessions.is_busy();
                let had_tree = self.sessions.tree_focused();
                let (task, requests) = self.sessions.update(msg);
                let mut tasks = vec![task];
                let (expanded, collapsed) = self.sessions.tree_state();
                if expanded != self.config.expanded_folders {
                    config_set!(expanded_folders, expanded);
                }
                if collapsed != self.config.collapsed_sections {
                    config_set!(collapsed_sections, collapsed);
                }
                let view = self.sessions.current_view().key();
                if view != self.config.panel_view {
                    config_set!(panel_view, view.to_string());
                }
                if !was_busy && self.sessions.is_busy() {
                    self.pane_model.unfocus_all_terminals();
                    tasks.push(self.update(Message::FieldFocus));
                    tasks.push(widget::text_input::focus(self.sessions.first_field()));
                } else if was_busy && !self.sessions.is_busy() && requests.is_empty() {
                    self.keyboard_to_terminal();
                    tasks.push(self.update_focus());
                }
                if reload && self.commands.started() {
                    let store = self.sessions.store().clone();
                    tasks.push(self.commands.start(store));
                }
                if hides_files && !self.sessions.sftp_visible() {
                    self.keyboard_to_terminal();
                    tasks.push(self.update_focus());
                }
                if take_focus {
                    tasks.push(self.update(Message::FieldFocus));
                }
                if !had_tree && self.sessions.tree_focused() {
                    // The tree took the keyboard: the terminal must not see keys.
                    tasks.push(self.update(Message::FieldFocus));
                }
                for request in requests {
                    tasks.push(self.handle_panel_request(request));
                }
                return Task::batch(tasks);
            }
            #[cfg(feature = "password_manager")]
            Message::PasswordManager(msg) => {
                if matches!(
                    msg,
                    password_manager::PasswordManagerMessage::FetchAndPastePassword(_)
                ) {
                    self.password_mgr.tab = self
                        .password_mgr
                        .pane
                        .and_then(|pane| self.pane_model.panes.get(pane))
                        .map(|tabs| tabs.active());
                }
                return self.password_mgr.update(msg);
            }
            #[cfg(feature = "password_manager")]
            Message::PasswordPaste(password, pane, entity) => {
                // The keyring may answer late: only the tab it was asked for,
                // still shown, with the password list still open.
                if let Some(tab_model) = self.pane_model.panes.get(pane)
                    && tab_model.active() == entity
                    && self.core.show_context()
                    && self.context_page == ContextPage::PasswordManager
                    && let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity)
                {
                    let terminal = terminal.lock().unwrap();
                    terminal.paste(password.into_unsecure());
                    terminal.input_scroll(b"\n".as_slice());
                    self.core.set_show_context(false);
                    self.password_mgr.clear();
                }
            }
            Message::Paste(entity_opt) => {
                return clipboard::read().map(move |value_opt| match value_opt {
                    Some(value) => action::app(Message::PasteValue(entity_opt, value)),
                    None => action::none(),
                });
            }
            Message::PastePrimary(entity_opt) => {
                return clipboard::read_primary().map(move |value_opt| match value_opt {
                    Some(value) => action::app(Message::PasteValue(entity_opt, value)),
                    None => action::none(),
                });
            }
            Message::PasteValue(entity_opt, value) => {
                if self.find || self.core.show_context() {
                    return Task::none();
                }
                if let Some(tab_model) = self.pane_model.active() {
                    let entity = entity_opt.unwrap_or_else(|| tab_model.active());
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let terminal = terminal.lock().unwrap();
                        terminal.paste(value);
                    }
                }
                return self.update_focus();
            }
            Message::ProfileCollapse(_profile_id) => {
                self.profile_expanded = None;
            }
            Message::ProfileCommand(profile_id, text) => {
                if let Some(profile) = self.config.profiles.get_mut(&profile_id) {
                    profile.command = text;
                    return self.save_profiles();
                }
            }
            Message::ProfileDirectory(profile_id, text) => {
                if let Some(profile) = self.config.profiles.get_mut(&profile_id) {
                    profile.working_directory = text;
                    return self.save_profiles();
                }
            }
            Message::ProfileExpand(profile_id) => {
                self.profile_expanded = Some(profile_id);
            }
            Message::ProfileHold(profile_id, drain_on_exit) => {
                if let Some(profile) = self.config.profiles.get_mut(&profile_id) {
                    profile.drain_on_exit = drain_on_exit;
                    return self.save_profiles();
                }
            }
            Message::ProfileName(profile_id, text) => {
                if let Some(profile) = self.config.profiles.get_mut(&profile_id) {
                    profile.name = text;
                    return self.save_profiles();
                }
            }
            Message::ProfileNew => {
                // Get next profile ID
                let profile_id = self
                    .config
                    .profiles
                    .last_key_value()
                    .map(|(id, _)| ProfileId(id.0 + 1))
                    .unwrap_or_default();
                self.config.profiles.insert(profile_id, Profile::default());
                self.profile_expanded = Some(profile_id);
                return self.save_profiles();
            }
            Message::ProfileOpen(profile_id) => {
                return self.create_and_focus_new_terminal(
                    self.pane_model.focused(),
                    Some(profile_id),
                    false,
                );
            }
            Message::ProfileRemove(profile_id) => {
                // Reset matching terminals to default profile
                for (_pane, tab_model) in self.pane_model.panes.iter() {
                    for entity in tab_model.iter() {
                        if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                            let mut terminal = terminal.lock().unwrap();
                            if terminal.profile_id_opt == Some(profile_id) {
                                terminal.profile_id_opt = None;
                            }
                        }
                    }
                }
                if Some(profile_id) == self.get_default_profile() {
                    config_set!(default_profile, None);
                }
                self.config.profiles.remove(&profile_id);
                return self.save_profiles();
            }
            Message::ProfileSyntaxTheme(profile_id, color_scheme_kind, theme_i) => {
                match self
                    .theme_names(color_scheme_kind)
                    .get(theme_i)
                    .map(|x| x.to_string())
                {
                    Some(theme_name) => {
                        if let Some(profile) = self.config.profiles.get_mut(&profile_id) {
                            match color_scheme_kind {
                                ColorSchemeKind::Dark => {
                                    profile.syntax_theme_dark = theme_name;
                                }
                                ColorSchemeKind::Light => {
                                    profile.syntax_theme_light = theme_name;
                                }
                            }
                            return self.save_profiles();
                        }
                    }
                    None => {
                        log::warn!("failed to find syntax theme with index {}", theme_i);
                    }
                }
            }
            Message::ProfileTabTitle(profile_id, text) => {
                if let Some(profile) = self.config.profiles.get_mut(&profile_id) {
                    profile.tab_title = text;
                    return self.save_profiles();
                }
            }
            Message::SelectAll(entity_opt) => {
                if let Some(tab_model) = self.pane_model.active() {
                    let entity = entity_opt.unwrap_or_else(|| tab_model.active());
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let mut terminal = terminal.lock().unwrap();
                        terminal.select_all();
                    }
                }
                return self.update_focus();
            }
            Message::ShowHeaderBar(show_headerbar) => {
                if show_headerbar != self.config.show_headerbar {
                    config_set!(show_headerbar, show_headerbar);
                    return self.update_config();
                }
            }
            Message::TabNewInheritWorkingDirectory(tab_new_inherit_working_directory) => {
                config_set!(
                    tab_new_inherit_working_directory,
                    tab_new_inherit_working_directory
                );
            }
            Message::ShowPaneBorders(show_pane_borders) => {
                if show_pane_borders != self.config.show_pane_borders {
                    config_set!(show_pane_borders, show_pane_borders);
                }
            }
            Message::UseBrightBold(use_bright_bold) => {
                if use_bright_bold != self.config.use_bright_bold {
                    config_set!(use_bright_bold, use_bright_bold);
                    return self.update_config();
                }
            }
            Message::ShowAdvancedFontSettings(show) => {
                self.show_advanced_font_settings = show;
            }
            Message::SystemThemeChange => {
                return self.update_config();
            }
            Message::SyntaxTheme(color_scheme_kind, index) => {
                match self.theme_names(color_scheme_kind).get(index) {
                    Some(theme_name) => {
                        match color_scheme_kind {
                            ColorSchemeKind::Dark => {
                                config_set!(syntax_theme_dark, theme_name.to_string());
                            }
                            ColorSchemeKind::Light => {
                                config_set!(syntax_theme_light, theme_name.to_string());
                            }
                        }
                        return self.update_config();
                    }
                    None => {
                        log::warn!("failed to find syntax theme with index {}", index);
                    }
                }
            }
            Message::TabActivate(entity) => {
                if let Some(tab_model) = self.pane_model.active_mut() {
                    tab_model.activate(entity);
                }
                self.keyboard_to_terminal();
                return self.update_title(None);
            }
            Message::TabActivateJump(pos) => {
                if let Some(tab_model) = self.pane_model.active() {
                    // Length is always at least one so there shouldn't be a division by zero
                    let len = tab_model.iter().count();
                    // The typical pattern is that 1-8 selects tabs 1-8 while 9 selects the last tab
                    let pos = if pos >= 8 || pos > len - 1 {
                        len - 1
                    } else {
                        pos % len
                    };

                    let entity = tab_model.iter().nth(pos);
                    if let Some(entity) = entity {
                        return self.update(Message::TabActivate(entity));
                    }
                }
            }
            Message::TabClose(entity_opt) => {
                let pane = self.pane_model.focused();
                let Some(entity) =
                    entity_opt.or_else(|| self.pane_model.active().map(|tabs| tabs.active()))
                else {
                    return Task::none();
                };
                return self.update(Message::TabCloseIn(pane, entity));
            }
            Message::TabCloseIn(pane, entity) => {
                // Closed by the user, who goes on working in the terminal.
                self.pane_model.set_focus(pane);
                self.keyboard_to_terminal();
                return self.close_tab(pane, entity);
            }
            Message::TabContextAction(entity, action) => {
                let mut tasks = Vec::new();
                // Close terminal context menu state
                if let Some(tab_model) = self.pane_model.active()
                    && let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity)
                {
                    let mut terminal = terminal.lock().unwrap();
                    //Some actions need the menu_state,
                    //so only clear the position for them.
                    match action {
                        // these read the link from the menu state and clear it themselves
                        Action::LaunchUrlByMenu | Action::CopyUrlByMenu => {}
                        _ => {
                            terminal.context_menu = None;
                        }
                    }
                }
                tasks.push(self.update(action.message(Some(entity))));
                return cosmic::Task::batch(tasks);
            }
            Message::TabContextMenu(pane, menu_state) => {
                // Clear all terminal context_menu state
                for (_, tab_model) in self.pane_model.panes.iter() {
                    for entity in tab_model.iter() {
                        if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                            let mut terminal = terminal.lock().unwrap();
                            if terminal.context_menu.take().is_some() {
                                terminal.active_regex_match = None;
                                terminal.needs_update = true;
                            }
                        }
                    }
                }

                // A right press records what is under the cursor
                if let Some(menu_state) = menu_state
                    && let Some(tab_model) = self.pane_model.panes.get(pane)
                {
                    let entity = tab_model.active();
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        terminal.lock().unwrap().context_menu = Some(menu_state);
                    }
                    self.pane_model.set_focus(pane);
                }
            }
            Message::TabNew => {
                return self.create_and_focus_new_terminal(
                    self.pane_model.focused(),
                    self.get_default_profile(),
                    self.config.tab_new_inherit_working_directory,
                );
            }
            Message::TabNewNoProfile => {
                return self.create_and_focus_new_terminal(
                    self.pane_model.focused(),
                    None,
                    self.config.tab_new_inherit_working_directory,
                );
            }
            Message::TabNext => {
                if let Some(tab_model) = self.pane_model.active() {
                    let len = tab_model.iter().count();
                    // Next tab position. Wraps around to 0 (first tab) if the last tab is active.
                    let pos = tab_model
                        .position(tab_model.active())
                        .map(|i| (i as usize + 1) % len)
                        .expect("at least one tab is always open");

                    let entity = tab_model.iter().nth(pos);
                    if let Some(entity) = entity {
                        return self.update(Message::TabActivate(entity));
                    }
                }
            }
            Message::TabPrev => {
                if let Some(tab_model) = self.pane_model.active() {
                    let pos = tab_model
                        .position(tab_model.active())
                        .and_then(|i| (i as usize).checked_sub(1))
                        .unwrap_or_else(|| tab_model.iter().count().saturating_sub(1));

                    let entity = tab_model.iter().nth(pos);
                    if let Some(entity) = entity {
                        return self.update(Message::TabActivate(entity));
                    }
                }
            }
            Message::TabMoveLeft => {
                if let Some(tab_model) = self.pane_model.active_mut() {
                    let pos: usize = tab_model
                        .position(tab_model.active())
                        .expect("at least one tab is always open")
                        .into();
                    if pos > 0 {
                        let dragged = tab_model.iter().nth(pos).expect("tab unavailable");
                        let target = tab_model.iter().nth(pos - 1).expect("previous tab missing");
                        tab_model.reorder(dragged, target, InsertPosition::Before);
                    }
                }
            }
            Message::TabMoveRight => {
                if let Some(tab_model) = self.pane_model.active_mut() {
                    let len = tab_model.iter().count();
                    let pos: usize = tab_model
                        .position(tab_model.active())
                        .expect("at least one tab is always open")
                        .into();
                    if pos < len - 1 && len > 1 {
                        let dragged = tab_model.iter().nth(pos).expect("tab unavailable");
                        let target = tab_model.iter().nth(pos + 1).expect("next tab missing");
                        tab_model.reorder(dragged, target, InsertPosition::After);
                    }
                }
            }
            Message::TermEvent(pane, entity, event) => {
                match event {
                    TermEvent::Bell => {
                        //TODO: audible or visible bell options?
                    }
                    TermEvent::ClipboardLoad(kind, callback) => {
                        match kind {
                            term::ClipboardType::Clipboard => {
                                log::info!("clipboard load");
                                return clipboard::read().map(move |data_opt| {
                                    //TODO: what to do when data_opt is None?
                                    callback(&data_opt.unwrap_or_default());
                                    // We don't need to do anything else
                                    action::none()
                                });
                            }
                            term::ClipboardType::Selection => {
                                log::info!("TODO: load selection");
                            }
                        }
                    }
                    TermEvent::ClipboardStore(kind, data) => match kind {
                        term::ClipboardType::Clipboard => {
                            log::info!("clipboard store");
                            return clipboard::write(data);
                        }
                        term::ClipboardType::Selection => {
                            log::info!("TODO: store selection");
                        }
                    },
                    TermEvent::ColorRequest(index, f) => {
                        if let Some(tab_model) = self.pane_model.panes.get(pane)
                            && let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity)
                        {
                            let terminal = terminal.lock().unwrap();
                            let rgb = terminal.effective_color(index);
                            let text = f(rgb);
                            terminal.input_no_scroll(text.into_bytes());
                        }
                    }
                    TermEvent::CursorBlinkingChange => {
                        //TODO: should we blink the cursor?
                    }
                    TermEvent::Exit => {
                        // An SSH tab that failed or lost its connection stays
                        // open with its output, so the user can reconnect.
                        let keep = self
                            .pane_model
                            .panes
                            .get_mut(pane)
                            .and_then(|tabs| tabs.data_mut::<connections::Connection>(entity))
                            .map(|connection| connection.terminal_ended());
                        let history = if keep.is_some() {
                            self.forget_connection(pane, entity);
                            self.record_connection(pane, entity)
                        } else {
                            Task::none()
                        };
                        if keep == Some(true) {
                            return history;
                        }
                        // Not `TabClose`: the shell may have ended in a pane
                        // that is not focused, and the user may be typing
                        // somewhere else.
                        return Task::batch([history, self.close_tab(pane, entity)]);
                    }
                    TermEvent::PtyWrite(text) => {
                        if let Some(tab_model) = self.pane_model.panes.get(pane)
                            && let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity)
                        {
                            let terminal = terminal.lock().unwrap();
                            terminal.input_no_scroll(text.into_bytes());
                        }
                    }
                    TermEvent::ResetTitle => {
                        if let Some(tab_model) = self.pane_model.panes.get_mut(pane) {
                            let tab_title_override =
                                if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                                    let terminal = terminal.lock().unwrap();
                                    terminal.tab_title_override.clone()
                                } else {
                                    None
                                };
                            let title = tab_title_override.unwrap_or_else(|| fl!("new-terminal"));
                            tab_model.text_set(entity, title.clone());
                            tab_model.data_set(entity, FullTitle(title));
                        }
                        return self.update_title(Some(pane));
                    }
                    TermEvent::TextAreaSizeRequest(f) => {
                        if let Some(tab_model) = self.pane_model.panes.get(pane)
                            && let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity)
                        {
                            let terminal = terminal.lock().unwrap();
                            let text = f(terminal.size().into());
                            terminal.input_no_scroll(text.into_bytes());
                        }
                    }
                    TermEvent::Title(title) => {
                        if let Some(tab_model) = self.pane_model.panes.get_mut(pane) {
                            let has_override =
                                if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                                    let terminal = terminal.lock().unwrap();
                                    terminal.tab_title_override.is_some()
                                } else {
                                    false
                                };
                            if !has_override {
                                tab_model.data_set(entity, FullTitle(title));
                                number_same_titles(tab_model);
                            }
                        }
                        return self.update_title(Some(pane));
                    }
                    TermEvent::MouseCursorDirty | TermEvent::Wakeup => {
                        if let Some(tab_model) = self.pane_model.panes.get(pane)
                            && let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity)
                        {
                            let mut terminal = terminal.lock().unwrap();
                            terminal.needs_update = true;
                        }
                    }
                    TermEvent::ChildExit(status) => {
                        if let Some(connection) = self
                            .pane_model
                            .panes
                            .get_mut(pane)
                            .and_then(|tabs| tabs.data_mut::<connections::Connection>(entity))
                        {
                            connection.exited(status);
                        }
                    }
                }
            }
            Message::TermEventTx(term_event_tx) => {
                // Check if the terminal event channel was reset
                if self.term_event_tx_opt.is_some() {
                    // Close tabs using old terminal event channel
                    log::warn!("terminal event channel reset, closing tabs");

                    // First, close other panes
                    while let Some((_state, sibling)) =
                        self.pane_model.panes.close(self.pane_model.focused())
                    {
                        self.terminal_ids.remove(&self.pane_model.focused());
                        self.pane_model.set_focus(sibling);
                    }

                    // Next, close all tabs in the active pane
                    if let Some(tab_model) = self.pane_model.active_mut() {
                        let entities: Vec<_> = tab_model.iter().collect();
                        for entity in entities {
                            tab_model.remove(entity);
                        }
                    }
                }

                // Set new terminal event channel
                self.term_event_tx_opt = Some(term_event_tx);

                // Spawn first tab
                return self.update(Message::TabNew);
            }
            Message::ToggleContextPage(context_page) => {
                // A shortcut being captured must not bind a key typed later.
                self.shortcut_capture = None;
                self.shortcut_conflict = None;
                if self.context_page == context_page {
                    self.toggle_show_context();
                    self.pane_model.update_terminal_focus();

                    if let ContextPage::KeyboardShortcuts = context_page {
                        self.shortcut_page_toggle();
                    }

                    #[cfg(feature = "password_manager")]
                    if ContextPage::PasswordManager == context_page {
                        if self.core.show_context() {
                            self.password_mgr.pane = Some(self.pane_model.focused());
                            return self.password_mgr.refresh_password_list();
                        } else {
                            self.password_mgr.clear();
                        }
                    }
                    return self.update_focus();
                } else {
                    self.context_page = context_page;
                    self.set_show_context(true);
                    self.pane_model.unfocus_all_terminals();
                }

                // Extra work to do to prepare context pages
                if let ContextPage::ColorSchemes(color_scheme_kind) = self.context_page {
                    self.color_scheme_errors.clear();
                    self.color_scheme_expanded = None;
                    self.color_scheme_renaming = None;
                    self.color_scheme_tab_model = widget::segmented_button::Model::default();
                    let dark_entity = self
                        .color_scheme_tab_model
                        .insert()
                        .text(fl!("dark"))
                        .data(ColorSchemeKind::Dark)
                        .id();
                    let light_entity = self
                        .color_scheme_tab_model
                        .insert()
                        .text(fl!("light"))
                        .data(ColorSchemeKind::Light)
                        .id();
                    self.color_scheme_tab_model
                        .activate(match color_scheme_kind {
                            ColorSchemeKind::Dark => dark_entity,
                            ColorSchemeKind::Light => light_entity,
                        });
                }

                if let ContextPage::KeyboardShortcuts = context_page {
                    self.shortcut_page_toggle();
                    return self.update_focus();
                }

                #[cfg(feature = "password_manager")]
                if ContextPage::PasswordManager == context_page {
                    self.password_mgr.pane = Some(self.pane_model.focused());
                    return self.password_mgr.refresh_password_list();
                }
            }
            Message::UpdateDefaultProfile((default, profile_id)) => {
                config_set!(default_profile, default.then_some(profile_id));
            }
            Message::WindowClose => return self.update(Message::AskExit(false)),
            Message::AskExit(reopen) => {
                if self.sessions.work_running() {
                    self.exit_prompt = Some(reopen);
                } else if let Some(window_id) = self.core.main_window_id() {
                    return window::close(window_id);
                }
            }
            Message::ExitConfirm => {
                self.exit_prompt = None;
                self.sessions.abort_transfers();
                if let Some(window_id) = self.core.main_window_id() {
                    return window::close(window_id);
                }
            }
            Message::ExitCancel => {
                // Closing the last tab asked to leave; staying needs a tab.
                if self.exit_prompt.take() == Some(true) {
                    return self.update(Message::TabNew);
                }
            }
            Message::TunnelConfigChecked(launch, credential, result) => {
                let BackgroundLaunch::Tunnels { session_id, .. } = launch.as_ref() else {
                    return Task::none();
                };
                // Cancelled while OpenSSH was asked.
                if !self.still_wanted(&launch) {
                    return Task::none();
                }
                let error = match result {
                    Ok(lines) if lines.is_empty() => {
                        return self.prepare_background(*launch, credential);
                    }
                    Ok(lines) => sessions::panel::TunnelError {
                        summary: fl!("tunnels-unmanaged"),
                        details: lines.join("\n"),
                    },
                    Err(error) => sessions::panel::TunnelError::new(error),
                };
                return self.sessions.set_tunnel_status(
                    session_id.clone(),
                    Some(sessions::panel::TunnelStatus::Failed(error)),
                );
            }
            Message::TunnelStartTimeout(id) => {
                if let Some(run) = self.background.get_mut(&id)
                    && run.sftp.is_none()
                    && !run.stopping
                    && self.sessions.tunnel_status(&run.session_id)
                        == Some(&sessions::panel::TunnelStatus::Starting)
                {
                    run.timed_out = true;
                    connections::background::stop(run.pid);
                }
            }
            Message::ShowTunnels => {
                self.sessions.set_view(sessions::panel::View::Tunnels);
                if !self.config.show_sessions {
                    return self.update(Message::ToggleSessions);
                }
            }
            Message::WindowNew => match env::current_exe() {
                Ok(exe) => {
                    let mut command = process::Command::new(&exe);
                    if self.config.tab_new_inherit_working_directory
                        && let Some(dir) = self.active_terminal_working_directory()
                    {
                        command.arg("--working-directory");
                        command.arg(dir);
                    }
                    match command.spawn() {
                        // Reaped when it ends, or it would stay as a zombie.
                        Ok(mut child) => {
                            std::thread::spawn(move || child.wait());
                        }
                        Err(err) => {
                            log::error!("failed to execute {:?}: {}", exe, err);
                        }
                    }
                }
                Err(err) => {
                    log::error!("failed to get current executable path: {}", err);
                }
            },
            Message::WindowFocused => {
                if !self.core.show_context() && !self.panel_focus && !self.modal_open() {
                    self.pane_model.update_terminal_focus();
                }
                return self.update_focus();
            }
            Message::WindowUnfocused => {
                self.pane_model.unfocus_all_terminals();
            }
            Message::ZoomIn => {
                return self.update_render_active_pane_zoom(message);
            }
            Message::ZoomOut => {
                return self.update_render_active_pane_zoom(message);
            }
            Message::ZoomReset => {
                self.reset_active_pane_zoom();
                return self.update_config();
            }
            Message::Surface(a) => {
                return cosmic::task::message(cosmic::Action::Surface(a));
            }
            Message::ReorderTab(
                pane,
                ReorderEvent {
                    dragged,
                    target,
                    position,
                },
            ) => {
                let Some(p) = self.pane_model.panes.get_mut(pane) else {
                    log::error!("Failed to find reordered tab model.");
                    return Task::none();
                };
                _ = p.reorder(dragged, target, position);
            }
        }

        Task::none()
    }

    /// Color scheme for a profile, falling back to the built-in scheme.
    fn terminal_colors(&self, profile_id_opt: Option<ProfileId>) -> Option<&TermColors> {
        let color_scheme_kind = self.config.color_scheme_kind(self.core.system_theme());
        self.themes
            .get(&self.config.syntax_theme(color_scheme_kind, profile_id_opt))
            .or_else(|| match color_scheme_kind {
                ColorSchemeKind::Dark => self
                    .themes
                    .get(&(config::COSMIC_THEME_DARK.to_string(), ColorSchemeKind::Dark)),
                ColorSchemeKind::Light => self.themes.get(&(
                    config::COSMIC_THEME_LIGHT.to_string(),
                    ColorSchemeKind::Light,
                )),
            })
    }

    /// Opens a saved session in a new tab of the focused pane.
    ///
    /// Local sessions reuse `create_and_focus_new_terminal` by handing it
    /// one-shot startup options, so PTY creation stays exactly as upstream.
    /// Tab title of a session: production stays identifiable as text.
    fn session_title(&self, launch: &sessions::LaunchSpec) -> String {
        // Compact enough for a 100–200 px tab; the marker leads so the
        // tab bar's clipping can never cut it.
        let name = design::truncate_middle(&launch.name, 18).unwrap_or_else(|| launch.name.clone());
        if self.sessions.is_production(&launch.session_id) {
            format!("{} · {name}", fl!("sessions-production-badge"))
        } else {
            name
        }
    }

    fn open_session(&mut self, launch: sessions::LaunchSpec) -> Task<Message> {
        let title = self.session_title(&launch);
        let (program, working_directory) = match launch.kind {
            sessions::LaunchKind::Local {
                program,
                working_directory,
            } => (program, working_directory),
            sessions::LaunchKind::Ssh { credential, .. } => {
                return self.prepare_ssh(launch, credential, None);
            }
        };
        let options = tty::Options {
            shell: program.map(|(program, args)| tty::Shell::new(program, args)),
            working_directory,
            ..tty::Options::default()
        };
        let pending_startup = self.startup_options.replace(options);
        let pane = self.pane_model.focused();
        let task = self.create_and_focus_new_terminal(pane, None, false);
        // Restore a startup command that has not been consumed yet.
        self.startup_options = pending_startup;

        if let Some(tab_model) = self.pane_model.active() {
            let entity = tab_model.active();
            if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                terminal.lock().unwrap().tab_title_override = Some(title.clone());
            }
        }
        if let Some(tab_model) = self.pane_model.active_mut() {
            let entity = tab_model.active();
            tab_model.text_set(entity, title);
            tab_model.data_set(entity, sessions::OpenedSession(launch.session_id));
        }
        Task::batch([task, self.update_title(Some(pane))])
    }

    /// Reads the session secret from the keyring off the UI thread, if any,
    /// then starts `ssh` (in a new tab, or in place of `existing`).
    fn prepare_ssh(
        &mut self,
        launch: sessions::LaunchSpec,
        credential: bool,
        existing: Option<(pane_grid::Pane, segmented_button::Entity, u64)>,
    ) -> Task<Message> {
        if !credential {
            return self.launch_ssh(launch, None, existing);
        }
        let session_id = launch.session_id.clone();
        cosmic::task::future(async move {
            let secret = connections::credentials::load(session_id).await;
            Message::SshLaunch(Box::new(launch), existing, secret)
        })
    }

    /// Registers a connection attempt with the broker and returns what `ssh`
    /// needs to report back: the `LocalCommand` and environment.
    fn ssh_hooks(&mut self, id: u64, secret: Option<secstr::SecUtf8>) -> SshHooks {
        let mut hooks = SshHooks::default();
        // Helpers are this executable; its path goes into the environment and
        // into a shell command, so it must be valid UTF-8.
        let Some(exe) = host::helper_executable() else {
            return hooks;
        };
        let Some(command) = connections::helper::established_command(exe.as_ref()) else {
            return hooks;
        };
        let has_secret = secret.is_some();
        let Some(broker) = self.ssh_broker() else {
            return hooks;
        };
        let socket = broker.socket_path().to_str().map(str::to_string);
        if let (Some(socket), Ok(token)) = (socket, broker.register(id, secret)) {
            hooks
                .env
                .insert(connections::helper::TOKEN_ENV.to_string(), token.clone());
            hooks
                .env
                .insert(connections::helper::BROKER_ENV.to_string(), socket);
            if has_secret {
                hooks.env.insert("SSH_ASKPASS".to_string(), exe);
                hooks
                    .env
                    .insert("SSH_ASKPASS_REQUIRE".to_string(), "force".to_string());
            }
            hooks.token = Some(token);
            hooks.local_command = Some(command);
        }
        hooks
    }

    /// Starts a background `ssh` (tunnels or the SFTP control connection).
    fn launch_background(
        &mut self,
        launch: BackgroundLaunch,
        secret: Option<secstr::SecUtf8>,
    ) -> Task<Message> {
        let Some(events) = self.connection_event_tx.clone() else {
            return Task::none();
        };
        let id = self.next_connection_id;
        self.next_connection_id += 1;
        let hooks = self.ssh_hooks(id, secret);
        let (target, session_id) = match &launch {
            BackgroundLaunch::Tunnels {
                target, session_id, ..
            }
            | BackgroundLaunch::Sftp {
                target, session_id, ..
            } => (target.clone(), session_id.clone()),
        };
        let target = match target.validated() {
            Ok(target) => target,
            Err(error) => {
                return self.background_failed(&launch, error.message);
            }
        };
        let (args, control) = match &launch {
            BackgroundLaunch::Tunnels { tunnels, .. } => {
                let mut args = target.args(hooks.local_command.as_deref());
                let destination = args.split_off(args.len() - 2);
                // `-v` reports when each forwarding is up (see `Readiness`);
                // its trace is parsed, never shown or stored. A shared master
                // connection would carry forwardings this group does not own.
                args.extend([
                    "-v".to_string(),
                    "-N".into(),
                    "-T".into(),
                    "-o".into(),
                    "ExitOnForwardFailure=yes".into(),
                    "-o".into(),
                    "ControlMaster=no".into(),
                    "-o".into(),
                    "ControlPath=none".into(),
                ]);
                for tunnel in tunnels {
                    args.extend(tunnel.args());
                }
                args.extend(destination);
                (args, None)
            }
            BackgroundLaunch::Sftp { .. } => {
                let control = self
                    .ssh_broker
                    .as_ref()
                    .and_then(|b| b.socket_path().parent())
                    .map(|dir| dir.join(format!("sftp-{}-{id}.sock", process::id())))
                    .unwrap_or_else(|| {
                        std::env::temp_dir()
                            .join(format!("termora-sftp-{}-{id}.sock", process::id()))
                    });
                (
                    connections::sftp::master_args(
                        &target,
                        &control,
                        hooks.local_command.as_deref(),
                    ),
                    Some(control),
                )
            }
        };
        // Without a terminal, OpenSSH would fall back to the desktop's askpass
        // program for prompts we cannot answer; fail with its message instead.
        let mut env = hooks.env.clone();
        env.entry("SSH_ASKPASS_REQUIRE".to_string())
            .or_insert_with(|| "never".to_string());
        let readiness = match &launch {
            BackgroundLaunch::Tunnels { tunnels, .. } => {
                Some(connections::background::Readiness::new(
                    tunnels
                        .iter()
                        .filter(|t| t.kind == connections::tunnels::Kind::Remote)
                        .count(),
                    target
                        .proxy_jump
                        .split(',')
                        .filter(|j| !j.trim().is_empty())
                        .count(),
                ))
            }
            BackgroundLaunch::Sftp { .. } => None,
        };
        match connections::background::spawn(id, "ssh", &args, &env, events, readiness) {
            Ok(pid) => {
                if let (Some(broker), Some(token)) = (&self.ssh_broker, &hooks.token) {
                    broker.set_pid(token, Some(pid));
                }
                if let BackgroundLaunch::Sftp { name, .. } = &launch {
                    if let Some(control) = &control {
                        if !self.config.files_right {
                            self.broadcast.open = false;
                        }
                        // Only now is the previous server let go.
                        if let Some(old) = self.sessions.sftp_session().map(str::to_string) {
                            self.stop_background(&old, true);
                        }
                        self.sessions.open_sftp(sessions::sftp_view::SftpView::new(
                            session_id.clone(),
                            name.clone(),
                            target.clone(),
                            control.clone(),
                        ));
                        // Too narrow to dock it on the right: it takes the
                        // side panel's Files view instead.
                        if self.config.files_right && !self.sftp_docked() {
                            self.sessions.set_view(sessions::panel::View::Files);
                            if !self.config.show_sessions
                                && let Some(handler) = &self.config_handler
                                && let Err(error) = self.config.set_show_sessions(handler, true)
                            {
                                log::warn!("failed to show the side panel: {error}");
                            }
                        }
                    }
                    // No hook means no way to observe readiness: try right away.
                    let ready = hooks.token.is_none();
                    self.background.insert(
                        id,
                        BackgroundRun {
                            session_id,
                            pid,
                            token: hooks.token,
                            sftp: control,
                            stopping: false,
                            timed_out: false,
                        },
                    );
                    if ready {
                        return self.sessions.sftp_connected();
                    }
                } else {
                    self.background.insert(
                        id,
                        BackgroundRun {
                            session_id,
                            pid,
                            token: hooks.token,
                            sftp: None,
                            stopping: false,
                            timed_out: false,
                        },
                    );
                    let deadline = TUNNEL_START_TIMEOUT
                        + Duration::from_secs(target.connect_timeout.map_or(0, u64::from));
                    return cosmic::task::future(async move {
                        connections::background::after(deadline).await;
                        Message::TunnelStartTimeout(id)
                    });
                }
            }
            Err(error) => {
                if let (Some(broker), Some(token)) = (&self.ssh_broker, &hooks.token) {
                    broker.forget(token);
                }
                return self.background_failed(&launch, format!("Could not start ssh: {error}"));
            }
        }
        Task::none()
    }

    /// Whether a launch that was waiting (for a secret, for `ssh -G`) is still
    /// the current one: not cancelled, nor replaced by a newer request.
    fn still_wanted(&self, launch: &BackgroundLaunch) -> bool {
        match launch {
            BackgroundLaunch::Tunnels {
                session_id,
                attempt,
                ..
            } => {
                self.tunnel_attempts.get(session_id) == Some(attempt)
                    && self.sessions.tunnel_status(session_id)
                        == Some(&sessions::panel::TunnelStatus::Starting)
            }
            BackgroundLaunch::Sftp { attempt, .. } => self.sftp_attempt == *attempt,
        }
    }

    fn next_attempt(&mut self) -> u64 {
        let id = self.next_connection_id;
        self.next_connection_id += 1;
        id
    }

    fn background_failed(&mut self, launch: &BackgroundLaunch, error: String) -> Task<Message> {
        match launch {
            BackgroundLaunch::Tunnels { session_id, .. } => self.sessions.set_tunnel_status(
                session_id.clone(),
                Some(sessions::panel::TunnelStatus::Failed(
                    sessions::panel::TunnelError::new(error),
                )),
            ),
            BackgroundLaunch::Sftp { name, .. } => {
                // Its browser is not open yet: another server's may be.
                self.sessions
                    .report_error(format!("SFTP · {name}: {error}"));
                Task::none()
            }
        }
    }

    /// Stops background runs of a session (tunnels or SFTP).
    fn stop_background(&mut self, session_id: &str, sftp: bool) {
        for run in self.background.values_mut() {
            if run.session_id == session_id && run.sftp.is_some() == sftp && !run.stopping {
                run.stopping = true;
                connections::background::stop(run.pid);
            }
        }
    }

    /// Every SSH terminal, in pane and tab order. Local terminals are not
    /// broadcast destinations.
    fn broadcast_targets(&self) -> Vec<broadcast::Target> {
        self.targets(false)
    }

    /// Every open terminal, for the composer: a single one may be local.
    fn terminal_targets(&self) -> Vec<broadcast::Target> {
        self.targets(true)
    }

    fn targets(&self, local: bool) -> Vec<broadcast::Target> {
        let mut targets: Vec<broadcast::Target> = Vec::new();
        for (pane_index, tabs) in self.pane_model.panes.panes.values().enumerate() {
            for (tab_index, entity) in tabs.iter().enumerate() {
                let details = |address: String| {
                    fl!(
                        "broadcast-target-details",
                        address = address,
                        pane = (pane_index + 1),
                        tab = (tab_index + 1)
                    )
                };
                if let Some(connection) = tabs.data::<connections::Connection>(entity) {
                    targets.push(broadcast::Target {
                        id: connection.id,
                        label: connection.name.clone(),
                        details: details(connection.target.display()),
                        host: connection.target.host.clone(),
                        port: connection.target.port,
                        user: connection.target.user.clone(),
                        production: self.sessions.is_production(&connection.session_id),
                        state: connection.state,
                    });
                } else if local && let Some(terminal) = tabs.data::<LocalTerminal>(entity) {
                    targets.push(broadcast::Target {
                        id: terminal.0,
                        label: fl!("composer-local-terminal"),
                        details: details(tabs.text(entity).unwrap_or_default().to_string()),
                        host: String::new(),
                        port: None,
                        user: String::new(),
                        production: tabs
                            .data::<sessions::OpenedSession>(entity)
                            .is_some_and(|s| self.sessions.is_production(&s.0)),
                        state: connections::State::Connected,
                    });
                }
            }
        }
        // Terminals of the same session are told apart by a number.
        let mut seen: HashMap<String, usize> = HashMap::new();
        for target in &targets {
            *seen.entry(target.label.clone()).or_default() += 1;
        }
        seen.retain(|_, count| *count > 1);
        let mut next: HashMap<String, usize> = HashMap::new();
        for target in &mut targets {
            if seen.contains_key(&target.label) {
                let number = next.entry(target.label.clone()).or_default();
                *number += 1;
                target.label = format!("{} #{number}", target.label);
            }
        }
        targets
    }

    /// Terminals that disconnected or reconnected stop being destinations.
    fn sync_broadcast(&mut self) {
        if !self.broadcast.has_destinations() {
            return;
        }
        let panes = &self.pane_model.panes;
        self.broadcast.retain_connected(|id| {
            panes
                .iter()
                .any(|(_, tabs)| tabs.iter().any(|entity| takes_input(tabs, entity, id)))
        });
    }

    /// Shortcut and menu: show the destinations and the composer, or hide the
    /// composer. Hiding keeps the draft and the selection.
    fn toggle_broadcast(&mut self) -> Task<Message> {
        if self.broadcast.open {
            return self.update_broadcast(broadcast::Message::Hide);
        }
        let show = self.show_view(sessions::panel::View::Broadcast);
        Task::batch([show, self.update_broadcast(broadcast::Message::Open)])
    }

    fn focus_composer(&mut self) -> Task<Message> {
        Task::batch([
            self.update(Message::FieldFocus),
            widget::text_input::focus(broadcast::Broadcast::composer_id()),
        ])
    }

    fn update_broadcast(&mut self, message: broadcast::Message) -> Task<Message> {
        use broadcast::Message as M;
        // A dialog does not take the keyboard from the composer behind it.
        if matches!(message, M::Submit | M::Edit(_)) && self.modal_open() {
            return Task::none();
        }
        match message {
            M::Toggle(id) => {
                let targets = self.broadcast_targets();
                self.broadcast.toggle(id, &targets);
            }
            M::SelectOthers => {
                let targets = self.broadcast_targets();
                self.broadcast.select_others(&targets);
            }
            M::Clear => self.broadcast.clear(),
            M::Locate(id) => {
                let found = self.pane_model.panes.iter().find_map(|(pane, tabs)| {
                    tabs.iter()
                        .find(|entity| {
                            tabs.data::<connections::Connection>(*entity)
                                .is_some_and(|c| c.id == id)
                        })
                        .map(|entity| (*pane, entity))
                });
                if let Some((pane, entity)) = found {
                    self.pane_model.set_focus(pane);
                    return self.update(Message::TabActivate(entity));
                }
            }
            M::Surface(action) => {
                return cosmic::task::message(cosmic::Action::Surface(
                    action.map(Message::Broadcast),
                ));
            }
            M::Filter(filter) => self.broadcast.set_filter(filter),
            M::FieldFocus => return self.update(Message::FieldFocus),
            M::Edit(action) => {
                // A click is what gives the composer the keyboard.
                let focus = matches!(action, widget::text_editor::Action::Click(_));
                self.broadcast.edit(action);
                if focus {
                    return self.update(Message::FieldFocus);
                }
            }
            M::Submit => {
                let targets = self.terminal_targets();
                match self.broadcast.submit(&targets) {
                    Some(send) => {
                        let record = self.broadcast_deliver(send);
                        return Task::batch([record, self.focus_composer()]);
                    }
                    None if self.broadcast.reviewing() => {
                        self.pane_model.unfocus_all_terminals();
                    }
                    None => {}
                }
            }
            M::Confirm => {
                let targets = self.terminal_targets();
                let record = match self.broadcast.confirm(&targets) {
                    Some(send) => self.broadcast_deliver(send),
                    None => Task::none(),
                };
                return Task::batch([record, self.focus_composer()]);
            }
            M::CancelReview => {
                self.broadcast.cancel_review();
                return self.focus_composer();
            }
            M::UseSelection => {
                self.broadcast.use_selection();
                return self.focus_composer();
            }
            M::Open => {
                self.broadcast.open = true;
                self.broadcast.show_tab(broadcast::Tab::Compose);
                return self.focus_composer();
            }
            M::Hide => {
                self.broadcast.open = false;
                self.broadcast.maximized = false;
                // The whole bottom panel goes, not just this tool.
                if self.files_bottom() {
                    self.sessions.toggle_sftp();
                }
                self.keyboard_to_terminal();
                return self.update_focus();
            }
            M::ToggleMaximize => self.broadcast.maximized = !self.broadcast.maximized,
            M::ShowTab(tab) => {
                self.broadcast.show_tab(tab);
                if tab == broadcast::Tab::Commands {
                    // Its list is in the side panel.
                    return self.show_view(sessions::panel::View::Commands);
                }
            }
            M::ShowFiles(tab) => {
                self.broadcast.open = false;
                self.sessions.show_files(tab);
            }
            M::UseActive => {
                if let Some(target) = self.active_target() {
                    self.broadcast.address(target);
                }
                return self.focus_composer();
            }
            M::Unrecorded(unrecorded) => self.broadcast.set_unrecorded(unrecorded),
        }
        Task::none()
    }

    /// Brings the open file manager to the front, on one of its tabs.
    fn show_files(&mut self, tab: sessions::sftp_view::FilesTab) -> Task<Message> {
        if !self.config.files_right {
            self.broadcast.open = false;
        }
        self.sessions.show_files(tab);
        if self.config.files_right && !self.sftp_docked() {
            return self.show_view(sessions::panel::View::Files);
        }
        Task::none()
    }

    /// Shows a side panel view, opening the panel if needed.
    fn show_view(&mut self, view: sessions::panel::View) -> Task<Message> {
        self.sessions.set_view(view);
        if view.key() != self.config.panel_view {
            let key = view.key().to_string();
            self.save_config("panel_view", |config, handler| {
                config.set_panel_view(handler, key)
            });
        }
        if self.config.show_sessions {
            Task::none()
        } else {
            self.update(Message::ToggleSessions)
        }
    }

    /// Saves one setting; a failure only loses the preference.
    fn save_config(
        &mut self,
        name: &str,
        set: impl FnOnce(&mut Config, &cosmic_config::Config) -> Result<bool, cosmic_config::Error>,
    ) {
        if let Some(handler) = &self.config_handler
            && let Err(error) = set(&mut self.config, handler)
        {
            log::warn!("failed to save config {name:?}: {error}");
        }
    }

    /// Remembers which command folders and sections are open.
    fn save_commands_tree(&mut self) {
        let (expanded, collapsed) = self.commands.tree_state();
        if expanded != self.config.expanded_command_folders {
            self.save_config("expanded_command_folders", |config, handler| {
                config.set_expanded_command_folders(handler, expanded)
            });
        }
        if collapsed != self.config.collapsed_command_sections {
            self.save_config("collapsed_command_sections", |config, handler| {
                config.set_collapsed_command_sections(handler, collapsed)
            });
        }
    }

    /// The composer was filled: it takes the keyboard, or the question about
    /// replacing the draft does.
    fn after_prepare(&mut self) -> Task<Message> {
        self.broadcast.open = true;
        if self.broadcast.reviewing() {
            self.pane_model.unfocus_all_terminals();
            return Task::none();
        }
        self.focus_composer()
    }

    /// The terminal the user is working in.
    fn active_target(&self) -> Option<broadcast::Target> {
        let tabs = self.pane_model.active()?;
        let entity = tabs.active();
        let id = match tabs.data::<connections::Connection>(entity) {
            Some(connection) => connection.id,
            None => tabs.data::<LocalTerminal>(entity)?.0,
        };
        self.terminal_targets().into_iter().find(|t| t.id == id)
    }

    /// The lists only take keys while they are on screen and nothing covers
    /// them.
    fn side_panel_reachable(&self) -> bool {
        self.config.show_sessions && !self.core.show_context()
    }

    fn sessions_tree_focused(&self) -> bool {
        self.side_panel_reachable() && self.sessions.tree_focused()
    }

    fn commands_tree_focused(&self) -> bool {
        self.side_panel_reachable()
            && self.sessions.current_view() == sessions::panel::View::Commands
            && self.commands.tree_focused()
    }

    fn update_commands(&mut self, message: commands::panel::Message) -> Task<Message> {
        use commands::panel::{CommandsPanel, Message as M, Request};
        match message {
            M::Surface(action) => {
                return cosmic::task::message(cosmic::Action::Surface(
                    action.map(Message::Commands),
                ));
            }
            M::FieldFocus => {
                self.commands.blur_tree();
                return self.update(Message::FieldFocus);
            }
            _ => {}
        }
        let was_busy = self.commands.is_busy();
        let had_tree = self.commands.tree_focused();
        // A click in the editor's command field gives it the keyboard.
        let clicked = matches!(message, M::Command(widget::text_editor::Action::Click(_)));
        let (task, request) = self.commands.update(message);
        let mut tasks = vec![task];
        self.save_commands_tree();
        if !was_busy && self.commands.is_busy() {
            self.pane_model.unfocus_all_terminals();
            tasks.push(self.update(Message::FieldFocus));
            tasks.push(widget::text_input::focus(CommandsPanel::first_field()));
        } else if was_busy && !self.commands.is_busy() {
            self.keyboard_to_terminal();
            tasks.push(self.update_focus());
        }
        if clicked || (!had_tree && self.commands.tree_focused()) {
            tasks.push(self.update(Message::FieldFocus));
        }
        match request {
            None => {}
            Some(Request::ShowDetails) => {
                self.broadcast.open = true;
                self.broadcast.show_tab(broadcast::Tab::Commands);
            }
            Some(Request::PrepareTerminal(command)) => {
                if let Some(target) = self.active_target() {
                    self.broadcast
                        .prepare(command, broadcast::Destination::Terminal(target));
                    tasks.push(self.after_prepare());
                }
            }
            Some(Request::PrepareBroadcast(command)) => {
                self.broadcast
                    .prepare(command, broadcast::Destination::Selection);
                // Its destinations are chosen in the side panel.
                tasks.push(self.show_view(sessions::panel::View::Broadcast));
                tasks.push(self.after_prepare());
            }
        }
        Task::batch(tasks)
    }

    /// Writes a reviewed command through each terminal's own input queue. The
    /// connection id is checked again right before each write.
    /// The history is written afterwards, off the UI thread: whatever happens
    /// to it, the command is not written again.
    fn broadcast_deliver(&mut self, send: broadcast::Send) -> Task<Message> {
        let bytes = send.bytes();
        let panes = &self.pane_model.panes;
        let recording = self.config.command_history;
        let sent_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let entry = self
            .broadcast
            .deliver(send, recording, local_time(), sent_at, |target| {
                for (_, tabs) in panes.iter() {
                    for entity in tabs.iter() {
                        if takes_input(tabs, entity, target.id)
                            && let Some(terminal) = tabs.data::<Mutex<Terminal>>(entity)
                        {
                            return if terminal.lock().unwrap().try_input(bytes.clone()) {
                                history::Outcome::Queued
                            } else {
                                history::Outcome::Failed
                            };
                        }
                    }
                }
                history::Outcome::Skipped
            });
        match entry {
            Some(entry) => self.history.record(entry, self.retention()),
            None => Task::none(),
        }
    }

    fn retention(&self) -> history::Retention {
        history::Retention {
            days: self.config.command_history_days,
            entries: self.config.command_history_entries,
        }
    }

    fn history_focused(&self) -> bool {
        self.side_panel_reachable()
            && self.sessions.current_view() == sessions::panel::View::History
            && self.history.focused()
    }

    /// The stored commands are shown somewhere, or will be added to.
    fn history_needed(&self) -> bool {
        self.config.command_history
            || (self.config.show_sessions
                && self.sessions.current_view() == sessions::panel::View::History)
            || (self.broadcast.open && self.broadcast.tab() == broadcast::Tab::History)
            || (self.core.show_context() && self.context_page == ContextPage::Settings)
    }

    fn update_history(&mut self, message: history::panel::Message) -> Task<Message> {
        use history::panel::{Message as M, Request};
        match message {
            M::Surface(action) => {
                return cosmic::task::message(cosmic::Action::Surface(
                    action.map(Message::History),
                ));
            }
            M::FieldFocus => {
                self.history.blur();
                return self.update(Message::FieldFocus);
            }
            _ => {}
        }
        let was_asking = self.history.asking();
        let had_focus = self.history.focused();
        let (task, request) = self.history.update(message);
        let mut tasks = vec![task];
        if !was_asking && self.history.asking() {
            self.pane_model.unfocus_all_terminals();
        } else if was_asking && !self.history.asking() {
            self.keyboard_to_terminal();
            tasks.push(self.update_focus());
        }
        if !had_focus && self.history.focused() {
            tasks.push(self.update(Message::FieldFocus));
        }
        match request {
            None => {}
            Some(Request::Enable) => tasks.push(self.update(Message::CommandHistory(true))),
            Some(Request::ShowDetails) => {
                self.broadcast.open = true;
                self.broadcast.show_tab(broadcast::Tab::History);
            }
            Some(Request::Prepare(command)) => {
                self.broadcast
                    .prepare(command, broadcast::Destination::Nobody);
                tasks.push(self.show_view(sessions::panel::View::Broadcast));
                tasks.push(self.after_prepare());
            }
            Some(Request::Save(command)) => {
                if !self.commands.started() {
                    let store = self.sessions.store().clone();
                    tasks.push(self.commands.start(store));
                }
                tasks.push(self.update_commands(commands::panel::Message::NewFrom(command)));
            }
        }
        Task::batch(tasks)
    }

    /// A dialog owns the keyboard: neither the terminals nor the application
    /// shortcuts may react to it.
    fn modal_open(&self) -> bool {
        self.exit_prompt.is_some()
            || self.reconnect_prompt.is_some()
            || self.broadcast.reviewing()
            || self.commands.is_busy()
            || self.history.asking()
            || self.sessions.is_busy()
            || self.shortcut_conflict.is_some()
    }

    fn handle_panel_request(&mut self, request: sessions::panel::Request) -> Task<Message> {
        use sessions::panel::{Purpose, Request};
        match request {
            Request::Launch(launch) => self.open_session(launch),
            Request::SaveWorkspace(name) => {
                let mut ids = Vec::new();
                for (_, tabs) in self.pane_model.panes.iter() {
                    for entity in tabs.iter() {
                        if let Some(opened) = tabs.data::<sessions::OpenedSession>(entity) {
                            ids.push(opened.0.clone());
                        }
                    }
                }
                self.sessions.save_workspace(name, ids)
            }
            Request::Dialog(purpose) => {
                if self.dialog_opt.is_some() {
                    // The open picker was for something else.
                    self.sessions.forget_pick();
                    return Task::none();
                }
                let kind = match purpose {
                    Purpose::ImportSecureCrt | Purpose::SftpDownloadDir => DialogKind::OpenFolder,
                    Purpose::SftpUpload => DialogKind::OpenMultipleFiles,
                    Purpose::Export => DialogKind::SaveFile {
                        filename: "termora-sessions.json".into(),
                    },
                    Purpose::ImportTermora | Purpose::ImportZash | Purpose::IdentityFile => {
                        DialogKind::OpenFile
                    }
                };
                let (dialog, command) = Dialog::new(
                    DialogSettings::new().kind(kind),
                    |msg| Message::DialogMessage(Box::new(msg)),
                    move |result| Message::SessionsDialogResult(purpose, result),
                );
                self.dialog_opt = Some(dialog);
                command
            }
            Request::StartTunnels {
                session_id,
                name,
                target,
                credential,
                tunnels,
            } => {
                let failed = |error: String| {
                    Some(sessions::panel::TunnelStatus::Failed(
                        sessions::panel::TunnelError::new(error),
                    ))
                };
                let parsed = match connections::tunnels::Tunnel::parse_list(&tunnels) {
                    Ok(list) => list,
                    Err(error) => {
                        return self.sessions.set_tunnel_status(session_id, failed(error));
                    }
                };
                // One process per group: a second start while one runs is a no-op.
                if self
                    .background
                    .values()
                    .any(|run| run.session_id == session_id && run.sftp.is_none())
                {
                    return Task::none();
                }
                // Forwardings from ~/.ssh/config would open ports this group
                // does not show: OpenSSH's effective configuration is read first.
                let check = connections::tunnels::check_effective_config("ssh".into(), &target);
                let attempt = self.next_attempt();
                self.tunnel_attempts.insert(session_id.clone(), attempt);
                let launch = BackgroundLaunch::Tunnels {
                    attempt,
                    session_id,
                    name,
                    target,
                    tunnels: parsed,
                };
                cosmic::task::future(async move {
                    Message::TunnelConfigChecked(Box::new(launch), credential, check.await)
                })
            }
            Request::StopTunnels(session_id) => {
                // Still loading its secret: nothing runs yet, so it is stopped.
                if !self
                    .background
                    .values()
                    .any(|run| run.session_id == session_id && run.sftp.is_none())
                {
                    return self.sessions.set_tunnel_status(session_id, None);
                }
                self.stop_background(&session_id, false);
                Task::none()
            }
            Request::OpenSftp {
                session_id,
                name,
                target,
                credential,
            } => {
                let attempt = self.next_attempt();
                self.sftp_attempt = attempt;
                self.prepare_background(
                    BackgroundLaunch::Sftp {
                        attempt,
                        session_id,
                        name,
                        target,
                    },
                    credential,
                )
            }
            Request::ShowSftp => self.show_files(sessions::sftp_view::FilesTab::Files),
            Request::CloseSftp(session_id) => {
                self.stop_background(&session_id, true);
                Task::none()
            }
        }
    }

    fn prepare_background(&mut self, launch: BackgroundLaunch, credential: bool) -> Task<Message> {
        if !credential {
            return self.launch_background(launch, None);
        }
        let session_id = match &launch {
            BackgroundLaunch::Tunnels { session_id, .. }
            | BackgroundLaunch::Sftp { session_id, .. } => session_id.clone(),
        };
        cosmic::task::future(async move {
            let secret = connections::credentials::load(session_id).await;
            Message::BackgroundLaunch(Box::new(launch), secret)
        })
    }

    /// Writes the history entry of a connection that ended, once.
    fn record_connection(
        &mut self,
        pane: pane_grid::Pane,
        entity: segmented_button::Entity,
    ) -> Task<Message> {
        let Some(connection) = self
            .pane_model
            .panes
            .get_mut(pane)
            .and_then(|tabs| tabs.data_mut::<connections::Connection>(entity))
        else {
            return Task::none();
        };
        let Some(entry) = connection.history_entry() else {
            return Task::none();
        };
        self.sessions.record_history(entry)
    }

    fn ssh_broker(&mut self) -> Option<&connections::broker::Broker> {
        if self.ssh_broker.is_none() {
            let events = self.connection_event_tx.clone()?;
            match connections::broker::Broker::start(events) {
                Ok(broker) => self.ssh_broker = Some(broker),
                Err(error) => {
                    log::warn!("SSH connection tracking is unavailable: {error}");
                    return None;
                }
            }
        }
        self.ssh_broker.as_ref()
    }

    fn launch_ssh(
        &mut self,
        launch: sessions::LaunchSpec,
        secret: Option<secstr::SecUtf8>,
        existing: Option<(pane_grid::Pane, segmented_button::Entity, u64)>,
    ) -> Task<Message> {
        // The tab may have been closed or reconnected while the secret loaded.
        if let Some((pane, entity, id)) = existing
            && !self
                .pane_model
                .panes
                .get(pane)
                .and_then(|tabs| tabs.data::<connections::Connection>(entity))
                .is_some_and(|c| c.id == id && !c.state.is_live())
        {
            return Task::none();
        }
        let existing = existing.map(|(pane, entity, _)| (pane, entity));
        let title = self.session_title(&launch);
        let sessions::LaunchKind::Ssh { target, .. } = launch.kind else {
            return Task::none();
        };
        let target = match target.validated() {
            Ok(target) => target,
            Err(error) => {
                self.sessions.report_error(error.message);
                return Task::none();
            }
        };
        let id = self.next_connection_id;
        self.next_connection_id += 1;

        let hooks = self.ssh_hooks(id, secret);
        let token = hooks.token.clone();
        let args = target.args(hooks.local_command.as_deref());
        let env = hooks.env;
        let options = tty::Options {
            shell: Some(host::shell("ssh".to_string(), args, &env)),
            // Keep ssh's last messages (e.g. why it failed) on screen.
            drain_on_exit: true,
            env,
            ..tty::Options::default()
        };

        let Some(term_event_tx) = self.term_event_tx_opt.clone() else {
            log::warn!("tried to open an SSH session before having event channel");
            return Task::none();
        };
        let Some(colors) = self.terminal_colors(None).copied() else {
            log::error!("failed to find a terminal color scheme");
            return Task::none();
        };
        let color_scheme_kind = self.config.color_scheme_kind(self.core.system_theme());
        // Size of the terminal the new one replaces or sits next to. New terminals
        // start at 80x24 until laid out; ssh often fails faster than that, and
        // its message would be wrapped for the wrong width.
        let size = {
            let pane = existing.map_or(self.pane_model.focused(), |(pane, _)| pane);
            self.pane_model.panes.get(pane).and_then(|tabs| {
                let entity = existing.map_or(tabs.active(), |(_, entity)| entity);
                tabs.data::<Mutex<Terminal>>(entity)
                    .map(|terminal| terminal.lock().unwrap().size())
            })
        };
        let (pane, entity, created) = match existing {
            Some((pane, entity)) => (pane, entity, false),
            None => {
                let pane = self.pane_model.focused();
                let Some(tab_model) = self.pane_model.active_mut() else {
                    return Task::none();
                };
                let entity = tab_model
                    .insert()
                    .text(title.clone())
                    .closable()
                    .activate()
                    .id();
                (pane, entity, true)
            }
        };
        let terminal = Terminal::new(
            pane,
            entity,
            term_event_tx,
            self.term_config.clone(),
            options,
            &self.config,
            colors,
            None,
            Some(title.clone()),
        );
        let mut terminal = match terminal {
            Ok(terminal) => terminal,
            Err(error) => {
                if let (Some(broker), Some(token)) = (&self.ssh_broker, &token) {
                    broker.forget(token);
                }
                self.sessions
                    .report_error(format!("Could not start ssh: {error}"));
                return if created {
                    self.close_tab(pane, entity)
                } else {
                    Task::none()
                };
            }
        };
        terminal.set_config(&self.config, color_scheme_kind, &self.themes);
        if let Some(size) = size {
            terminal.resize(size.width, size.height);
        }
        if let (Some(broker), Some(token)) = (&self.ssh_broker, &token) {
            broker.set_pid(token, terminal.shell_pid());
        }
        let opened = sessions::OpenedSession(launch.session_id.clone());
        let connection =
            connections::Connection::new(id, launch.session_id, launch.name.clone(), target, token);
        if let Some(tab_model) = self.pane_model.panes.get_mut(pane) {
            tab_model.data_set::<Mutex<Terminal>>(entity, Mutex::new(terminal));
            tab_model.data_set::<connections::Connection>(entity, connection);
            tab_model.data_set(entity, opened);
            tab_model.text_set(entity, title);
            tab_model.activate(entity);
        }
        self.pane_model.set_focus(pane);
        self.keyboard_to_terminal();
        Task::batch([self.update_focus(), self.update_title(Some(pane))])
    }

    /// Connects a tab whose connection ended again.
    fn reconnect(
        &mut self,
        pane: pane_grid::Pane,
        entity: segmented_button::Entity,
        confirmed: bool,
    ) -> Task<Message> {
        let Some(connection) = self
            .pane_model
            .panes
            .get(pane)
            .and_then(|tabs| tabs.data::<connections::Connection>(entity))
            .filter(|c| !c.state.is_live())
            .cloned()
        else {
            return Task::none();
        };
        let old = connection.target.clone();
        let before = (&old.host, old.port, &old.user);
        let from = old.display();
        // The session as it is now: its stored secret belongs to its
        // current host. Without it, the old target and no secret.
        let launch =
            self.sessions
                .launch_spec(&connection.session_id)
                .unwrap_or(sessions::LaunchSpec {
                    session_id: connection.session_id,
                    name: connection.name,
                    kind: sessions::LaunchKind::Ssh {
                        target: connection.target,
                        credential: false,
                    },
                });
        // The session may point somewhere else since this tab was opened.
        if let sessions::LaunchKind::Ssh { target, .. } = &launch.kind
            && !confirmed
            && (&target.host, target.port, &target.user) != before
        {
            self.reconnect_prompt = Some(ReconnectPrompt {
                pane,
                entity,
                from,
                to: target.display(),
            });
            self.pane_model.unfocus_all_terminals();
            return Task::none();
        }
        self.forget_connection(pane, entity);
        let credential = matches!(
            launch.kind,
            sessions::LaunchKind::Ssh {
                credential: true,
                ..
            }
        );
        self.prepare_ssh(launch, credential, Some((pane, entity, connection.id)))
    }

    /// Closes one tab, and its pane with the last one. The focused pane and
    /// whoever has the keyboard only change when they were part of it.
    fn close_tab(
        &mut self,
        pane: pane_grid::Pane,
        entity: segmented_button::Entity,
    ) -> Task<Message> {
        // A connection closed while still running.
        let history = self
            .pane_model
            .panes
            .get_mut(pane)
            .and_then(|tabs| tabs.data_mut::<connections::Connection>(entity))
            .and_then(|connection| {
                connection.cancelled();
                connection.history_entry()
            });
        let history = match history {
            Some(entry) => self.sessions.record_history(entry),
            None => Task::none(),
        };
        self.forget_connection(pane, entity);
        let Some(tabs) = self.pane_model.panes.get_mut(pane) else {
            return history;
        };
        // Activate the closest tab if closing the active one.
        if entity == tabs.active()
            && let Some(position) = tabs.position(entity)
        {
            tabs.activate_position(if position > 0 {
                position - 1
            } else {
                position + 1
            });
        }
        tabs.remove(entity);
        if tabs.iter().next().is_none() {
            let Some((_, sibling)) = self.pane_model.panes.close(pane) else {
                // The last pane: this closes the window.
                return Task::batch([history, self.update(Message::AskExit(true))]);
            };
            self.terminal_ids.remove(&pane);
            if self.pane_model.focused() == pane {
                self.pane_model.set_focus(sibling);
            }
        }
        if self.panel_focus {
            self.pane_model.unfocus_all_terminals();
        } else if !self.core.show_context() && !self.modal_open() {
            self.pane_model.update_terminal_focus();
        }
        Task::batch([history, self.update_title(None)])
    }

    /// A panel, the find bar or the drawer has the keyboard, not a terminal.
    fn field_has_keyboard(&self) -> bool {
        self.panel_focus || self.find || self.core.show_context()
    }

    fn list_has_keyboard(&self) -> bool {
        self.sessions_tree_focused() || self.commands_tree_focused() || self.history_focused()
    }

    /// The focused pane's terminal gets the keyboard back: no field or list
    /// claims it any more.
    fn keyboard_to_terminal(&mut self) {
        self.panel_focus = false;
        self.sessions.blur_tree();
        self.commands.blur_tree();
        self.history.blur();
        if !self.core.show_context() && !self.modal_open() {
            self.pane_model.update_terminal_focus();
        }
    }

    /// Ends the broker registration of the connection shown in a tab.
    fn forget_connection(&self, pane: pane_grid::Pane, entity: segmented_button::Entity) {
        let token = self
            .pane_model
            .panes
            .get(pane)
            .and_then(|tabs| tabs.data::<connections::Connection>(entity))
            .and_then(|connection| connection.token.as_deref());
        if let (Some(broker), Some(token)) = (&self.ssh_broker, token) {
            broker.forget(token);
        }
    }

    /// Window-wide status of the focused terminal (the focused pane's active
    /// tab, so splits report where commands actually go).
    fn status_bar(&self) -> Element<'_, Message> {
        use connections::State;
        let theme = cosmic::theme::active();
        let c = theme.cosmic();
        let secondary = Color::from(c.background(false).on).scale_alpha(0.82);
        let muted = move |text: String| {
            widget::text::caption(text).class(cosmic::theme::Text::Color(secondary))
        };
        let mut row = widget::row::with_capacity(8)
            .spacing(8)
            .align_y(Alignment::Center);
        let tabs = self.pane_model.active();
        let entity = tabs.map(|t| t.active());
        let connection = tabs
            .zip(entity)
            .and_then(|(t, e)| t.data::<connections::Connection>(e));
        let opened = tabs
            .zip(entity)
            .and_then(|(t, e)| t.data::<sessions::OpenedSession>(e));
        match connection {
            Some(connection) => {
                let (label, color) = match connection.state {
                    State::Connected => (fl!("status-connected"), c.success_text_color().into()),
                    State::Connecting => (fl!("status-connecting"), c.warning_text_color().into()),
                    State::Unverified => (fl!("status-unverified"), c.warning_text_color().into()),
                    State::Failed => (fl!("status-failed"), c.destructive_text_color().into()),
                    State::Lost => (fl!("status-lost"), c.warning_text_color().into()),
                    State::Closed | State::Killed | State::Cancelled => {
                        (fl!("status-closed"), secondary)
                    }
                };
                let state = widget::row::with_capacity(2)
                    .push(
                        widget::icon::from_name(connection.state.icon_name())
                            .size(14)
                            .icon()
                            .class(cosmic::theme::Svg::Custom(std::rc::Rc::new(move |_| {
                                cosmic::iced::widget::svg::Style { color: Some(color) }
                            }))),
                    )
                    .push(widget::text::caption(label).class(cosmic::theme::Text::Color(color)))
                    .spacing(4)
                    .align_y(Alignment::Center);
                // Establishment time is detail, not status: tooltip only.
                let state: Element<'_, Message> = match connection.connected_after {
                    Some(after) => widget::tooltip(
                        state,
                        widget::text::caption(fl!(
                            "status-connected-in",
                            ms = after.as_millis().to_string()
                        )),
                        widget::tooltip::Position::Top,
                    )
                    .into(),
                    None => state.into(),
                };
                row = row
                    .push(state)
                    .push(muted("·".into()))
                    .push(widget::text::caption_heading(connection.name.clone()));
                if self.sessions.is_production(&connection.session_id) {
                    row = row.push(
                        widget::container(
                            widget::text::caption_heading(fl!("sessions-production-badge"))
                                .size(10),
                        )
                        .padding([0, 5])
                        .class(cosmic::theme::Container::custom(design::badge_style)),
                    );
                }
                row = row
                    .push(muted("·".into()))
                    .push(muted("SSH".into()))
                    .push(muted(connection.target.display()));
            }
            None => {
                let name = opened
                    .and_then(|o| self.sessions.catalog().session(&o.0))
                    .map(|s| s.name.clone());
                row = row
                    .push(muted_status_icon("utilities-terminal-symbolic"))
                    .push(muted(fl!("status-local")));
                if let Some(name) = name {
                    row = row
                        .push(muted("·".into()))
                        .push(widget::text::caption_heading(name));
                }
            }
        }
        row = row.push(widget::Space::new().width(Length::Fill).height(1));
        if let Some((server, pending)) = self.sessions.sftp_activity()
            && pending > 0
        {
            // Opens the file browser wherever it fits (right or side panel).
            row = row.push(
                widget::button::custom(
                    widget::row::with_capacity(2)
                        .push(muted_status_icon("folder-download-symbolic"))
                        .push(muted(fl!(
                            "status-transfers",
                            count = pending,
                            server = server
                        )))
                        .spacing(4)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::ShowFiles)
                .class(cosmic::theme::Button::Text)
                .padding([0, 4]),
            );
        }
        let (forwards, groups) = self.sessions.active_tunnels();
        if forwards > 0 {
            // Counts forwardings confirmed up, not processes.
            let label = if self.window_width < 900.0 {
                forwards.to_string()
            } else if groups > 1 {
                fl!("status-tunnels-groups", count = forwards, groups = groups)
            } else {
                fl!("status-tunnels", count = forwards)
            };
            row = row.push(widget::tooltip(
                widget::button::custom(
                    widget::row::with_capacity(2)
                        .push(muted_status_icon(sessions::panel::View::Tunnels.icon()))
                        .push(muted(label))
                        .spacing(4)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::ShowTunnels)
                .class(cosmic::theme::Button::Text)
                .padding([0, 4]),
                widget::text::caption(fl!("status-tunnels-tooltip")),
                widget::tooltip::Position::Top,
            ));
        }
        let destinations = self.broadcast.selected();
        if destinations > 0 {
            // Stays visible with the panel hidden; amber when production is
            // among the destinations.
            let production = self.pane_model.panes.iter().any(|(_, tabs)| {
                tabs.iter().any(|entity| {
                    tabs.data::<connections::Connection>(entity)
                        .is_some_and(|c| {
                            self.broadcast.is_selected(c.id)
                                && self.sessions.is_production(&c.session_id)
                        })
                })
            });
            let color: Color = if production {
                c.warning_text_color().into()
            } else {
                c.accent_text_color().into()
            };
            let label = if self.window_width < 900.0 {
                destinations.to_string()
            } else {
                fl!("status-broadcast", count = destinations)
            };
            row = row.push(widget::tooltip(
                widget::button::custom(
                    widget::row::with_capacity(2)
                        .push(
                            widget::icon::from_name(sessions::panel::View::Broadcast.icon())
                                .size(14)
                                .icon()
                                .class(cosmic::theme::Svg::Custom(std::rc::Rc::new(move |_| {
                                    cosmic::iced::widget::svg::Style { color: Some(color) }
                                }))),
                        )
                        .push(
                            widget::text::caption_heading(label)
                                .class(cosmic::theme::Text::Color(color)),
                        )
                        .push(production.then(|| {
                            widget::text::caption_heading(fl!("sessions-production-badge"))
                                .size(10)
                                .class(cosmic::theme::Text::Color(color))
                        }))
                        .spacing(4)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::Broadcast(broadcast::Message::Open))
                .class(cosmic::theme::Button::Text)
                .padding([0, 4]),
                widget::text::caption(fl!("status-broadcast-tooltip")),
                widget::tooltip::Position::Top,
            ));
        }
        widget::container(row.padding([0, 10]))
            .height(Length::Fixed(24.0))
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .class(cosmic::theme::Container::custom(design::status_bar_style))
            .into()
    }

    fn connection_bar<'a>(
        &self,
        pane: pane_grid::Pane,
        entity: segmented_button::Entity,
        connection: &'a connections::Connection,
    ) -> Element<'a, Message> {
        use connections::State;
        let spacing = self.core().system_theme().cosmic().spacing;
        // Shown only once the connection ended; details are in the status bar.
        let text = match connection.state {
            State::Failed => fl!("status-failed"),
            State::Lost => fl!("status-lost"),
            State::Connecting | State::Connected | State::Unverified => String::new(),
            State::Closed | State::Killed | State::Cancelled => fl!("status-closed"),
        };
        let (icon, style): (&str, fn(&cosmic::Theme) -> iced::widget::container::Style) =
            match connection.state {
                State::Failed => ("dialog-error-symbolic", design::notice_error_style),
                State::Lost => ("dialog-warning-symbolic", design::notice_warning_style),
                _ => (
                    "network-disconnected-symbolic",
                    design::notice_neutral_style,
                ),
            };
        let row = widget::row::with_capacity(4)
            .push(widget::icon::from_name(icon).size(16))
            // Clipped, never wrapped: narrow split panes keep one line.
            .push(
                widget::container(
                    widget::text::body(text).wrapping(iced::widget::text::Wrapping::None),
                )
                .width(Length::Fill)
                .clip(true),
            )
            .push(
                widget::button::suggested(fl!("ssh-reconnect"))
                    .on_press(Message::SshReconnect(pane, entity)),
            )
            .push(widget::tooltip(
                widget::button::icon(widget::icon::from_name("window-close-symbolic"))
                    .on_press(Message::TabCloseIn(pane, entity)),
                widget::text::caption(fl!("ssh-close-terminal")),
                widget::tooltip::Position::Top,
            ))
            .align_y(Alignment::Center)
            .spacing(spacing.space_xs);
        widget::container(row.padding([spacing.space_xxs, spacing.space_s]))
            .width(Length::Fill)
            .clip(true)
            .class(cosmic::theme::Container::custom(style))
            .into()
    }
}

/// The shell's own title of a tab, before compacting.
struct FullTitle(String);

/// Tab text for a shell title: `user@host:/some/dir` becomes `dir`, which
/// tells tabs apart where the shared `user@host` prefix would not.
fn compact_title(title: &str) -> String {
    let short = match title.rsplit_once(':') {
        Some((_, path)) if path.starts_with('/') || path.starts_with('~') => {
            match path.trim_end_matches('/').rsplit('/').next() {
                Some("") | None => "/",
                Some(dir) => dir,
            }
        }
        _ => title,
    };
    design::truncate_middle(short, 22).unwrap_or_else(|| short.to_string())
}

/// Sets compact tab texts; shell tabs that would read the same get a
/// leading number (`1 · dir`, `2 · dir`) so they stay distinguishable even
/// when the tab bar clips the end.
fn number_same_titles(tabs: &mut segmented_button::SingleSelectModel) {
    let titled: Vec<(segmented_button::Entity, String)> = tabs
        .iter()
        .filter_map(|entity| Some((entity, compact_title(&tabs.data::<FullTitle>(entity)?.0))))
        .collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut texts = Vec::with_capacity(titled.len());
    for (entity, title) in &titled {
        let total = titled.iter().filter(|(_, t)| t == title).count();
        let n = seen.entry(title.as_str()).or_insert(0);
        *n += 1;
        texts.push((
            *entity,
            if total > 1 {
                format!("{n} · {title}")
            } else {
                title.clone()
            },
        ));
    }
    for (entity, text) in texts {
        if tabs.text(entity) != Some(text.as_str()) {
            tabs.text_set(entity, text);
        }
    }
}

fn muted_status_icon<'a>(name: &'static str) -> Element<'a, Message> {
    widget::icon::from_name(name)
        .size(14)
        .icon()
        .opacity(0.7)
        .into()
}

/// Implement [`Application`] to integrate with COSMIC.
impl Application for App {
    /// Default async executor to use with the app.
    type Executor = executor::Default;

    /// Argument received
    type Flags = Flags;

    /// Message type specific to our [`App`].
    type Message = Message;

    /// The unique application ID to supply to the window manager.
    const APP_ID: &'static str = identity::APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    /// Creates the application, and optionally emits command on initialize.
    fn init(mut core: Core, flags: Self::Flags) -> (Self, Task<Self::Message>) {
        core.window.content_container = false;
        core.window.show_headerbar = flags.config.show_headerbar;
        // The sessions panel is opt-in; the choice is remembered.
        let mut sessions = sessions::panel::SessionsPanel::new();
        sessions.restore(
            &flags.config.panel_view,
            &flags.config.expanded_folders,
            &flags.config.collapsed_sections,
        );
        sessions.set_width(f32::from(flags.config.panel_width));
        let commands = commands::panel::CommandsPanel::new(
            &flags.config.expanded_command_folders,
            &flags.config.collapsed_command_sections,
        );
        let sessions_load = if flags.config.show_sessions {
            sessions.ensure_loaded()
        } else {
            Task::none()
        };

        // Update font name from config
        {
            let mut font_system = font_system().write().unwrap();
            font_system
                .raw()
                .db_mut()
                .set_monospace_family(&flags.config.font_name);
        }

        let mut app_themes = vec![fl!("match-desktop"), fl!("dark"), fl!("light")];
        app_themes.extend(design::PALETTES.iter().map(|p| p.name.to_string()));

        let font_name_faces_map = {
            let mut font_name_faces_map = BTreeMap::<_, Vec<_>>::new();
            let mut font_system = font_system().write().unwrap();
            //TODO: do not repeat, used in Tab::new
            for face in font_system.raw().db().faces() {
                // only monospace fonts and weights that match named constants.
                let weight = face.weight.0;
                if face.monospaced && { 1..9 }.contains(&{ weight / 100 }) && weight % 100 == 0 {
                    //TODO: get localized name if possible
                    let font_name = face
                        .families
                        .first()
                        .map_or_else(|| face.post_script_name.to_string(), |x| x.0.to_string());
                    font_name_faces_map
                        .entry(font_name)
                        .or_default()
                        .push(face.clone());
                }
            }

            font_name_faces_map
        };

        if font_name_faces_map.is_empty() {
            log::error!(
                "at least one monospace font with normal/bold weights and default stretch is required"
            );
            log::error!("no monospace fonts to select from, exiting");
            process::exit(1);
        }

        let font_names = font_name_faces_map.keys().cloned().collect();

        let mut font_size_names = Vec::new();
        let mut font_sizes = Vec::new();
        for font_size in 4..=32 {
            font_size_names.push(format!("{font_size}px"));
            font_sizes.push(font_size);
        }

        let mut all_font_weights_vals_names_map = BTreeMap::new();

        macro_rules! populate_font_weights {
            ($($weight:ident,)+) => {
                // all weights
                paste::paste!{
                    $(
                        all_font_weights_vals_names_map
                            .insert(Weight::$weight.0, stringify!([<$weight:camel>]).into());
                    )+
                }
            };
        }

        populate_font_weights! {
            THIN, EXTRA_LIGHT, LIGHT, NORMAL, MEDIUM,
            SEMIBOLD, BOLD, EXTRA_BOLD, BLACK,
        };

        let mut all_font_stretches_vals_names_map = BTreeMap::new();

        macro_rules! populate_font_stretches {
            ($($stretch:ident,)+) => {
                // all stretches
                $(
                    all_font_stretches_vals_names_map
                        .insert(Stretch::$stretch, stringify!($stretch).into());
                )+
            };
        }

        populate_font_stretches! {
            UltraCondensed, ExtraCondensed, Condensed, SemiCondensed,
            Normal, SemiExpanded, Expanded, ExtraExpanded, UltraExpanded,
        };

        let mut zoom_step_names = Vec::new();
        let mut zoom_steps = Vec::new();
        for zoom_step in [25, 50, 75, 100, 150, 200] {
            zoom_step_names.push(format!("{}px", f32::from(zoom_step) / 100.0));
            zoom_steps.push(zoom_step);
        }

        let pane_model = TerminalPaneGrid::new(segmented_button::ModelBuilder::default().build());
        let mut terminal_ids = HashMap::new();
        terminal_ids.insert(pane_model.focused(), widget::Id::unique());

        let about = About::default()
            .name(identity::APP_NAME)
            .icon(widget::icon::from_name(Self::APP_ID))
            .version(env!("CARGO_PKG_VERSION"))
            .author("System76 (COSMIC Terminal upstream)")
            .comments(fl!("app-description"))
            .license("GPL-3.0-only")
            .license_url("https://spdx.org/licenses/GPL-3.0-only")
            .developers([("System76", "info@system76.com")])
            .links([
                (fl!("repository"), "https://github.com/leoberbert/termora"),
                (
                    fl!("support"),
                    "https://github.com/leoberbert/termora/issues",
                ),
            ]);

        let key_binds = key_binds(&flags.shortcuts_config);
        let mut app = Self {
            core,
            about,
            pane_model,
            config_handler: flags.config_handler,
            config: flags.config,
            shortcuts_config: flags.shortcuts_config,
            key_binds,
            app_themes,
            densities: vec![
                fl!("density-compact"),
                fl!("density-standard"),
                fl!("density-spacious"),
            ],
            font_names,
            font_size_names,
            font_sizes,
            font_name_faces_map,
            all_font_weights_vals_names_map,
            all_font_stretches_vals_names_map,
            curr_font_weight_names: Vec::new(),
            curr_font_weights: Vec::new(),
            curr_font_stretch_names: Vec::new(),
            curr_font_stretches: Vec::new(),
            zoom_step_names,
            zoom_steps,
            theme_names_dark: Vec::new(),
            theme_names_light: Vec::new(),
            themes: HashMap::new(),
            context_page: ContextPage::Settings,
            dialog_opt: None,
            terminal_ids,
            find: false,
            find_search_id: widget::Id::unique(),
            find_search_value: String::new(),
            startup_options: flags.startup_options,
            term_config: flags.term_config,
            term_event_tx_opt: None,
            color_scheme_errors: Vec::new(),
            color_scheme_expanded: None,
            color_scheme_renaming: None,
            color_scheme_rename_id: widget::Id::unique(),
            color_scheme_tab_model: widget::segmented_button::Model::default(),
            profile_expanded: None,
            show_advanced_font_settings: false,
            shortcut_capture: None,
            shortcut_conflict: None,
            shortcut_search_focus: Cell::new(true),
            shortcut_search_id: widget::Id::unique(),
            shortcut_search_regex: None,
            shortcut_search_value: String::new(),
            modifiers: Modifiers::empty(),
            #[cfg(feature = "password_manager")]
            password_mgr: Default::default(),
            sessions,
            panel_drag: None,
            exit_prompt: None,
            sftp_drag: None,
            files_drag: None,
            panel_focus: false,
            window_width: 1200.0,
            window_height: 800.0,
            ssh_broker: None,
            connection_event_tx: None,
            next_connection_id: 1,
            background: HashMap::new(),
            broadcast: broadcast::Broadcast::default(),
            commands,
            history: history::panel::HistoryPanel::default(),
            tunnel_attempts: HashMap::new(),
            sftp_attempt: 0,
            reconnect_prompt: None,
        };

        app.set_curr_font_weights_and_stretches();
        let command = Task::batch([app.update_config(), app.update_title(None), sessions_load]);

        (app, command)
    }

    /// The window's close button: running tunnel groups would end with it.
    fn on_app_exit(&mut self) -> Option<Message> {
        self.sessions
            .work_running()
            .then_some(Message::AskExit(false))
    }

    //TODO: currently the first escape unfocuses, and the second calls this function
    fn on_escape(&mut self) -> Task<Message> {
        if self.exit_prompt.is_some() {
            return self.update(Message::ExitCancel);
        }
        if self.reconnect_prompt.is_some() {
            return self.update(Message::ReconnectCancel);
        }
        if self.broadcast.reviewing() {
            return self.update_broadcast(broadcast::Message::CancelReview);
        }
        if self.history.cancel() {
            self.keyboard_to_terminal();
            return self.update_focus();
        }
        if self.commands.cancel_pending() {
            if !self.commands.is_busy() {
                self.keyboard_to_terminal();
                return self.update_focus();
            }
            return Task::none();
        }
        if self.sessions.cancel_sftp_form() {
            return Task::none();
        }
        if self.sessions_tree_focused() || self.commands_tree_focused() || self.history_focused() {
            self.history.blur();
            self.sessions.blur_tree();
            self.commands.blur_tree();
            self.keyboard_to_terminal();
            return self.update_focus();
        }
        if self.sessions.cancel_pending() {
            if self.sessions.is_busy() {
                // Only the discard question changed; the editor stays.
                return Task::none();
            }
            self.keyboard_to_terminal();
            return self.update_focus();
        }
        if self.core.show_context() {
            // Handle keyboard shortcut page escape
            if let ContextPage::KeyboardShortcuts = self.context_page {
                // Cancel shortcut capture
                if self.shortcut_capture.take().is_some() {
                    return Task::none();
                }

                // Cancel shortcut conflict dialog
                if self.shortcut_conflict.take().is_some() {
                    return Task::none();
                }
            }

            return self.update(Message::ToggleContextPage(self.context_page));
        } else if self.find {
            // Close find if open
            self.find = false;
            self.find_search_value.clear();
        }

        // Escape from a panel control hands the keyboard back to the terminal.
        if self.panel_focus {
            self.keyboard_to_terminal();
        }
        self.update_focus()
    }

    fn on_context_drawer(&mut self) -> Task<Message> {
        if self.core.show_context() {
            Task::none()
        } else {
            #[cfg(feature = "password_manager")]
            if self.context_page == ContextPage::PasswordManager {
                self.password_mgr.clear();
            }
            self.update_focus()
        }
    }

    /// Handle application events here.
    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        let task = self.update_message(message);
        self.sync_connection_icons();
        self.sync_broadcast();
        if !self.commands.started()
            && self.config.show_sessions
            && self.sessions.current_view() == sessions::panel::View::Commands
        {
            let load = self.commands.start(self.sessions.store().clone());
            return Task::batch([task, load]);
        }
        if !self.history.started() && self.history_needed() {
            let store = self.sessions.store().clone();
            return Task::batch([task, self.history.start(store, self.retention())]);
        }
        task
    }

    fn context_drawer(&self) -> ContextDrawer<'_, Message> {
        match self.context_page {
            ContextPage::About => context_drawer(
                about(&self.about, |s| Message::LaunchUrl(s.to_string())),
                Message::ToggleContextPage(ContextPage::About),
            ),
            ContextPage::ColorSchemes(color_scheme_kind) => context_drawer(
                self.color_schemes(color_scheme_kind),
                Message::ToggleContextPage(ContextPage::ColorSchemes(color_scheme_kind)),
            )
            .title(fl!("color-schemes")),
            ContextPage::KeyboardShortcuts => context_drawer(
                self.keyboard_shortcuts(),
                Message::ToggleContextPage(ContextPage::KeyboardShortcuts),
            )
            .title(fl!("keyboard-shortcuts")),
            ContextPage::Profiles => context_drawer(
                self.profiles(),
                Message::ToggleContextPage(ContextPage::Profiles),
            )
            .title(fl!("profiles")),
            ContextPage::Settings => context_drawer(
                self.settings(),
                Message::ToggleContextPage(ContextPage::Settings),
            )
            .title(fl!("settings")),
            #[cfg(feature = "password_manager")]
            ContextPage::PasswordManager => context_drawer(
                self.password_mgr.context_page(self.core.system_theme()),
                Message::ToggleContextPage(ContextPage::PasswordManager),
            )
            .title(fl!("passwords-title")),
        }
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        if self.exit_prompt.is_some() {
            let mut body = Vec::with_capacity(2);
            if self.sessions.tunnels_running() {
                body.push(fl!("exit-tunnels-body"));
            }
            let transfers = self.sessions.sftp_activity().map_or(0, |(_, n)| n);
            if transfers > 0 {
                body.push(fl!("exit-transfers-body", count = transfers));
            }
            return Some(
                widget::dialog()
                    .title(fl!("exit-tunnels-title"))
                    .body(body.join("\n\n"))
                    .secondary_action(
                        widget::button::standard(fl!("cancel")).on_press(Message::ExitCancel),
                    )
                    .primary_action(
                        widget::button::destructive(fl!("exit-tunnels-confirm"))
                            .on_press(Message::ExitConfirm),
                    )
                    .into(),
            );
        }
        if let Some(prompt) = &self.reconnect_prompt {
            return Some(
                widget::dialog()
                    .title(fl!("reconnect-changed-title"))
                    .body(fl!(
                        "reconnect-changed-body",
                        from = prompt.from.as_str(),
                        to = prompt.to.as_str()
                    ))
                    .secondary_action(
                        widget::button::standard(fl!("cancel")).on_press(Message::ReconnectCancel),
                    )
                    .primary_action(
                        widget::button::suggested(fl!("reconnect-changed-confirm"))
                            .on_press(Message::ReconnectConfirm),
                    )
                    .into(),
            );
        }
        if let Some(dialog) = self.broadcast.dialog() {
            return Some(dialog.map(Message::Broadcast));
        }
        if let Some(dialog) = self.commands.dialog() {
            return Some(dialog.map(Message::Commands));
        }
        if let Some(dialog) = self.history.dialog() {
            return Some(dialog.map(Message::History));
        }
        let Some(conflict) = self.shortcut_conflict.as_ref() else {
            return self
                .sessions
                .dialog(self.window_height)
                .map(|dialog| dialog.map(Message::Sessions));
        };
        let binding = shortcuts::binding_display(&conflict.binding);
        let existing = shortcuts::action_label(conflict.existing_action);
        let new_action = shortcuts::action_label(conflict.new_action);
        let body = fl!(
            "shortcut-replace-body",
            binding = binding.as_str(),
            existing = existing.as_str(),
            new_action = new_action.as_str()
        );

        Some(
            widget::dialog()
                .title(fl!("shortcut-replace-title"))
                .body(body)
                .primary_action(
                    widget::button::suggested(fl!("replace"))
                        .on_press(Message::ShortcutConflictReplace),
                )
                .secondary_action(
                    widget::button::standard(fl!("cancel"))
                        .on_press(Message::ShortcutConflictCancel),
                )
                .into(),
        )
    }

    fn header_start(&self) -> Vec<Element<'_, Self::Message>> {
        vec![menu_bar(&self.core, &self.config, &self.key_binds)]
    }

    fn header_end(&self) -> Vec<Element<'_, Self::Message>> {
        vec![named(
            widget::button::custom(icon_cache_get("list-add-symbolic", 16))
                .on_press(Message::TabNew)
                .padding(8)
                .class(style::Button::Icon),
            fl!("new-tab"),
        )]
    }

    fn view_window(&self, window_id: window::Id) -> Element<'_, Message> {
        match &self.dialog_opt {
            Some(dialog) => dialog.view(window_id),
            None => widget::text("Unknown window ID").into(),
        }
    }

    /// Creates a view after each update.
    fn view(&self) -> Element<'_, Self::Message> {
        let t = self.core().system_theme();
        let cosmic = t.cosmic();
        let cosmic_theme::Spacing {
            space_xxxs,
            space_xxs,
            ..
        } = cosmic.spacing;

        // Spacing follows the desktop (interface density must not resize the
        // terminal grid); colors follow the interface theme in use.
        let theme = cosmic::theme::active();
        let colors = theme.cosmic();

        let split = self.pane_model.panes.panes.len() > 1;
        let focused_pane = self.pane_model.focused();
        let show_pane_borders = self.config.show_pane_borders && split;
        let pane_corner_radius: iced::border::Radius = {
            let pad = f32::from(space_xxxs) / 2.0;
            cosmic
                .radius_s()
                .map(|r| if r > 0.0 { r + pad } else { 0.0 })
                .into()
        };
        let pane_grid = PaneGrid::new(&self.pane_model.panes, |pane, tab_model, _is_maximized| {
            let mut tab_column = widget::column::with_capacity(1);

            let tabs = tab_model.iter().count();
            if tabs > 1 {
                // Tabs share the width equally; capping the bar keeps a few
                // tabs at a readable size, left-aligned, instead of
                // stretching across wide windows. Many tabs overflow into
                // the bar's scroll arrows.
                let bar_width = tabs as f32 * f32::from(TAB_MAX_WIDTH);
                tab_column = tab_column.push(
                    widget::container(
                        widget::container(
                            widget::tab_bar::horizontal(tab_model)
                                .enable_tab_drag(String::from("x-termora/tab"))
                                .on_reorder(move |event| Message::ReorderTab(pane, event))
                                .tab_drag_threshold(25.)
                                .button_height(32)
                                .button_spacing(space_xxs)
                                .minimum_button_width(TAB_MIN_WIDTH)
                                // Inactive tabs give the close button's room
                                // to their title until hovered.
                                .show_close_icon_on_hover(true)
                                .maximum_button_width(TAB_MAX_WIDTH)
                                .on_activate(Message::TabActivate)
                                .on_close(move |entity| Message::TabCloseIn(pane, entity)),
                        )
                        .width(Length::Fill)
                        .max_width(bar_width),
                    )
                    .class(style::Container::Custom(Box::new(|theme| {
                        let cosmic = theme.cosmic();
                        cosmic::iced::widget::container::Style {
                            icon_color: Some(Color::from(cosmic.background(theme.transparent).on)),
                            text_color: Some(Color::from(cosmic.background(theme.transparent).on)),
                            background: Some(iced::Background::Color(
                                cosmic.background(theme.transparent).base.into(),
                            )),
                            border: iced::Border::default(),
                            shadow: iced::Shadow::default(),
                            snap: true,
                        }
                    })))
                    .width(Length::Fill),
                );
            }

            let entity = tab_model.active();
            let entity_middle_click = tab_model.active();
            let terminal_id = self
                .terminal_ids
                .get(&pane)
                .cloned()
                .unwrap_or_else(widget::Id::unique);
            if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                let mut terminal_box = terminal_box(terminal, &self.key_binds)
                    .id(terminal_id)
                    // Modal dialogs own the keyboard: the terminal behind
                    // must never receive what is typed into them.
                    .disabled(self.core.show_context() || self.modal_open())
                    .on_context_menu(move |menu_state| Message::TabContextMenu(pane, menu_state))
                    .on_middle_click(move || Message::MiddleClick(pane, Some(entity_middle_click)))
                    .on_open_hyperlink(Some(Box::new(Message::LaunchUrl)))
                    .on_window_focused(|| Message::WindowFocused)
                    .on_window_unfocused(|| Message::WindowUnfocused)
                    .opacity(if t.transparent {
                        t.cosmic().alpha_map.blurred_alpha(t.cosmic().frosted)
                    } else {
                        self.config.opacity_ratio()
                    })
                    .padding(space_xxs)
                    .sharp_corners(self.core.window.sharp_corners)
                    .show_headerbar(self.config.show_headerbar)
                    .pane_border_radius((show_pane_borders || split).then_some(pane_corner_radius))
                    .border(if split && pane == focused_pane {
                        // With splits, the pane receiving keys is marked.
                        iced::Border {
                            color: Color::from(colors.accent_color()),
                            width: 1.0,
                            ..Default::default()
                        }
                    } else {
                        pane_border(colors, t.transparent, show_pane_borders || split)
                    });

                if self.config.focus_follow_mouse {
                    terminal_box = terminal_box.on_mouse_enter(move || Message::MouseEnter(pane));
                }

                // The terminal records what was under the right press; the widget opens the
                // menu on release, so build it from that state
                let context_link = terminal
                    .lock()
                    .unwrap()
                    .context_menu
                    .as_ref()
                    .map(|menu_state| menu_state.link.clone());
                if context_link.is_some() {
                    terminal_box = terminal_box.context_menu_open(true);
                }
                let mut context_menu = widget::context_menu(
                    terminal_box,
                    context_link.map(|link| {
                        menu::context_menu(&self.config, &self.key_binds, entity, link)
                    }),
                )
                .item_width(widget::menu::ItemWidth::Uniform(360))
                .on_close(Message::TabContextMenu(pane, None))
                .on_surface_action(Message::Surface);
                if let Some(window_id) = self.core.main_window_id() {
                    context_menu = context_menu.window_id(window_id);
                }
                tab_column = tab_column.push(context_menu);
                // Live state is in the global status bar; a pane keeps its
                // own bar only to offer reconnecting where the session ended.
                if let Some(connection) = tab_model.data::<connections::Connection>(entity)
                    && !connection.state.is_live()
                {
                    tab_column = tab_column.push(self.connection_bar(pane, entity, connection));
                }
            }

            //Only draw find in the currently focused pane
            if self.find && pane == self.pane_model.focused() {
                let find_input = widget::text_input::text_input(
                    fl!("find-placeholder"),
                    &self.find_search_value,
                )
                .id(self.find_search_id.clone())
                .on_input(Message::FindSearchValueChanged)
                // This is inverted for ease of use, usually in terminals you want to search
                // upwards, which is FindPrevious
                .on_submit(|_| {
                    if self.modifiers.contains(Modifiers::SHIFT) {
                        Message::FindNext
                    } else {
                        Message::FindPrevious
                    }
                })
                .width(Length::Fixed(320.0))
                .trailing_icon(named(
                    button::custom(icon_cache_get("edit-clear-symbolic", 16))
                        .on_press(Message::FindSearchValueChanged(String::new()))
                        .class(style::Button::Icon),
                    fl!("find-clear"),
                ));
                let find_widget = widget::row::with_children(vec![
                    find_input.into(),
                    widget::tooltip(
                        button::custom(icon_cache_get("go-up-symbolic", 16))
                            .on_press(Message::FindPrevious)
                            .padding(space_xxs)
                            .class(style::Button::Icon),
                        widget::text::body(fl!("find-previous")),
                        widget::tooltip::Position::Top,
                    )
                    .into(),
                    widget::tooltip(
                        button::custom(icon_cache_get("go-down-symbolic", 16))
                            .on_press(Message::FindNext)
                            .padding(space_xxs)
                            .class(style::Button::Icon),
                        widget::text::body(fl!("find-next")),
                        widget::tooltip::Position::Top,
                    )
                    .into(),
                    widget::space::horizontal().into(),
                    named(
                        button::custom(icon_cache_get("window-close-symbolic", 16))
                            .on_press(Message::Find(false))
                            .padding(space_xxs)
                            .class(style::Button::Icon),
                        fl!("find-close"),
                    ),
                ])
                .align_y(Alignment::Center)
                .padding(space_xxs)
                .spacing(space_xxs);

                tab_column = tab_column
                    .push(widget::layer_container(find_widget).layer(cosmic_theme::Layer::Primary));
            } else {
                // TODO
            }

            DndDestination::for_data::<DndDrop>(tab_column, move |data, action| {
                if let Some(data) = data {
                    if action == DndAction::Move {
                        Message::Drop(Some((pane, entity, data)))
                    } else {
                        log::warn!("unsuppported action: {:?}", action);
                        Message::Drop(None)
                    }
                } else {
                    Message::Drop(None)
                }
            })
            .apply(pane_grid::Content::new)
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .on_click(Message::PaneClicked)
        .on_resize(space_xxs, Message::PaneResized)
        .on_drag(Message::PaneDragged);

        //TODO: apply window border radius xs at bottom of window
        let grid: Element<'_, Message> = if show_pane_borders {
            // Each pane draws its own border stroke. Painting a filled
            // container behind the grid instead would stack its alpha with the
            // translucent panes and wash out the blurred backdrop.
            pane_grid.spacing(space_xxxs).into()
        } else {
            pane_grid.into()
        };
        let mut main = widget::column::with_capacity(4);
        // One bottom panel, shared by the file manager and the broadcast.
        let broadcast = self.broadcast.open;
        let files = self.files_bottom() && !broadcast;
        let maximized = if broadcast {
            self.broadcast.maximized
        } else {
            files && self.sessions.files_maximized()
        };
        // A maximized tool takes the area; terminals keep running.
        if !maximized {
            main = main.push(grid);
        }
        if files || broadcast {
            let left = if self.config.show_sessions {
                f32::from(self.config.panel_width) + design::RESIZE_HANDLE_WIDTH
            } else {
                0.0
            };
            let width = self.window_width - design::ACTIVITY_BAR_WIDTH - left - 24.0;
            let view = if broadcast {
                let pending = self
                    .files_bottom_available()
                    .then(|| self.sessions.sftp_activity().map_or(0, |(_, n)| n));
                let height = if maximized {
                    self.central_height()
                } else {
                    self.files_height()
                };
                let recording = self.config.command_history;
                let body = match self.broadcast.tab() {
                    broadcast::Tab::Commands => {
                        self.commands.details(width, height).map(Message::Commands)
                    }
                    broadcast::Tab::History => self
                        .history
                        .details(recording, width, height)
                        .map(Message::History),
                    broadcast::Tab::Compose => self
                        .broadcast
                        .composer(&self.terminal_targets(), recording, width, height)
                        .map(Message::Broadcast),
                };
                Some(
                    widget::column::with_capacity(2)
                        .push(
                            self.broadcast
                                .header(pending, width)
                                .map(Message::Broadcast),
                        )
                        .push(body)
                        .spacing(6)
                        .height(Length::Fill)
                        .into(),
                )
            } else {
                self.sessions
                    .files_bottom(self.core.main_window_id(), width)
                    .map(|view| view.map(Message::Sessions))
            };
            if let Some(view) = view {
                if !maximized {
                    main = main.push(self.files_handle());
                }
                main = main.push(
                    widget::container(view)
                        .padding([6, 8, 4, 8])
                        .width(Length::Fill)
                        .height(if maximized {
                            Length::Fill
                        } else {
                            Length::Fixed(self.files_height())
                        })
                        .class(cosmic::theme::Container::custom(design::side_panel_style)),
                );
            }
        }
        let main: Element<'_, Message> = main.width(Length::Fill).height(Length::Fill).into();

        let sftp_docked = self.sftp_docked();
        let mut content = widget::row::with_capacity(6).push(self.activity_bar());
        if self.config.show_sessions {
            // Keep room for the terminal in narrow windows.
            let max = (self.window_width - design::ACTIVITY_BAR_WIDTH - 360.0)
                .max(f32::from(config::PANEL_WIDTH_MIN));
            let width = self
                .panel_drag
                .unwrap_or(f32::from(self.config.panel_width))
                .min(max);
            content = content
                .push(
                    widget::container(match self.sessions.current_view() {
                        sessions::panel::View::Broadcast => self
                            .broadcast
                            .sidebar(&self.broadcast_targets(), width, self.core.main_window_id())
                            .map(Message::Broadcast)
                            .apply(side_view),
                        sessions::panel::View::Commands => self
                            .commands
                            .view(width, self.core.main_window_id())
                            .map(Message::Commands)
                            .apply(side_view),
                        sessions::panel::View::History => widget::column::with_capacity(2)
                            .push(self.history.header().map(Message::History))
                            .push(match self.history.tab() {
                                history::panel::Tab::Connections => {
                                    self.sessions.connection_history().map(Message::Sessions)
                                }
                                history::panel::Tab::Commands => self
                                    .history
                                    .list(
                                        self.config.command_history,
                                        width,
                                        self.core.main_window_id(),
                                    )
                                    .map(Message::History),
                            })
                            .spacing(8)
                            .apply(Element::from)
                            .apply(side_view),
                        _ => self
                            .sessions
                            .view(
                                self.core.main_window_id(),
                                sftp_docked || self.files_bottom(),
                            )
                            .map(Message::Sessions),
                    })
                    .width(Length::Fixed(width))
                    .height(Length::Fill)
                    .class(cosmic::theme::Container::custom(design::side_panel_style)),
                )
                .push(self.resize_handle(false));
        }
        // Always the same wrapper, so the widget tree (and the handle's
        // double-click state) is stable; it only listens while dragging.
        content = content.push(main);
        let sftp_width = self.sftp_width();
        if sftp_docked
            && let Some(sftp) = self
                .sessions
                .sftp_view(self.core.main_window_id(), sftp_width)
        {
            content = content.push(self.resize_handle(true)).push(
                widget::container(sftp.map(Message::Sessions))
                    .padding([8, 8, 0, 8])
                    .width(Length::Fixed(sftp_width))
                    .height(Length::Fill)
                    .class(cosmic::theme::Container::custom(design::side_panel_style)),
            );
        }
        let area = widget::mouse_area(
            widget::column::with_capacity(2)
                .push(content.height(Length::Fill))
                .push(widget::divider::horizontal::light())
                .push(self.status_bar()),
        );
        if self.panel_drag.is_some() || self.sftp_drag.is_some() || self.files_drag.is_some() {
            area.on_move(|point| Message::PanelDragMove(point.x, point.y))
                .on_release(Message::PanelDragEnd)
                .interaction(if self.files_drag.is_some() {
                    iced::mouse::Interaction::ResizingVertically
                } else {
                    iced::mouse::Interaction::ResizingHorizontally
                })
                .into()
        } else {
            area.into()
        }
    }

    fn system_theme_update(
        &mut self,
        _keys: &[&'static str],
        _new_theme: &cosmic::cosmic_theme::Theme,
    ) -> Task<Self::Message> {
        self.update(Message::SystemThemeChange)
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        struct ConfigSubscription;
        struct TerminalEventSubscription;
        struct ConnectionEventSubscription;

        Subscription::batch([
            event::listen_with(|event, status, _window_id| match event {
                Event::Keyboard(KeyEvent::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    ..
                }) => {
                    // Keys no widget (terminal, field) used may drive the
                    // session tree when it has focus.
                    // A field takes Escape for itself; dialogs still close on it.
                    if key == Key::Named(Named::Escape) && status == event::Status::Captured {
                        return Some(Message::FieldEscape);
                    }
                    let nav = match &key {
                        _ if status == event::Status::Captured || !modifiers.is_empty() => None,
                        Key::Named(Named::ArrowUp) => Some(tree_view::Nav::Up),
                        Key::Named(Named::ArrowDown) => Some(tree_view::Nav::Down),
                        Key::Named(Named::ArrowLeft) => Some(tree_view::Nav::Left),
                        Key::Named(Named::ArrowRight) => Some(tree_view::Nav::Right),
                        Key::Named(Named::Home) => Some(tree_view::Nav::Home),
                        Key::Named(Named::End) => Some(tree_view::Nav::End),
                        Key::Named(Named::Enter) => Some(tree_view::Nav::Enter),
                        Key::Named(Named::F2) => Some(tree_view::Nav::Rename),
                        _ => None,
                    };
                    Some(match nav {
                        Some(nav) => Message::TreeKey(nav, modifiers, physical_key, key),
                        None => Message::Key(modifiers, physical_key, key),
                    })
                }
                Event::Keyboard(KeyEvent::ModifiersChanged(modifiers)) => {
                    Some(Message::Modifiers(modifiers))
                }
                Event::Mouse(MouseEvent::ButtonReleased(MouseButton::Left)) => {
                    Some(Message::CopyPrimary(None))
                }
                Event::Window(iced::window::Event::Resized(size)) => {
                    Some(Message::WindowSize(size.width, size.height))
                }
                _ => None,
            }),
            Subscription::run_with(TypeId::of::<TerminalEventSubscription>(), |_| {
                stream::channel(
                    100,
                    |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
                        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
                        output.send(Message::TermEventTx(event_tx)).await.unwrap();

                        while let Some((pane, entity, event)) = event_rx.recv().await {
                            output
                                .send(Message::TermEvent(pane, entity, event))
                                .await
                                .unwrap();
                        }

                        panic!("terminal event channel closed");
                    },
                )
            }),
            if self.sessions.needs_tick() {
                cosmic::iced::time::every(std::time::Duration::from_millis(250))
                    .map(|_| Message::Sessions(sessions::panel::SessionsMessage::Tick))
            } else {
                Subscription::none()
            },
            Subscription::run_with(TypeId::of::<ConnectionEventSubscription>(), |_| {
                stream::channel(
                    16,
                    |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
                        use iced::futures::StreamExt;
                        let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
                        if output.send(Message::ConnectionEventTx(tx)).await.is_err() {
                            return;
                        }
                        while let Some(event) = rx.next().await {
                            if output.send(Message::ConnectionEvent(event)).await.is_err() {
                                break;
                            }
                        }
                    },
                )
            }),
            cosmic_config::config_subscription(
                TypeId::of::<ConfigSubscription>(),
                Self::APP_ID.into(),
                CONFIG_VERSION,
            )
            .map(|update| {
                if !update.errors.is_empty() {
                    log::debug!(
                        "errors loading config {:?}: {:?}",
                        update.keys,
                        update.errors
                    );
                }
                Message::Config(Box::new(update.config))
            }),
            match &self.dialog_opt {
                Some(dialog) => dialog.subscription(),
                None => Subscription::none(),
            },
        ])
    }
}

/// Whether this tab is terminal `id` and can receive input now.
fn takes_input(
    tabs: &segmented_button::SingleSelectModel,
    entity: segmented_button::Entity,
    id: u64,
) -> bool {
    match tabs.data::<connections::Connection>(entity) {
        Some(c) => c.id == id && c.state == connections::State::Connected,
        None => tabs
            .data::<LocalTerminal>(entity)
            .is_some_and(|t| t.0 == id),
    }
}

/// Padding of a side panel view drawn by the application.
fn side_view(view: Element<'_, Message>) -> Element<'_, Message> {
    let spacing = cosmic::theme::active().cosmic().spacing;
    widget::container(view)
        .padding([spacing.space_xs, spacing.space_xs, 0, spacing.space_xs])
        .into()
}

/// Unfocuses the widgets with the given ids, leaving every other focus alone.
///
/// Used when a sessions panel field is clicked: the field focused itself, and
/// the terminal widget, which keeps its own focus flag, must stop taking
/// keystrokes. Focusing the field by id instead is unreliable: libcosmic keeps a
/// widget's id across frames by tree position, so a field that replaced another
/// one (e.g. after switching the protocol) still answered to the old id.
fn local_time() -> String {
    // SAFETY: both pointers are valid for the calls; `localtime_r` fills `tm`.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

fn unfocus_widgets<T: Send + 'static>(ids: Vec<widget::Id>) -> Task<T> {
    use cosmic::iced::core::widget::operation::{Focusable, Operation};

    struct Unfocus(Vec<widget::Id>);

    impl<T> Operation<T> for Unfocus {
        fn focusable(
            &mut self,
            id: Option<&widget::Id>,
            _bounds: iced::Rectangle,
            state: &mut dyn Focusable,
        ) {
            if id.is_some_and(|id| self.0.contains(id)) {
                state.unfocus();
            }
        }

        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
            operate(self);
        }
    }

    cosmic::iced::runtime::task::effect(cosmic::iced::runtime::Action::widget(Unfocus(ids)))
}

/// Divider color painted behind the pane grid to form pane borders.
///
/// When blur is active the transparent container must be used, otherwise the
/// fill is opaque and hides the blurred desktop behind the window.
fn pane_divider_color(
    cosmic: &cosmic_theme::Theme,
    transparent: bool,
) -> cosmic::cosmic_theme::palette::Srgba {
    cosmic.background(transparent).divider
}

/// Border stroke drawn around each terminal pane.
///
/// The stroke sits on the pane edge rather than behind it, so the pane
/// interior keeps its own opacity and the blurred desktop stays visible.
fn pane_border(cosmic: &cosmic_theme::Theme, transparent: bool, show: bool) -> iced::Border {
    if show {
        iced::Border {
            color: Color::from(pane_divider_color(cosmic, transparent)),
            width: 1.0,
            ..Default::default()
        }
    } else {
        iced::Border::default()
    }
}

/// An icon-only button with its name as a tooltip.
fn named<'a>(button: impl Into<Element<'a, Message>>, name: String) -> Element<'a, Message> {
    widget::tooltip(
        button,
        widget::text::caption(name),
        widget::tooltip::Position::Bottom,
    )
    .into()
}

fn expand_label(expanded: bool) -> String {
    if expanded {
        fl!("collapse")
    } else {
        fl!("expand")
    }
}

#[cfg(test)]
mod tests {
    use super::{pane_border, pane_divider_color};

    #[test]
    fn compact_titles_keep_the_distinguishing_directory() {
        use super::compact_title;
        assert_eq!(compact_title("leo@athena:/tmp/termora-e2e"), "termora-e2e");
        assert_eq!(compact_title("leo@athena:~"), "~");
        assert_eq!(compact_title("leo@athena:/"), "/");
        // Titles that are not prompts (programs, user names) stay as they are.
        assert_eq!(compact_title("htop"), "htop");
        assert_eq!(compact_title("vim notes: draft"), "vim notes: draft");
    }

    #[test]
    fn pane_border_is_drawn_only_when_enabled() {
        // With borders off the pane must render exactly as before, so the
        // stroke has to be zero width rather than a transparent hairline.
        let theme = cosmic::cosmic_theme::Theme::dark_default();
        assert_eq!(pane_border(&theme, true, false).width, 0.0);
        assert!(pane_border(&theme, true, true).width > 0.0);
    }

    #[test]
    fn pane_border_uses_the_divider_color() {
        // The stroke is the only thing marking the pane edge now that nothing
        // is painted behind the grid, so it must match the theme divider.
        let theme = cosmic::cosmic_theme::Theme::dark_default();
        let expected = cosmic::iced::Color::from(pane_divider_color(&theme, true));
        assert_eq!(pane_border(&theme, true, true).color, expected);
    }

    #[test]
    fn pane_divider_is_translucent_when_blur_is_active() {
        // The divider is painted as a full-window container behind the pane
        // grid. With blur active it must keep alpha < 1 so the frosted
        // backdrop still shows through instead of a flat opaque fill.
        let theme = cosmic::cosmic_theme::Theme::dark_default();
        let color = pane_divider_color(&theme, true);
        assert!(
            color.alpha < 1.0,
            "expected translucent divider, got alpha {}",
            color.alpha
        );
    }

    #[test]
    fn pane_divider_is_opaque_without_blur() {
        // Without blur there is nothing to show through, so the divider keeps
        // the fully opaque background color.
        let theme = cosmic::cosmic_theme::Theme::dark_default();
        let color = pane_divider_color(&theme, false);
        assert!(
            (color.alpha - 1.0).abs() < f32::EPSILON,
            "expected opaque divider, got alpha {}",
            color.alpha
        );
    }
}
