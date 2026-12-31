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
        self, Alignment, Animation, Color, Event, Length, Limits, Padding, Subscription,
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
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

use config::{
    AppTheme, CONFIG_VERSION, ColorScheme, ColorSchemeId, ColorSchemeKind, Config, Profile,
    ProfileId,
};
mod config;
mod mouse_reporter;

mod icon_cache;

use key_bind::key_binds;
mod access;
mod key_bind;
mod keyring;

mod shortcuts;

mod broadcast;
mod commands;
mod connections;
mod design;
mod history;
mod host;
mod identity;
mod local_files;
mod localize;
mod renderer;
mod session_log;
mod sessions;
mod settings;
mod slide;
mod system;
mod tree_view;

use menu::menu_bar;
mod menu;

use terminal::{Terminal, TerminalPaneGrid, TerminalScroll};
mod terminal;

use terminal_box::terminal_box;

use crate::access::{Kind, access};
use crate::dnd::DndDrop;
use crate::menu::MenuState;
mod terminal_box;

#[cfg(feature = "password_manager")]
mod password_manager;
mod ported_themes;
mod terminal_theme;

mod dnd;

use clap_lex::RawArgs;

static TAB_NAME_ID: LazyLock<widget::Id> = LazyLock::new(widget::Id::unique);
static PASTE_CANCEL_ID: LazyLock<widget::Id> = LazyLock::new(widget::Id::unique);

/// Width range of a terminal tab, so a few tabs do not stretch across wide
/// windows and many tabs stay readable before overflowing.
const TAB_MIN_WIDTH: u16 = 120;
const TAB_MAX_WIDTH: u16 = 240;
/// Space between two tabs.
const TAB_GAP: u16 = 6;
/// Characters that fit in a tab of that width.
const TAB_CHARS: usize = 24;

pub fn icon_cache_get(name: &'static str, size: u16) -> widget::icon::Icon {
    icon_cache::from_name(name).size(size).icon()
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
        renderer::select(config.software_rendering);
    }

    // Set settings
    let mut settings = Settings::default();
    settings = settings.theme(config.ui_theme());
    if let Some(icons) = icon_cache::toolkit_theme() {
        settings = settings.default_icon_theme(icons);
    }
    // Closing from the window manager asks the same as the close button.
    settings = settings.exit_on_close(false);
    #[cfg(feature = "wayland")]
    let interfaces = wayland_interfaces();
    #[cfg(feature = "wayland")]
    let can_blur = interfaces.iter().any(|name| {
        name == "ext_background_effect_manager_v1" || name == "org_kde_kwin_blur_manager"
    });
    #[cfg(not(feature = "wayland"))]
    let can_blur = false;

    // niri fills the area behind windows that draw their own decorations with
    // the color of its focus ring, which hides the desktop behind a transparent
    // terminal. Elsewhere, or in a niri without `prefer-no-csd`, asking for
    // decorations adds a second title bar.
    #[cfg(feature = "wayland")]
    {
        let niri = is_niri(
            env::var("XDG_CURRENT_DESKTOP").ok().as_deref(),
            env::var_os("NIRI_SOCKET").is_some(),
        );
        settings = settings.client_decorations(
            !(niri
                && interfaces
                    .iter()
                    .any(|name| name == "zxdg_decoration_manager_v1")),
        );
    }
    settings = settings.size_limits(Limits::NONE.min_width(360.0).min_height(180.0));

    // Flags
    let flags = Flags {
        config_handler,
        config,
        shortcuts_config,
        startup_options,
        term_config,
        can_blur,
    };

    // Run the cosmic app
    cosmic::app::run::<App>(settings, flags)?;
    session_log::wait_for_writers();

    Ok(())
}

/// Names of the interfaces the compositor offers; empty outside Wayland.
#[cfg(feature = "wayland")]
fn wayland_interfaces() -> Vec<String> {
    use cosmic::cctk::wayland_client::{
        Connection, Dispatch, QueueHandle,
        globals::{GlobalListContents, registry_queue_init},
        protocol::wl_registry::{Event, WlRegistry},
    };

    struct Globals;
    impl Dispatch<WlRegistry, GlobalListContents> for Globals {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    // An inherited connection can be used once: it belongs to the window.
    if env::var_os("WAYLAND_SOCKET").is_some() {
        return Vec::new();
    }
    let Ok(connection) = Connection::connect_to_env() else {
        return Vec::new();
    };
    let Ok((globals, _)) = registry_queue_init::<Globals>(&connection) else {
        return Vec::new();
    };
    globals
        .contents()
        .with_list(|list| list.iter().map(|global| global.interface.clone()).collect())
}

/// Whether the compositor is niri. Its socket only counts without a desktop
/// name: the variable may outlive a niri session.
#[cfg(feature = "wayland")]
fn is_niri(desktop: Option<&str>, socket: bool) -> bool {
    desktop.map_or(socket, |names| {
        names
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("niri"))
    })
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
    can_blur: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    About,
    ClearScrollback,
    ColorSchemes,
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
    TabDuplicate,
    TabRename,
    TabSftp,
    TabLogStart,
    TabLogStop,
    TabLogToggle,
    TabLogFolder,
    TabNext,
    TabPrev,
    TabMoveLeft,
    TabMoveRight,
    ToggleFullscreen,
    FocusPanel,
    ToggleSessions,
    ToggleSidebar,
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
            Self::ColorSchemes => {
                Message::ToggleContextPage(ContextPage::Settings(settings::Page::Appearance))
            }
            Self::Copy => Message::Copy(entity_opt),
            Self::CopyUrlByMenu => Message::CopyUrlByMenu,
            Self::CopyOrSigint => Message::CopyOrSigint(entity_opt),
            Self::CopyPrimary => Message::CopyPrimary(entity_opt),
            Self::Find => Message::Find(true),
            Self::KeyboardShortcuts => {
                Message::ToggleContextPage(ContextPage::Settings(settings::Page::Shortcuts))
            }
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
            Self::Settings => Message::ToggleSettings,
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
            Self::TabDuplicate => Message::TabDuplicate(entity_opt),
            Self::TabRename => Message::TabRename(entity_opt),
            Self::TabSftp => Message::TabSftp(entity_opt),
            Self::TabLogStart => Message::TabLogStart(entity_opt),
            Self::TabLogStop => Message::TabLogStop(entity_opt),
            Self::TabLogToggle => Message::TabLogToggle(entity_opt),
            Self::TabLogFolder => Message::TabLogFolder(entity_opt),
            Self::TabNext => Message::TabNext,
            Self::TabPrev => Message::TabPrev,
            Self::TabMoveLeft => Message::TabMoveLeft,
            Self::TabMoveRight => Message::TabMoveRight,
            Self::ToggleFullscreen => Message::ToggleFullscreen,
            Self::FocusPanel => Message::FocusPanel,
            Self::ToggleSessions => Message::ToggleSessions,
            Self::ToggleSidebar => Message::ToggleSidebar,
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
    SettingsScrolled(f32),
    ShortcutConflictCancel,
    ShortcutConflictReplace,
    ShortcutRemove(shortcuts::Binding, shortcuts::BindingSource),
    ShortcutReset(shortcuts::KeyBindAction),
    ShortcutSearch(String),
    MouseEnter(pane_grid::Pane),
    Opacity(u8),
    Blur(bool),
    WindowOpened,
    PaneClicked(pane_grid::Pane),
    PaneDragged(pane_grid::DragEvent),
    PaneFocusAdjacent(pane_grid::Direction),
    PaneResized(pane_grid::ResizeEvent),
    PaneSplit(pane_grid::Axis),
    PaneToggleMaximized,
    #[cfg(feature = "password_manager")]
    PasswordManager(password_manager::PasswordManagerMessage),
    Paste(Option<segmented_button::Entity>),
    PastePrimary(Option<segmented_button::Entity>),
    PasteValue(Option<segmented_button::Entity>, String),
    PasteGo,
    PasteCancel,
    PasteFocus,
    PasteShowAll,
    PasteAsk(bool),
    PasteConfirm(bool),
    Sessions(sessions::panel::SessionsMessage),
    KeyboardNav(cosmic::keyboard_nav::Action),
    /// Moves the keyboard between the terminal and the rest of the window.
    FocusPanel,
    RowActions(Option<widget::Id>, Vec<(String, Message)>),
    RowAction(usize),
    RowActionsClose,
    ToggleSessions,
    ToggleSidebar,
    /// Redraws while a side panel slides.
    SlideFrame,
    SystemUsage((Option<u64>, system::Report)),
    /// Output settled: a shell may be in another directory.
    DirectoriesCheck,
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
    /// Input of one of the windows. The file picker's is not for this one:
    /// typing there must not reach the shortcuts here.
    InWindow(window::Id, Box<Message>),
    WindowSize(f32, f32),
    /// The window manager asks to close the window.
    CloseRequested,
    /// The main window is gone.
    Exit,
    /// The keyring lookup for an SSH launch finished.
    SshLaunch(
        u64,
        Box<sessions::LaunchSpec>,
        keyring::Existing,
        Result<Option<secstr::SecUtf8>, connections::credentials::Error>,
    ),
    /// Stops waiting for the keyring.
    KeyringCancel,
    KeyringRetry,
    KeyringSkip,
    KeyringDismiss,
    SshReconnect(pane_grid::Pane, segmented_button::Entity),
    ReconnectConfirm,
    ReconnectCancel,
    BackgroundLaunch(
        Box<BackgroundLaunch>,
        Result<Option<secstr::SecUtf8>, connections::credentials::Error>,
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
    ShowHeaderBar(bool),
    ShowPaneBorders(bool),
    UiDensity(Density),
    SyntaxTheme(ColorSchemeKind, usize),
    ThemeColors(bool),
    SystemThemeChange,
    TabNewInheritWorkingDirectory(bool),
    TabActivate(segmented_button::Entity),
    TabActivateJump(usize),
    TabClose(Option<segmented_button::Entity>),
    /// Tab ids are only unique inside their pane.
    TabCloseIn(pane_grid::Pane, segmented_button::Entity),
    TabCloseConfirm,
    TabCloseCancel,
    TabContextAction(segmented_button::Entity, Action),
    TabContextMenu(pane_grid::Pane, Option<MenuState>),
    /// Right click on a tab.
    TabPressed(pane_grid::Pane, segmented_button::Entity),
    /// Opens the same thing again, in a tab of the focused pane.
    TabDuplicate(Option<segmented_button::Entity>),
    /// Opens `sftp` on the server of an SSH tab.
    TabSftp(Option<segmented_button::Entity>),
    /// Asks where to log what a tab shows.
    TabLogStart(Option<segmented_button::Entity>),
    TabLogPicked(pane_grid::Pane, segmented_button::Entity, DialogResult),
    TabLogStop(Option<segmented_button::Entity>),
    TabLogToggle(Option<segmented_button::Entity>),
    TabLogFolder(Option<segmented_button::Entity>),
    /// A log was closed, or could not be written.
    TabLogEnded(
        pane_grid::Pane,
        segmented_button::Entity,
        u64,
        PathBuf,
        Result<(), String>,
    ),
    LogNoticeOpen,
    LogNoticeExpired(u64),
    TabRename(Option<segmented_button::Entity>),
    TabRenameInput(String),
    TabRenameSubmit,
    TabRenameCancel,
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
    /// Shows a page; unlike the toggle it never closes the dialog.
    ContextPage(ContextPage),
    /// Opens the settings on the category used last, or closes them.
    ToggleSettings,
    Scrollback(usize),
    TunnelTimeout(usize),
    SftpParallel(usize),
    PickDownloadDir,
    DownloadDirPicked(DialogResult),
    DownloadDir(Option<PathBuf>),
    AskRestore(settings::Restore),
    RestoreConfirm,
    RestoreCancel,
    UpdateDefaultProfile((bool, ProfileId)),
    SoftwareRendering(bool),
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
    Profiles,
    Settings(settings::Page),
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
    shortcut_capture: Option<shortcuts::KeyBindAction>,
    shortcut_conflict: Option<ShortcutConflict>,
    shortcut_search_id: widget::Id,
    shortcut_search_regex: Option<regex::Regex>,
    shortcut_search_value: String,
    modifiers: Modifiers,
    #[cfg(feature = "password_manager")]
    password_mgr: password_manager::PasswordManager,
    sessions: sessions::panel::SessionsPanel,
    /// Panel width while its resize handle is dragged.
    panel_drag: Option<f32>,
    /// The activity bar and the side panel sliding in or out.
    sidebar_slide: Animation<bool>,
    panel_slide: Animation<bool>,
    /// Closing the window was asked while tunnels run; `true` when it came
    /// from closing the last tab (a new tab replaces it if the user stays).
    exit_prompt: Option<bool>,
    close_prompt: Option<ClosePrompt>,
    paste_prompt: Option<PastePrompt>,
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
    /// Latest file manager connection asked for, by tab.
    sftp_attempts: HashMap<u64, u64>,
    reconnect_prompt: Option<ReconnectPrompt>,
    /// The settings dialog shows `context_page`.
    settings_open: bool,
    /// Category used last.
    settings_page: settings::Page,
    /// The compositor can blur what is behind windows.
    can_blur: bool,
    settings_scroll_id: widget::Id,
    /// Kept so that a confirmation, which replaces the dialog, returns to
    /// the same place.
    settings_scroll: f32,
    restore_prompt: Option<settings::Restore>,
    tab_rename: Option<TabRename>,
    log_notice: Option<LogNotice>,
    /// The last system report, and the connection it is about; none for this
    /// computer.
    system: (Option<u64>, system::Report),
    /// A look at the shells' directories is scheduled.
    directories_due: bool,
    /// Where Termora was started, for its first terminal.
    launch_directory: Option<PathBuf>,
    /// Context menu of a panel row, opened with the keyboard.
    row_actions: Option<Vec<(String, Message)>>,
    /// The row it was opened from, which gets the keyboard back.
    row_focus: Option<widget::Id>,
    /// Connections waiting for the keyring.
    keyring_waits: Vec<keyring::Wait>,
    keyring_notice: Option<keyring::Notice>,
    /// Why the captured combination was refused.
    shortcut_error: Option<String>,
}

/// Identifies a local terminal (stored as tab data), from the same counter as
/// connection ids. SSH terminals are identified by their connection.
struct LocalTerminal(u64);

/// Identifies a tab for as long as it is open, through reconnections; from
/// the same counter.
struct TabId(u64);

/// The file manager was asked for with the connection: it opens once that is up.
struct FilesWanted;

/// Several lines are about to be pasted.
struct PastePrompt {
    pane: pane_grid::Pane,
    entity: segmented_button::Entity,
    /// The terminal, or connection attempt, it was asked for.
    terminal: u64,
    name: String,
    address: Option<String>,
    production: bool,
    text: String,
    keep_asking: bool,
    /// The whole text is on screen, not just its start.
    all: bool,
}

/// A paste as it is shown before it is sent, with control characters made
/// visible.
struct PastePreview {
    lines: usize,
    text: String,
    /// The end is missing.
    cut: bool,
}

/// Only the start of a long text, unless `all` of it is asked for.
fn paste_preview(text: &str, all: bool) -> PastePreview {
    const LINES: usize = 200;
    const BYTES: usize = 16 * 1024;
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut preview = String::new();
    let mut cut = false;
    'lines: for (index, line) in text.lines().enumerate() {
        for c in line.chars() {
            if !all && (index >= LINES || preview.len() >= BYTES) {
                cut = true;
                break 'lines;
            }
            match c {
                '\t' => preview.push_str("    "),
                c if c.is_control() => preview.extend(c.escape_default()),
                c => preview.push(c),
            }
        }
        preview.push('\n');
    }
    PastePreview {
        lines: text.lines().count(),
        text: preview,
        cut,
    }
}

/// Closing this tab would interrupt something.
struct ClosePrompt {
    pane: pane_grid::Pane,
    entity: segmented_button::Entity,
    name: String,
    /// It has a live connection; otherwise a program runs in its shell.
    connected: bool,
    transfers: usize,
}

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
        tab: u64,
        session_id: String,
        name: String,
        target: connections::ssh::SshTarget,
    },
}

/// The dialog asking for a tab's name.
struct TabRename {
    pane: pane_grid::Pane,
    entity: segmented_button::Entity,
    text: String,
}

/// Name the user gave to a tab; it stays whatever runs in it.
struct CustomTitle(String);

/// Name of the session a tab was opened for.
struct SessionName(String);

/// Outcome of the last log that ended, for the status bar.
struct LogNotice {
    id: u64,
    path: PathBuf,
    error: Option<String>,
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

    /// A page is open, in the drawer or in the settings dialog.
    fn context_open(&self) -> bool {
        self.core.show_context() || self.settings_open
    }

    fn settings_scroll_to(&self, y: f32) -> Task<Message> {
        iced::widget::scrollable::scroll_to(
            self.settings_scroll_id.clone(),
            iced::widget::scrollable::AbsoluteOffset {
                x: Some(0.0),
                y: Some(y),
            },
        )
    }

    fn open_context(&mut self, page: ContextPage) -> Task<Message> {
        // A shortcut being captured must not bind a key typed later.
        self.shortcut_capture = None;
        self.shortcut_error = None;
        self.clear_shortcut_conflict();
        #[cfg(feature = "password_manager")]
        if self.context_page == ContextPage::PasswordManager {
            self.password_mgr.clear();
        }
        self.context_page = page;
        self.settings_open = page != ContextPage::About;
        self.core.set_show_context(!self.settings_open);
        self.pane_model.unfocus_all_terminals();
        // The terminal, or the field of the page that goes away, must not
        // keep the keyboard.
        let mut tasks = vec![
            unfocus_widgets(self.terminal_ids.values().cloned().collect()),
            self.settings_scroll_to(0.0),
        ];
        match page {
            ContextPage::Settings(page) => {
                self.settings_page = page;
                self.shortcut_search_regex = None;
                self.shortcut_search_value.clear();
                if page == settings::Page::Shortcuts {
                    tasks.push(widget::text_input::focus(self.shortcut_search_id.clone()));
                }
            }
            ContextPage::ColorSchemes(selected) => {
                self.color_scheme_errors.clear();
                self.color_scheme_expanded = None;
                self.color_scheme_renaming = None;
                self.color_scheme_tab_model = widget::segmented_button::Model::default();
                for (kind, label) in [
                    (ColorSchemeKind::Dark, fl!("dark")),
                    (ColorSchemeKind::Light, fl!("light")),
                ] {
                    let entity = self
                        .color_scheme_tab_model
                        .insert()
                        .text(label)
                        .data(kind)
                        .id();
                    if kind == selected {
                        self.color_scheme_tab_model.activate(entity);
                    }
                }
            }
            #[cfg(feature = "password_manager")]
            ContextPage::PasswordManager => {
                self.password_mgr.destination = self.password_destination();
                tasks.push(self.password_mgr.ask(password_manager::Query::List));
            }
            ContextPage::Profiles | ContextPage::About => {}
        }
        Task::batch(tasks)
    }

    /// Closes the page and gives the keyboard back to the terminal.
    fn close_context(&mut self) -> Task<Message> {
        self.shortcut_capture = None;
        self.shortcut_error = None;
        self.clear_shortcut_conflict();
        #[cfg(feature = "password_manager")]
        if self.context_page == ContextPage::PasswordManager {
            self.password_mgr.clear();
        }
        self.settings_open = false;
        self.core.set_show_context(false);
        self.keyboard_to_terminal();
        self.update_focus()
    }

    /// Hands the transfer preferences to the file manager.
    fn apply_transfer_settings(&mut self) -> Task<Message> {
        let [min, .., max] = config::SFTP_PARALLEL;
        self.sessions
            .set_transfer_settings(sessions::sftp_view::TransferSettings {
                dir: (!self.config.download_dir.is_empty())
                    .then(|| PathBuf::from(&self.config.download_dir)),
                parallel: usize::from(self.config.sftp_parallel.clamp(min, max)),
            })
    }

    /// Settings of a new terminal; open ones keep the lines they have.
    fn new_term_config(&self) -> term::Config {
        let [min, .., max] = config::SCROLLBACK;
        term::Config {
            scrolling_history: self.config.scrollback.clamp(min, max) as usize,
            ..self.term_config.clone()
        }
    }

    /// Uses a font family in every terminal.
    fn apply_font_family(&self, name: &str) {
        let mut font_system = font_system().write().unwrap();
        font_system.raw().shape_run_cache.trim(0);
        font_system.raw().db_mut().set_monospace_family(name);
        drop(font_system);
        for (_pane, tabs) in self.pane_model.panes.iter() {
            for entity in tabs.iter() {
                if let Some(terminal) = tabs.data::<Mutex<Terminal>>(entity) {
                    terminal.lock().unwrap().update_cell_size();
                }
            }
        }
    }

    /// Default preferences, keeping the user's data; see
    /// [`Config::with_default_preferences`].
    fn restore_preferences(&mut self) -> Task<Message> {
        self.config = self.config.with_default_preferences();
        if let Some(handler) = &self.config_handler
            && let Err(error) = self.config.write_entry(handler)
        {
            log::warn!("failed to save the restored preferences: {error}");
        }
        self.apply_font_family(&self.config.font_name);
        self.set_curr_font_weights_and_stretches();
        self.reset_terminal_panes_zoom();
        let transfers = self.apply_transfer_settings();
        Task::batch([transfers, self.update_config()])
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
        cosmic::command::set_theme(theme).chain(self.apply_blur())
    }

    /// Asks for the blur behind the window, or for its end. With the desktop's
    /// frosted glass, libcosmic does it.
    fn apply_blur(&self) -> Task<Message> {
        if !self.can_blur || self.core.system_theme().transparent {
            return Task::none();
        }
        let Some(window) = self.core.main_window_id() else {
            return Task::none();
        };
        // Costs the compositor a pass even when nothing shows through.
        if self.config.blur && self.config.opacity < 100 {
            iced::window::enable_blur(window)
        } else {
            iced::window::disable_blur(window)
        }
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
        if self.context_open() {
            Task::none()
        } else if self.find {
            widget::text_input::focus(self.find_search_id.clone())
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
        Task::batch([self.show_title(pane), self.update_focus()])
    }

    /// Shows the title of a pane's active tab in the window title. The header
    /// always shows the name of the application.
    fn show_title(&mut self, pane: pane_grid::Pane) -> Task<Message> {
        let files = self.sync_files();
        let title = match self.pane_model.panes.get(pane) {
            Some(tab_model) => {
                let active = tab_model.active();
                // The window title keeps the shell's full title; tabs show it compact.
                tab_model
                    .data::<FullTitle>(active)
                    .filter(|_| tab_model.data::<CustomTitle>(active).is_none())
                    .map(|title| title.0.clone())
                    .or_else(|| tab_model.data::<TabTitle>(active).map(TabTitle::full))
            }
            None => {
                log::error!("Failed to get the specific pane");
                None
            }
        };
        let window_title = match &title {
            Some(title) => format!("{title} — {}", identity::APP_NAME),
            None => identity::APP_NAME.to_string(),
        };
        let title = match self.core.main_window_id() {
            Some(window_id) => self.set_window_title(window_title, window_id),
            None => Task::none(),
        };
        Task::batch([files, title])
    }

    /// Brings the focused tab's file manager to the front.
    fn sync_files(&mut self) -> Task<Message> {
        let focused = self.pane_model.focused();
        let id = |tabs: &segmented_button::SingleSelectModel| {
            tabs.data::<TabId>(tabs.active()).map(|id| id.0)
        };
        let shown: Vec<u64> = self
            .pane_model
            .panes
            .panes
            .values()
            .filter_map(id)
            .collect();
        let tab = self.pane_model.panes.get(focused).and_then(id);
        self.sessions.set_front(tab, &shown)
    }

    fn tab_id(&self, pane: pane_grid::Pane, entity: segmented_button::Entity) -> Option<u64> {
        let tabs = self.pane_model.panes.get(pane)?;
        tabs.data::<TabId>(entity).map(|id| id.0)
    }

    fn find_tab(&self, id: u64) -> Option<(pane_grid::Pane, segmented_button::Entity)> {
        self.pane_model.panes.iter().find_map(|(pane, tabs)| {
            tabs.iter()
                .find(|entity| tabs.data::<TabId>(*entity).is_some_and(|tab| tab.0 == id))
                .map(|entity| (*pane, entity))
        })
    }

    fn tab_connection(&self, tab: u64) -> Option<&connections::Connection> {
        let (pane, entity) = self.find_tab(tab)?;
        self.pane_model.panes.get(pane)?.data(entity)
    }

    /// Goes to a tab, in whichever pane it is.
    fn go_to_tab(
        &mut self,
        pane: pane_grid::Pane,
        entity: segmented_button::Entity,
    ) -> Task<Message> {
        self.pane_model.set_focus(pane);
        self.update(Message::TabActivate(entity))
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
                                access::dropdown(
                                    &self.theme_names_dark,
                                    dark_selected,
                                    Length::Shrink,
                                    move |theme_i| {
                                        Message::ProfileSyntaxTheme(
                                            profile_id,
                                            ColorSchemeKind::Dark,
                                            theme_i,
                                        )
                                    },
                                ),
                            ),
                        )
                        .add(
                            //TODO: rename to color-scheme-light?
                            widget::settings::item::builder(fl!("syntax-light")).control(
                                access::dropdown(
                                    &self.theme_names_light,
                                    light_selected,
                                    Length::Shrink,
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
                                access::toggler(
                                    self.get_default_profile().is_some_and(|p| p == profile_id),
                                    move |t| Message::UpdateDefaultProfile((t, profile_id)),
                                ),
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
                                access::toggler(profile.drain_on_exit, move |t| {
                                    Message::ProfileHold(profile_id, t)
                                })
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
        // The first terminal starts where Termora did; later ones, at home.
        let start_directory = self
            .launch_directory
            .take()
            .or_else(|| env::home_dir().filter(|home| home.is_dir()));
        self.pane_model.set_focus(pane);
        self.keyboard_to_terminal();
        match &self.term_event_tx_opt {
            Some(term_event_tx) => {
                let color_scheme_kind = self.config.color_scheme_kind(self.core.system_theme());
                let colors = self.terminal_colors(profile_id_opt).copied();
                match colors {
                    Some(colors) => {
                        let current_pane = self.pane_model.focused();
                        let term_config = self.new_term_config();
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
                                        })
                                        .or(start_directory),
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
                                    options.working_directory =
                                        inherited_working_directory.or(start_directory);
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
                                term_config,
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
                                    tab_model.data_set(entity, TabId(self.next_connection_id));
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
        if let Some(entity) = self.pane_model.panes.get(pane).map(|tabs| tabs.active()) {
            self.name_tab(pane, entity);
        }
        self.update_title(Some(pane))
    }
}

impl App {
    /// Slides the activity bar and the side panel to where the settings say.
    fn sync_slides(&mut self) {
        let now = Instant::now();
        for (slide, shown) in [
            (&mut self.sidebar_slide, self.config.show_sidebar),
            (&mut self.panel_slide, self.config.panel_shown()),
        ] {
            if slide.value() != shown {
                slide.go_mut(shown, now);
            }
        }
    }

    fn activity_bar_width(&self) -> f32 {
        if self.config.show_sidebar {
            design::ACTIVITY_BAR_WIDTH
        } else {
            0.0
        }
    }

    /// Vertical bar with one icon per side panel view and settings at the bottom.
    fn activity_bar(&self) -> Element<'_, Message> {
        let active = self
            .config
            .panel_shown()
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
            let button = widget::button::custom(crate::icon_cache::from_name(icon).size(20))
                .on_press(message)
                .padding(8)
                .class(design::activity_button(selected))
                .id(activity_id(icon));
            let button = button;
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
                self.settings_open,
                Message::ToggleSettings,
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
        let left = if self.config.panel_shown() {
            f32::from(self.config.panel_width) + design::RESIZE_HANDLE_WIDTH
        } else {
            0.0
        };
        let right = f32::from(config::SFTP_WIDTH_MIN) + design::RESIZE_HANDLE_WIDTH;
        self.window_width - self.activity_bar_width() - left - right >= 360.0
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
        let left = if self.config.panel_shown() {
            f32::from(self.config.panel_width) + design::RESIZE_HANDLE_WIDTH
        } else {
            0.0
        };
        // Never squeeze the terminal under 360 px.
        let max = (self.window_width - self.activity_bar_width() - left - 360.0)
            .max(f32::from(config::SFTP_WIDTH_MIN));
        self.sftp_drag
            .unwrap_or(f32::from(self.config.sftp_width))
            .min(max)
    }

    /// Header items in the text color; libcosmic draws them in the accent one.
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
                tabs.icon_set(entity, crate::icon_cache::from_name(name).size(16).icon());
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
                    let sessions_changed = config.panel_shown() != self.config.panel_shown();
                    self.config = *config;
                    self.sync_slides();
                    if self.panel_drag.is_none() {
                        self.sessions.set_width(f32::from(self.config.panel_width));
                    }
                    if sessions_changed && self.config.panel_shown() {
                        return Task::batch([self.sessions.ensure_loaded(), self.update_config()]);
                    }
                    if shortcuts_changed {
                        self.shortcuts_config =
                            shortcuts::ShortcutsConfig::new(self.config.shortcuts_custom.clone());
                        self.key_binds = key_binds(&self.shortcuts_config);
                    }
                    self.set_curr_font_weights_and_stretches();
                    let transfers = self.apply_transfer_settings();
                    return Task::batch([transfers, self.update_config()]);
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
            Message::DefaultFont(index) => match self.font_names.get(index) {
                Some(font_name) => {
                    if font_name != &self.config.font_name {
                        self.apply_font_family(font_name);
                        config_set!(font_name, font_name.to_string());
                        config_set!(font_weight, self.config.font_weight);
                        self.set_curr_font_weights_and_stretches();

                        return self.update_config();
                    }
                }
                None => {
                    log::warn!("failed to find font with index {}", index);
                }
            },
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
                let files = self.sync_files();
                if self.drop_on_sftp(pane, entity, &data.paths) {
                    return Task::batch([files, self.update_focus()]);
                }
                if let Ok(value) = shlex::try_join(data.paths.iter().filter_map(|p| p.to_str())) {
                    return Task::batch([
                        files,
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
                    self.sync_files(),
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
                if self.modal_open() && self.shortcut_capture.is_none() {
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
                if self.modal_open() && self.shortcut_capture.is_none() {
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
                        self.shortcut_error = shortcuts::binding_refused(&binding);
                        if self.shortcut_error.is_some() {
                            // Another combination can be tried right away.
                            return Task::none();
                        }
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
                    && (self.sessions.has_sftp()
                        || self.focused_connection().is_some()
                        || self.focused_is_local())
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
                            || ((self.panel_focus || self.context_open())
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
                return Task::batch([self.sync_files(), self.update_focus()]);
            }
            Message::ShortcutCaptureCancel => {
                self.shortcut_capture = None;
                self.shortcut_error = None;
            }
            Message::ShortcutCaptureStart(action) => {
                self.shortcut_capture = Some(action);
                self.shortcut_error = None;
                // The combination must not be typed into the search.
                return unfocus_widgets(vec![self.shortcut_search_id.clone()]);
            }
            Message::SettingsScrolled(y) => self.settings_scroll = y,
            Message::ShortcutConflictCancel => {
                self.clear_shortcut_conflict();
                return self.settings_scroll_to(self.settings_scroll);
            }
            Message::ShortcutConflictReplace => {
                if let Some(conflict) = self.shortcut_conflict.clone() {
                    self.apply_shortcut_binding(conflict.binding, conflict.new_action);
                }
                self.clear_shortcut_conflict();
                return self.settings_scroll_to(self.settings_scroll);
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
                return self.apply_blur();
            }
            Message::Blur(blur) => {
                config_set!(blur, blur);
                return self.apply_blur();
            }
            Message::WindowOpened => return self.apply_blur(),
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
                if view == sessions::panel::View::Files
                    && let Some(task) = self.open_focused_files()
                {
                    return task;
                }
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
                let show = !(self.config.panel_shown() && self.sessions.current_view() == view);
                self.sessions.set_view(view);
                if view.key() != self.config.panel_view {
                    config_set!(panel_view, view.key().to_string());
                }
                let toggle = if show != self.config.panel_shown() {
                    self.update(Message::ToggleSessions)
                } else {
                    Task::none()
                };
                if show && view == sessions::panel::View::Broadcast {
                    self.broadcast.use_selection();
                    return Task::batch([toggle, self.update_broadcast(broadcast::Message::Open)]);
                }
                return toggle;
            }
            Message::PanelDragStart => {
                self.panel_drag = Some(f32::from(self.config.panel_width));
            }
            Message::ShowFiles => {
                let busy = self.sessions.busy_files();
                let tab = busy
                    .iter()
                    .find(|(tab, _)| self.sessions.is_front(*tab))
                    .or(busy.first())
                    .map(|(tab, _)| *tab);
                if let Some(tab) = tab {
                    return self.show_files(tab, sessions::sftp_view::FilesTab::Transfers);
                }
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
                if let Some(task) = self.open_focused_files() {
                    return task;
                }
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
                    let width = (x - self.activity_bar_width()).clamp(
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
            Message::InWindow(id, message) => {
                let picker = self.dialog_opt.as_ref().map(|d| d.window_id());
                let main = self.core.main_window_id();
                if picker == Some(id) && matches!(*message, Message::CloseRequested) {
                    // Closed by the compositor, which the picker does not
                    // report: left open here, no other one could be shown.
                    self.dialog_opt = None;
                    self.sessions.forget_pick();
                    return window::close(id);
                }
                let own = match *message {
                    Message::WindowSize(..) | Message::CloseRequested => main == Some(id),
                    _ => picker != Some(id),
                };
                if own {
                    return self.update(*message);
                }
            }
            Message::WindowSize(width, height) => {
                let docked = self.sftp_docked();
                self.window_height = height;
                self.window_width = width;
                // No longer fits on the right: the side panel takes it.
                if docked && !self.sftp_docked() {
                    return self.show_view(sessions::panel::View::Files);
                }
            }
            Message::CloseRequested => return self.update(Message::AskExit(false)),
            Message::Exit => {
                for tabs in self.pane_model.panes.panes.values() {
                    for terminal in tabs
                        .iter()
                        .filter_map(|entity| tabs.data::<Mutex<Terminal>>(entity))
                    {
                        terminal.lock().unwrap().log.stop();
                    }
                }
                return iced::exit();
            }
            Message::PanelWidthReset => {
                self.panel_drag = None;
                self.sessions
                    .set_width(f32::from(config::PANEL_WIDTH_DEFAULT));
                config_set!(panel_width, config::PANEL_WIDTH_DEFAULT);
            }
            Message::ToggleSessions => {
                let show = !self.config.panel_shown();
                config_set!(show_sessions, show);
                if show && !self.config.show_sidebar {
                    config_set!(show_sidebar, true);
                }
                self.sync_slides();
                let load = if show {
                    self.sessions.ensure_loaded()
                } else {
                    Task::none()
                };
                // The composer below keeps the keyboard.
                if !show && !self.broadcast.open {
                    self.keyboard_to_terminal();
                }
                return Task::batch([load, self.restore_files(), self.update_focus()]);
            }
            Message::ToggleSidebar => {
                config_set!(show_sidebar, !self.config.show_sidebar);
                self.sync_slides();
                let load = if self.config.panel_shown() {
                    self.sessions.ensure_loaded()
                } else {
                    Task::none()
                };
                // What had the keyboard may be gone; the composer below keeps it.
                if !self.config.show_sidebar && !self.broadcast.open {
                    self.keyboard_to_terminal();
                }
                return Task::batch([load, self.restore_files(), self.update_focus()]);
            }
            Message::SlideFrame => {}
            Message::SystemUsage(report) => self.system = report,
            Message::DirectoriesCheck => {
                self.directories_due = false;
                return self.check_directories();
            }
            Message::SshLaunch(attempt, launch, existing, secret) => {
                return self.ssh_secret(attempt, launch, existing, secret);
            }
            Message::KeyringCancel => self.cancel_waits(),
            Message::KeyringRetry => return self.keyring_retry(),
            Message::KeyringSkip => return self.keyring_skip(),
            Message::KeyringDismiss => return self.keyring_dismiss(),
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
                if let BackgroundLaunch::Sftp { attempt, .. } = &*launch {
                    self.end_wait(*attempt);
                }
                if !self.still_wanted(&launch) {
                    return Task::none();
                }
                let (session_id, target) = match &*launch {
                    BackgroundLaunch::Tunnels {
                        session_id, target, ..
                    }
                    | BackgroundLaunch::Sftp {
                        session_id, target, ..
                    } => (session_id, target),
                };
                let text = match secret {
                    Ok(secret) if self.target_unchanged(session_id, target) => {
                        return self.launch_background(*launch, secret);
                    }
                    Ok(_) => fl!("keyring-session-changed"),
                    Err(error) => error.to_string(),
                };
                match *launch {
                    BackgroundLaunch::Sftp {
                        tab,
                        session_id,
                        name,
                        ..
                    } => self.keyring_failed(
                        text,
                        keyring::Failed::Sftp {
                            tab,
                            session_id,
                            name,
                        },
                    ),
                    BackgroundLaunch::Tunnels { session_id, .. } => {
                        return self.sessions.set_tunnel_status(
                            session_id,
                            Some(sessions::panel::TunnelStatus::Failed(
                                sessions::panel::TunnelError {
                                    summary: text,
                                    details: String::new(),
                                },
                            )),
                        );
                    }
                }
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
                        if !run.stopping {
                            self.sessions.sftp_failed(control, message);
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
                if let Some(control) = &run.sftp
                    && !run.stopping
                {
                    return self.sessions.sftp_connected(control);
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
                let mut wanted = None;
                for (pane, tabs) in self.pane_model.panes.iter_mut() {
                    let entities: Vec<_> = tabs.iter().collect();
                    for entity in entities {
                        if let Some(connection) = tabs.data_mut::<connections::Connection>(entity)
                            && connection.id == id
                        {
                            established(connection, self.ssh_broker.as_ref());
                            if tabs.data::<FilesWanted>(entity).is_some() {
                                tabs.data_remove::<FilesWanted>(entity);
                                wanted = Some((*pane, entity));
                            }
                        }
                    }
                }
                if let Some((pane, entity)) = wanted {
                    return self.open_files_of(pane, entity).unwrap_or_else(Task::none);
                }
            }
            Message::Sessions(msg) => {
                use sessions::sftp_view::SftpMessage;
                let files = match &msg {
                    sessions::panel::SessionsMessage::Sftp(message) => Some(message.inner()),
                    _ => None,
                };
                if matches!(msg, sessions::panel::SessionsMessage::InputFocus)
                    || matches!(files, Some(SftpMessage::InputFocus))
                {
                    self.sessions.blur_tree();
                    return self.update(Message::FieldFocus);
                }
                if matches!(files, Some(SftpMessage::ShowBroadcast)) {
                    return self.update_broadcast(broadcast::Message::Open);
                }
                let take_focus = files.is_some_and(SftpMessage::takes_focus);
                let hides_files = matches!(files, Some(SftpMessage::Hide | SftpMessage::Close));
                if take_focus {
                    self.sessions.blur_tree();
                }
                let reload = matches!(msg, sessions::panel::SessionsMessage::Reload);
                let loaded = matches!(msg, sessions::panel::SessionsMessage::Loaded(_));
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
                    tasks.push(self.leave_dialog());
                }
                if loaded {
                    tasks.push(self.refresh_production());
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
            Message::PasswordManager(msg) => return self.update_passwords(msg),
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
                if self.find || self.context_open() {
                    return Task::none();
                }
                if let Some(tab_model) = self.pane_model.active() {
                    let entity = entity_opt.unwrap_or_else(|| tab_model.active());
                    let connection = tab_model.data::<connections::Connection>(entity);
                    let production = connection.is_some_and(|c| self.on_production(c))
                        || tab_model
                            .data::<sessions::OpenedSession>(entity)
                            .is_some_and(|opened| self.sessions.is_production(&opened.0));
                    let pane = self.pane_model.focused();
                    if value.contains(['\n', '\r'])
                        && (production || self.config.paste_confirm)
                        && let Some(terminal) = self.terminal_id(pane, entity)
                    {
                        self.paste_prompt = Some(PastePrompt {
                            pane,
                            entity,
                            terminal,
                            name: tab_model
                                .data::<TabTitle>(entity)
                                .map(TabTitle::full)
                                .unwrap_or_default(),
                            address: connection.map(|c| c.target.display()),
                            production,
                            text: value,
                            keep_asking: true,
                            all: false,
                        });
                        self.pane_model.unfocus_all_terminals();
                        // Enter must be harmless: once the dialog gave the focus
                        // to its first control, it goes to the cancel button.
                        return cosmic::task::future(async {
                            connections::background::after(Duration::from_millis(80)).await;
                            Message::PasteFocus
                        });
                    }
                    if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                        let terminal = terminal.lock().unwrap();
                        terminal.paste(value);
                    }
                }
                return self.update_focus();
            }
            Message::PasteGo => {
                if let Some(prompt) = self.paste_prompt.take() {
                    if !prompt.keep_asking && !prompt.production {
                        config_set!(paste_confirm, false);
                    }
                    // Only to the very terminal that was asked about.
                    if self.terminal_id(prompt.pane, prompt.entity) == Some(prompt.terminal)
                        && let Some(terminal) = self
                            .pane_model
                            .panes
                            .get(prompt.pane)
                            .and_then(|tabs| tabs.data::<Mutex<Terminal>>(prompt.entity))
                    {
                        terminal.lock().unwrap().paste(prompt.text);
                    }
                }
                return self.leave_dialog();
            }
            Message::PasteFocus => {
                if self.paste_prompt.is_some() {
                    return widget::button::focus(PASTE_CANCEL_ID.clone());
                }
            }
            Message::PasteShowAll => {
                if let Some(prompt) = &mut self.paste_prompt {
                    prompt.all = true;
                }
            }
            Message::PasteCancel => {
                self.paste_prompt = None;
                return self.leave_dialog();
            }
            Message::PasteAsk(keep) => {
                if let Some(prompt) = &mut self.paste_prompt {
                    prompt.keep_asking = keep;
                }
            }
            Message::PasteConfirm(ask) => {
                config_set!(paste_confirm, ask);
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
            Message::ThemeColors(on) => {
                config_set!(theme_colors, Some(on));
                return self.update_config();
            }
            Message::SoftwareRendering(software) => {
                config_set!(software_rendering, software);
            }
            Message::UseBrightBold(use_bright_bold) => {
                if use_bright_bold != self.config.use_bright_bold {
                    config_set!(use_bright_bold, use_bright_bold);
                    return self.update_config();
                }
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
                // Hidden terminals do not announce their output.
                return Task::batch([self.check_directories(), self.update_title(None)]);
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
                if self.ask_close(pane, entity) {
                    return self.sync_files();
                }
                return self.close_tab(pane, entity);
            }
            Message::TabCloseConfirm => {
                if let Some(prompt) = self.close_prompt.take() {
                    self.keyboard_to_terminal();
                    return self.close_tab(prompt.pane, prompt.entity);
                }
            }
            Message::TabCloseCancel => {
                self.close_prompt = None;
                return self.leave_dialog();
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
            Message::TabPressed(pane, entity) => {
                self.pane_model.set_focus(pane);
                if let Some(tabs) = self.pane_model.panes.get_mut(pane) {
                    tabs.activate(entity);
                }
                self.keyboard_to_terminal();
                // Moving the focus would close the menu that is opening.
                return self.show_title(pane);
            }
            Message::TabDuplicate(entity) => return self.duplicate_tab(entity),
            Message::TabSftp(entity) => return self.open_tab_sftp(entity),
            Message::TabLogStart(entity) => return self.ask_log_file(entity),
            Message::TabLogPicked(pane, entity, result) => {
                self.dialog_opt = None;
                let log = match result {
                    DialogResult::Open(paths) => paths.into_iter().next(),
                    DialogResult::Cancel => None,
                }
                .map_or_else(Task::none, |path| self.start_log(pane, entity, path));
                return Task::batch([log, self.leave_dialog()]);
            }
            Message::TabLogToggle(entity) => {
                let on = self.tab_log(entity).is_some_and(|log| log.is_on());
                return self.update(if on {
                    Message::TabLogStop(entity)
                } else {
                    Message::TabLogStart(entity)
                });
            }
            Message::TabLogStop(entity) => {
                if let Some(log) = self.tab_log(entity) {
                    log.stop();
                }
            }
            Message::TabLogFolder(entity) => {
                if let Some(path) = self.tab_log(entity).and_then(|log| log.path()) {
                    return self.open_folder_of(&path);
                }
            }
            Message::TabLogEnded(pane, entity, id, path, result) => {
                if let Some(terminal) = self
                    .pane_model
                    .panes
                    .get(pane)
                    .and_then(|tabs| tabs.data::<Mutex<Terminal>>(entity))
                {
                    terminal.lock().unwrap().log.stop_if(id);
                }
                let failed = result.is_err();
                self.log_notice = Some(LogNotice {
                    id,
                    path,
                    error: result.err(),
                });
                // An error stays until it is seen.
                if !failed {
                    return cosmic::task::future(async move {
                        connections::background::after(Duration::from_secs(8)).await;
                        Message::LogNoticeExpired(id)
                    });
                }
            }
            Message::LogNoticeOpen => {
                if let Some(notice) = self.log_notice.take()
                    && notice.error.is_none()
                {
                    return self.open_folder_of(&notice.path);
                }
            }
            Message::LogNoticeExpired(id) => {
                self.log_notice.take_if(|notice| notice.id == id);
            }
            Message::TabRename(entity) => return self.ask_tab_name(entity),
            Message::TabRenameInput(text) => {
                if let Some(rename) = &mut self.tab_rename {
                    rename.text = text;
                }
            }
            Message::TabRenameSubmit => return self.rename_tab(),
            Message::TabRenameCancel => {
                self.tab_rename = None;
                return self.leave_dialog();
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
                    return self.sync_files();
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
                        // Leaving the shell does not cut the tab's transfers.
                        let transfers = self
                            .tab_id(pane, entity)
                            .map_or(0, |tab| self.sessions.tab_transfers(tab));
                        if keep == Some(true) || transfers > 0 {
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
                            tab_model.data_remove::<FullTitle>(entity);
                        }
                        self.name_tab(pane, entity);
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
                            }
                        }
                        self.name_tab(pane, entity);
                        return self.update_title(Some(pane));
                    }
                    TermEvent::MouseCursorDirty | TermEvent::Wakeup => {
                        let Some(tab_model) = self.pane_model.panes.get_mut(pane) else {
                            return Task::none();
                        };
                        let local = tab_model.data::<LocalTerminal>(entity).is_some();
                        let connecting = tab_model
                            .data::<connections::Connection>(entity)
                            .is_some_and(|c| {
                                c.client == connections::ssh::Client::Sftp
                                    && c.state == connections::State::Connecting
                            });
                        let mut prompt = false;
                        if let Some(terminal) = tab_model.data::<Mutex<Terminal>>(entity) {
                            let mut terminal = terminal.lock().unwrap();
                            terminal.needs_update = true;
                            if connecting {
                                // Before reading: output arriving later must
                                // be announced again, even with no redraw yet.
                                terminal.ack_wakeup();
                                prompt = terminal.cursor_line_starts_with("sftp> ");
                            }
                        }
                        // The prompt is the only sign `sftp` gives of being
                        // connected: it does not run `LocalCommand`.
                        if prompt
                            && let Some(connection) =
                                tab_model.data_mut::<connections::Connection>(entity)
                        {
                            // Only for show: any server text could look like it,
                            // so the password is not touched.
                            connection.established();
                        }
                        // Not at once: the prompt may still be on its way.
                        if local && !self.directories_due {
                            self.directories_due = true;
                            return cosmic::task::future(async {
                                connections::background::after(Duration::from_millis(200)).await;
                                Message::DirectoriesCheck
                            });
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
                let tab = self.update(Message::TabNew);
                return Task::batch([tab, self.restore_files()]);
            }
            Message::ToggleContextPage(page) => {
                let open = if page == ContextPage::About {
                    self.core.show_context()
                } else {
                    self.settings_open
                };
                if open && self.context_page == page {
                    return self.close_context();
                }
                return self.open_context(page);
            }
            Message::ContextPage(page) => return self.open_context(page),
            Message::ToggleSettings => {
                if self.settings_open {
                    return self.close_context();
                }
                return self.open_context(ContextPage::Settings(self.settings_page));
            }
            Message::Scrollback(index) => {
                if let Some(lines) = config::SCROLLBACK.get(index) {
                    config_set!(scrollback, *lines);
                }
            }
            Message::TunnelTimeout(index) => {
                if let Some(seconds) = config::TUNNEL_TIMEOUT.get(index) {
                    config_set!(tunnel_timeout, *seconds);
                }
            }
            Message::SftpParallel(index) => {
                if let Some(parallel) = config::SFTP_PARALLEL.get(index) {
                    config_set!(sftp_parallel, *parallel);
                    return self.apply_transfer_settings();
                }
            }
            Message::PickDownloadDir => {
                if self.dialog_opt.is_none() {
                    let (dialog, command) = Dialog::new(
                        DialogSettings::new().kind(DialogKind::OpenFolder),
                        |msg| Message::DialogMessage(Box::new(msg)),
                        Message::DownloadDirPicked,
                    );
                    self.dialog_opt = Some(dialog);
                    return command;
                }
            }
            Message::DownloadDirPicked(result) => {
                self.dialog_opt = None;
                if let DialogResult::Open(paths) = result
                    && let Some(path) = paths.into_iter().next()
                {
                    return self.update(Message::DownloadDir(Some(path)));
                }
            }
            Message::DownloadDir(dir) => {
                let dir = dir.map_or_else(String::new, |d| d.to_string_lossy().into_owned());
                config_set!(download_dir, dir);
                return self.apply_transfer_settings();
            }
            Message::RowActions(row, actions) => {
                // A focused row wins over the highlighted one.
                if row.is_some() || self.row_actions.is_none() {
                    self.row_actions = Some(actions);
                    self.row_focus = row;
                }
            }
            Message::RowAction(index) => {
                let action = self
                    .row_actions
                    .take()
                    .and_then(|mut actions| (index < actions.len()).then(|| actions.remove(index)));
                if let Some((_, message)) = action {
                    return self.update(message);
                }
            }
            Message::RowActionsClose => self.row_actions = None,
            Message::KeyboardNav(action) => {
                use cosmic::keyboard_nav::Action;
                return match action {
                    Action::FocusNext | Action::FocusPrevious => {
                        let step = access::TabStep::new(
                            self.terminal_ids.values().cloned().collect(),
                            action == Action::FocusPrevious,
                        );
                        iced::runtime::task::effect(iced::runtime::Action::widget(step))
                    }
                    Action::Escape => self.on_escape(),
                    Action::Search => self.on_search(),
                    Action::Fullscreen => self.core.toggle_maximize(None),
                };
            }
            Message::FocusPanel => return self.focus_panel(),
            Message::AskRestore(what) => self.restore_prompt = Some(what),
            Message::RestoreCancel => {
                self.restore_prompt = None;
                return self.settings_scroll_to(self.settings_scroll);
            }
            Message::RestoreConfirm => match self.restore_prompt.take() {
                Some(settings::Restore::Preferences) => return self.restore_preferences(),
                Some(settings::Restore::Shortcuts) => {
                    self.shortcuts_config.custom.0.clear();
                    self.save_shortcuts_custom();
                }
                None => {}
            },
            Message::UpdateDefaultProfile((default, profile_id)) => {
                config_set!(default_profile, default.then_some(profile_id));
            }
            Message::WindowClose => return self.update(Message::AskExit(false)),
            Message::AskExit(reopen) => {
                if self.leaving_interrupts() {
                    self.pane_model.unfocus_all_terminals();
                    self.exit_prompt = Some(reopen);
                } else if let Some(window_id) = self.core.main_window_id() {
                    // Those of tabs just closed may still be stopping.
                    self.sessions.abort_transfers();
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
                return self.leave_dialog();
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
                if !self.config.panel_shown() {
                    return self.update(Message::ToggleSessions);
                }
            }
            Message::WindowNew => match env::current_exe() {
                Ok(exe) => {
                    let mut command = process::Command::new(&exe);
                    renderer::forget(&mut command);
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
                if !self.context_open() && !self.panel_focus && !self.modal_open() {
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
    fn open_session(&mut self, launch: sessions::LaunchSpec) -> Task<Message> {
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
                terminal.lock().unwrap().tab_title_override = Some(launch.name.clone());
            }
        }
        if let Some(tab_model) = self.pane_model.active_mut() {
            let entity = tab_model.active();
            tab_model.data_set(entity, sessions::OpenedSession(launch.session_id));
            tab_model.data_set(entity, SessionName(launch.name));
            if let Some(name) = launch.tab_name {
                tab_model.data_set(entity, CustomTitle(name));
            }
            self.name_tab(pane, entity);
        }
        Task::batch([task, self.update_title(Some(pane))])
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
                ))
            }
            BackgroundLaunch::Sftp { .. } => None,
        };
        match connections::background::spawn(id, "ssh", &args, &env, events, readiness) {
            Ok(pid) => {
                if let (Some(broker), Some(token)) = (&self.ssh_broker, &hooks.token) {
                    broker.set_pid(token, Some(pid), connections::ssh::Client::Shell);
                }
                if let BackgroundLaunch::Sftp { name, tab, .. } = &launch {
                    if let Some(control) = &control {
                        // Only now is the previous connection let go.
                        if let Some(old) = self.sessions.sftp_control(*tab) {
                            self.stop_files(&old);
                        }
                        let production = self
                            .tab_connection(*tab)
                            .is_some_and(|connection| self.on_production(connection));
                        self.sessions.open_sftp(
                            *tab,
                            sessions::sftp_view::SftpView::new(
                                session_id.clone(),
                                name.clone(),
                                target.clone(),
                                control.clone(),
                            ),
                            production,
                        );
                        let front = self.sessions.is_front(*tab);
                        if front && !self.config.files_right {
                            self.broadcast.open = false;
                        }
                        // Too narrow to dock it on the right: it takes the
                        // side panel's Files view instead.
                        if front && self.config.files_right && !self.sftp_docked() {
                            self.sessions.set_view(sessions::panel::View::Files);
                            if !self.config.panel_shown()
                                && let Some(handler) = &self.config_handler
                                && let Err(error) = self
                                    .config
                                    .set_show_sessions(handler, true)
                                    .and_then(|_| self.config.set_show_sidebar(handler, true))
                            {
                                log::warn!("failed to show the side panel: {error}");
                            }
                        }
                    }
                    // No hook reports readiness: the control socket does.
                    let socket = control.clone().filter(|_| hooks.token.is_none());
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
                    if let Some(socket) = socket {
                        return cosmic::task::future(async move {
                            for _ in 0..600 {
                                if socket.exists() {
                                    break;
                                }
                                connections::background::after(Duration::from_millis(100)).await;
                            }
                            Message::ConnectionEvent(connections::broker::Event::Established(id))
                        });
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
                    let [min, .., max] = config::TUNNEL_TIMEOUT;
                    let deadline =
                        Duration::from_secs(u64::from(self.config.tunnel_timeout.clamp(min, max)))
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
            BackgroundLaunch::Sftp { attempt, tab, .. } => {
                self.sftp_attempts.get(tab) == Some(attempt)
            }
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

    /// Stops a session's tunnel group.
    fn stop_tunnels(&mut self, session_id: &str) {
        self.stop_background(|run| run.session_id == session_id && run.sftp.is_none());
    }

    /// Ends the file manager connection behind a control socket.
    fn stop_files(&mut self, control: &std::path::Path) {
        self.stop_background(|run| run.sftp.as_deref() == Some(control));
    }

    fn stop_background(&mut self, which: impl Fn(&BackgroundRun) -> bool) {
        for run in self.background.values_mut() {
            if which(run) && !run.stopping {
                run.stopping = true;
                connections::background::stop(run.pid);
            }
        }
    }

    /// Every open terminal, in pane and tab order.
    fn terminal_targets(&self) -> Vec<broadcast::Target> {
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
                    // `sftp` would take a shell command such as `rm` as its own.
                    if connection.client == connections::ssh::Client::Sftp {
                        continue;
                    }
                    targets.push(broadcast::Target {
                        id: connection.id,
                        // As the tab reads; a renamed one also says its server.
                        label: tabs.data::<TabTitle>(entity).map_or_else(
                            || connection.name.clone(),
                            |title| {
                                let shown = format!("{}{}", title.name, title.suffix());
                                if title.name == connection.name {
                                    shown
                                } else {
                                    format!("{} · {shown}", connection.name)
                                }
                            },
                        ),
                        details: details(connection.target.display()),
                        host: connection.target.host.clone(),
                        port: connection.target.port,
                        user: connection.target.user.clone(),
                        production: self.on_production(connection),
                        busy: false,
                        state: connection.state,
                    });
                } else if let Some(terminal) = tabs.data::<LocalTerminal>(entity) {
                    targets.push(broadcast::Target {
                        id: terminal.0,
                        // As the tab reads; its number may change with `cd`.
                        label: tabs.data::<TabTitle>(entity).map_or_else(
                            || fl!("composer-local-terminal"),
                            |title| format!("{}{}", title.name, title.suffix()),
                        ),
                        details: details(fl!("composer-local-terminal")),
                        host: String::new(),
                        port: None,
                        user: String::new(),
                        production: tabs
                            .data::<sessions::OpenedSession>(entity)
                            .is_some_and(|s| self.sessions.is_production(&s.0)),
                        busy: tabs
                            .data::<Mutex<Terminal>>(entity)
                            .is_some_and(|t| t.lock().unwrap().program_running()),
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
        if let Some(id) = self.broadcast.following()
            && self.active_terminal().is_some_and(|active| active != id)
            && let Some(target) = self.active_target()
        {
            self.broadcast.address(target);
        }
    }

    /// Shortcut and menu: show the destinations and the composer, or hide the
    /// composer. Hiding keeps the draft and the selection.
    fn toggle_broadcast(&mut self) -> Task<Message> {
        if self.broadcast.open {
            return self.update_broadcast(broadcast::Message::Hide);
        }
        self.broadcast.use_selection();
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
                let targets = self.terminal_targets();
                self.broadcast.toggle(id, &targets);
            }
            M::SelectOthers => {
                let targets = self.terminal_targets();
                self.broadcast.select_others(&targets);
            }
            M::Clear => self.broadcast.clear(),
            M::Locate(id) => {
                let found = self.pane_model.panes.iter().find_map(|(pane, tabs)| {
                    tabs.iter()
                        .find(|entity| self.terminal_id(*pane, *entity) == Some(id))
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
            M::Actions(row, actions) => return row_actions(row, actions, Message::Broadcast),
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
                        // Once the dialog gave the focus to its first control.
                        return cosmic::task::future(async {
                            connections::background::after(Duration::from_millis(80)).await;
                            Message::Broadcast(M::ReviewFocus)
                        });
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
            M::ReviewFocus => {
                if self.broadcast.reviewing() {
                    return widget::button::focus(broadcast::Broadcast::cancel_id());
                }
            }
            M::Remember(remember) => self.broadcast.set_remember(remember),
            M::AskAgain => self.broadcast.ask_again(),
            M::UseSelection => {
                self.broadcast.use_selection();
                // The terminals are marked in the side panel.
                let show = self.show_view(sessions::panel::View::Broadcast);
                return Task::batch([show, self.focus_composer()]);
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

    /// The connection of the focused terminal, while it is up.
    fn focused_connection(&self) -> Option<&connections::Connection> {
        let tabs = self.pane_model.active()?;
        tabs.data::<connections::Connection>(tabs.active())
            .filter(|connection| connection.state == connections::State::Connected)
    }

    fn focused_is_local(&self) -> bool {
        self.pane_model
            .active()
            .is_some_and(|tabs| tabs.data::<LocalTerminal>(tabs.active()).is_some())
    }

    /// Folder the shell of a tab is in.
    fn tab_folder(&self, tab: u64) -> Option<PathBuf> {
        let (pane, entity) = self.find_tab(tab)?;
        let tabs = self.pane_model.panes.get(pane)?;
        let terminal = tabs.data::<Mutex<Terminal>>(entity)?;
        terminal.lock().unwrap().working_directory()
    }

    /// Opens the files of the server the focused terminal is connected to, or
    /// of this computer; `None` if there are none or the tab has them already.
    fn open_focused_files(&mut self) -> Option<Task<Message>> {
        if self.sessions.raise_focused() {
            self.broadcast.open = false;
            return Some(self.sync_files());
        }
        if self.focused_is_local() {
            return self.open_local_files();
        }
        self.focused_connection()?;
        let pane = self.pane_model.focused();
        let entity = self.pane_model.active()?.active();
        self.open_files_of(pane, entity)
    }

    /// The side panel came back on Files, which a local terminal can fill.
    fn restore_files(&mut self) -> Task<Message> {
        if self.config.panel_shown()
            && self.sessions.current_view() == sessions::panel::View::Files
            && self.focused_is_local()
        {
            self.open_local_files().unwrap_or_else(Task::none)
        } else {
            Task::none()
        }
    }

    /// The side panel only explained how to open the files: it goes back to
    /// the sessions, also for the next start.
    fn leave_files_hint(&mut self) {
        if self.sessions.current_view() == sessions::panel::View::Files {
            let view = sessions::panel::View::Sessions;
            self.sessions.set_view(view);
            self.save_config("panel_view", |config, handler| {
                config.set_panel_view(handler, view.key().to_string())
            });
        }
    }

    /// Opens the files of this computer for the focused local terminal;
    /// `None` if it has them already.
    fn open_local_files(&mut self) -> Option<Task<Message>> {
        let entity = self.pane_model.active()?.active();
        let tab = self.tab_id(self.pane_model.focused(), entity)?;
        if self.sessions.files_open(tab) {
            return None;
        }
        let folder = self.tab_folder(tab);
        let list = self.sessions.open_local_files(tab, folder);
        self.leave_files_hint();
        let show = self.show_files(tab, sessions::sftp_view::FilesTab::Files);
        Some(Task::batch([list, self.sync_files(), show]))
    }

    /// Opens the file manager of a tab on the server it is connected to.
    fn open_files_of(
        &mut self,
        pane: pane_grid::Pane,
        entity: segmented_button::Entity,
    ) -> Option<Task<Message>> {
        let tab = self.tab_id(pane, entity)?;
        let tabs = self.pane_model.panes.get(pane)?;
        let connection = tabs.data::<connections::Connection>(entity)?;
        let session = self.sessions.files_to_open(tab, connection)?;
        let request = self.sessions.files_request(tab, &session)?;
        self.leave_files_hint();
        Some(self.handle_panel_request(request))
    }

    /// Shows the files of a session picked in the side panel. They belong to a
    /// tab connected to it: the focused one, another, or else a new one.
    fn browse_session(&mut self, session_id: String) -> Task<Message> {
        let focused = self.pane_model.focused();
        let mut found = None;
        for (pane, tabs) in self.pane_model.panes.iter() {
            for entity in tabs.iter() {
                let Some(connection) = tabs
                    .data::<connections::Connection>(entity)
                    .filter(|c| c.session_id == session_id && c.state.is_live())
                else {
                    continue;
                };
                let here = *pane == focused && entity == tabs.active();
                if here || found.is_none() {
                    let connecting = connection.state == connections::State::Connecting;
                    found = Some((*pane, entity, connecting));
                }
                if here {
                    break;
                }
            }
        }
        let Some((pane, entity, connecting)) = found else {
            let Some(mut launch) = self.sessions.launch_spec(&session_id) else {
                return Task::none();
            };
            launch.files = true;
            let opened = self.sessions.record_opened(session_id);
            return Task::batch([opened, self.open_session(launch)]);
        };
        let go = self.go_to_tab(pane, entity);
        if connecting {
            if let Some(tabs) = self.pane_model.panes.get_mut(pane) {
                tabs.data_set(entity, FilesWanted);
            }
            return go;
        }
        let show = match self.open_files_of(pane, entity) {
            Some(task) => task,
            None => match self.tab_id(pane, entity) {
                Some(tab) => self.show_files(tab, sessions::sftp_view::FilesTab::Files),
                None => Task::none(),
            },
        };
        Task::batch([go, show])
    }

    /// Goes to a tab and shows its file manager on one of its pages.
    fn show_files(&mut self, tab: u64, page: sessions::sftp_view::FilesTab) -> Task<Message> {
        // Its tab was closed: only the cleanup is left.
        let Some((pane, entity)) = self.find_tab(tab) else {
            return Task::none();
        };
        self.sessions.show_files_of(tab, page);
        let go = if self.sessions.is_front(tab) {
            Task::none()
        } else {
            self.go_to_tab(pane, entity)
        };
        if !self.config.files_right {
            self.broadcast.open = false;
        }
        if self.config.files_right && !self.sftp_docked() {
            return Task::batch([go, self.show_view(sessions::panel::View::Files)]);
        }
        go
    }

    /// Asks before closing a tab that is doing something, as the user may not
    /// have meant this one; `false` if there is nothing to interrupt.
    fn ask_close(&mut self, pane: pane_grid::Pane, entity: segmented_button::Entity) -> bool {
        let Some(tabs) = self.pane_model.panes.get(pane) else {
            return false;
        };
        let connected = tabs
            .data::<connections::Connection>(entity)
            .is_some_and(|connection| connection.state.is_live());
        let running = tabs.data::<LocalTerminal>(entity).is_some()
            && tabs
                .data::<Mutex<Terminal>>(entity)
                .is_some_and(|terminal| terminal.lock().unwrap().program_running());
        let transfers = self
            .tab_id(pane, entity)
            .map_or(0, |tab| self.sessions.tab_transfers(tab));
        if !connected && !running && transfers == 0 {
            return false;
        }
        self.close_prompt = Some(ClosePrompt {
            pane,
            entity,
            name: tabs
                .data::<TabTitle>(entity)
                .map(TabTitle::full)
                .unwrap_or_default(),
            connected,
            transfers,
        });
        self.pane_model.unfocus_all_terminals();
        true
    }

    /// Closing the window would interrupt something.
    fn leaving_interrupts(&self) -> bool {
        self.sessions.work_running() || self.work_in_tabs() != (0, 0)
    }

    /// Open SSH connections, and local terminals with a program running.
    fn work_in_tabs(&self) -> (usize, usize) {
        let (mut connections, mut programs) = (0, 0);
        for tabs in self.pane_model.panes.panes.values() {
            for entity in tabs.iter() {
                if let Some(connection) = tabs.data::<connections::Connection>(entity) {
                    connections += usize::from(connection.state.is_live());
                } else if let Some(terminal) = tabs.data::<Mutex<Terminal>>(entity) {
                    programs += usize::from(terminal.lock().unwrap().program_running());
                }
            }
        }
        (connections, programs)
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
        if self.config.panel_shown() {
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
    fn active_terminal(&self) -> Option<u64> {
        let entity = self.pane_model.active()?.active();
        self.terminal_id(self.pane_model.focused(), entity)
    }

    /// The same, if a command can be sent to it.
    fn active_target(&self) -> Option<broadcast::Target> {
        let id = self.active_terminal()?;
        self.terminal_targets().into_iter().find(|t| t.id == id)
    }

    /// The lists only take keys while they are on screen and nothing covers
    /// them.
    fn side_panel_reachable(&self) -> bool {
        self.config.panel_shown() && !self.context_open()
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
            M::Actions(row, actions) => return row_actions(row, actions, Message::Commands),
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
            tasks.push(self.leave_dialog());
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
            || (self.config.panel_shown()
                && self.sessions.current_view() == sessions::panel::View::History)
            || (self.broadcast.open && self.broadcast.tab() == broadcast::Tab::History)
            || (self.settings_open
                && self.context_page == ContextPage::Settings(settings::Page::Privacy))
    }

    fn update_history(&mut self, message: history::panel::Message) -> Task<Message> {
        use history::panel::{Message as M, Request};
        match message {
            M::Surface(action) => {
                return cosmic::task::message(cosmic::Action::Surface(
                    action.map(Message::History),
                ));
            }
            M::Actions(row, actions) => return row_actions(row, actions, Message::History),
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
            tasks.push(self.leave_dialog());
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
    /// The dialog on top, with a name that tells it from the one it replaces.
    fn current_dialog(&self) -> Option<(&'static str, Element<'_, Message>)> {
        if self.exit_prompt.is_some() {
            let mut body = Vec::with_capacity(4);
            let (connections, programs) = self.work_in_tabs();
            if connections > 0 {
                body.push(fl!("exit-connections-body", count = connections));
            }
            if programs > 0 {
                body.push(fl!("exit-programs-body", count = programs));
            }
            if self.sessions.tunnels_running() {
                body.push(fl!("exit-tunnels-body"));
            }
            let transfers = self.sessions.transfers_pending();
            if transfers > 0 {
                body.push(fl!("exit-transfers-body", count = transfers));
            }
            return Some((
                "exit",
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
            ));
        }
        if let Some(prompt) = &self.paste_prompt {
            let preview = paste_preview(&prompt.text, prompt.all);
            let mut place = widget::row::with_capacity(2)
                .push(widget::text::heading(prompt.name.clone()))
                .spacing(8)
                .align_y(Alignment::Center);
            if let Some(address) = &prompt.address {
                place = place.push(
                    widget::text::caption(address.clone())
                        .class(cosmic::theme::Text::Color(design::secondary_text())),
                );
            }
            let mut control = widget::column::with_capacity(4)
                .push(place)
                .push(
                    widget::container(widget::scrollable(
                        widget::text::monotext(preview.text)
                            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                            .width(Length::Fill),
                    ))
                    .max_height(260.0)
                    .padding([6, 10])
                    .width(Length::Fill)
                    .class(cosmic::theme::Container::Card),
                )
                .spacing(10);
            if preview.cut {
                control = control
                    .push(widget::text::body(fl!(
                        "paste-cut",
                        chars = prompt.text.chars().count()
                    )))
                    .push(
                        widget::button::standard(fl!("paste-show-all"))
                            .on_press(Message::PasteShowAll),
                    );
            }
            if prompt.production {
                control = control.push(
                    widget::text::body(fl!("paste-production"))
                        .class(cosmic::theme::Text::Color(design::warning_text())),
                );
            } else {
                control = control.push(access(
                    widget::checkbox(!prompt.keep_asking)
                        .label(fl!("paste-stop-asking"))
                        .on_toggle(|stop| Message::PasteAsk(!stop)),
                    Kind::Click,
                ));
            }
            return Some((
                "paste",
                widget::dialog()
                    .title(fl!("paste-title", count = preview.lines))
                    .control(control)
                    .secondary_action(
                        widget::button::standard(fl!("cancel"))
                            .on_press(Message::PasteCancel)
                            .id(PASTE_CANCEL_ID.clone()),
                    )
                    .primary_action(
                        // On production nothing goes unseen.
                        widget::button::suggested(fl!("paste")).on_press_maybe(
                            (!preview.cut || !prompt.production).then_some(Message::PasteGo),
                        ),
                    )
                    .into(),
            ));
        }
        if let Some(prompt) = &self.close_prompt {
            let mut body = vec![if prompt.connected {
                fl!("close-tab-connected", name = prompt.name.as_str())
            } else if prompt.transfers == 0 {
                fl!("close-tab-running", name = prompt.name.as_str())
            } else {
                prompt.name.clone()
            }];
            if prompt.transfers > 0 {
                body.push(fl!("close-tab-transfers", count = prompt.transfers));
            }
            return Some((
                "close-tab",
                widget::dialog()
                    .title(fl!("close-tab-title"))
                    .body(body.join("\n\n"))
                    .secondary_action(
                        widget::button::standard(fl!("cancel")).on_press(Message::TabCloseCancel),
                    )
                    .primary_action(
                        widget::button::destructive(fl!("close-tab"))
                            .on_press(Message::TabCloseConfirm),
                    )
                    .into(),
            ));
        }
        if let Some(prompt) = &self.reconnect_prompt {
            return Some((
                "reconnect",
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
            ));
        }
        if let Some(actions) = &self.row_actions {
            let mut list = widget::column::with_capacity(actions.len()).spacing(4);
            for (index, (label, _)) in actions.iter().enumerate() {
                list = list.push(
                    widget::button::custom(widget::text::body(label.clone()))
                        .on_press(Message::RowAction(index))
                        .padding([6, 12])
                        .width(Length::Fill)
                        .class(design::list_row(false)),
                );
            }
            return Some((
                "actions",
                widget::dialog()
                    .title(fl!("row-actions"))
                    .control(list)
                    .secondary_action(
                        widget::button::standard(fl!("cancel")).on_press(Message::RowActionsClose),
                    )
                    .into(),
            ));
        }
        if let Some(rename) = &self.tab_rename {
            return Some((
                "tab-rename",
                widget::dialog()
                    .title(fl!("rename-tab-title"))
                    .control(
                        widget::column::with_capacity(2)
                            .push(
                                widget::text_input(fl!("rename-tab-name"), &rename.text)
                                    .id(TAB_NAME_ID.clone())
                                    .on_input(Message::TabRenameInput)
                                    .on_submit(|_| Message::TabRenameSubmit),
                            )
                            .push(
                                widget::text::caption(fl!("rename-tab-hint"))
                                    .class(cosmic::theme::Text::Color(design::secondary_text())),
                            )
                            .spacing(8),
                    )
                    .secondary_action(
                        widget::button::standard(fl!("cancel")).on_press(Message::TabRenameCancel),
                    )
                    .primary_action(
                        widget::button::suggested(fl!("rename")).on_press(Message::TabRenameSubmit),
                    )
                    .into(),
            ));
        }
        if let Some(notice) = &self.keyring_notice {
            return Some(("keyring", self.keyring_dialog(notice)));
        }
        if let Some(dialog) = self.broadcast.dialog() {
            return Some(("broadcast", dialog.map(Message::Broadcast)));
        }
        if let Some(dialog) = self.commands.dialog() {
            return Some((self.commands.dialog_name(), dialog.map(Message::Commands)));
        }
        if let Some(dialog) = self.history.dialog() {
            return Some(("history", dialog.map(Message::History)));
        }
        if let Some(what) = self.restore_prompt {
            return Some(("restore", self.restore_dialog(what)));
        }
        let Some(conflict) = self.shortcut_conflict.as_ref() else {
            if self.settings_open {
                return Some(("settings", self.settings_dialog()));
            }
            return self
                .sessions
                .dialog(self.window_height)
                .map(|dialog| (self.sessions.dialog_name(), dialog.map(Message::Sessions)));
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

        Some((
            "shortcut",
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
        ))
    }

    /// Tab never leaves the terminal, so this is the way out of it and back.
    fn focus_panel(&mut self) -> Task<Message> {
        if self.modal_open() || self.context_open() {
            return Task::none();
        }
        if self.panel_focus {
            self.keyboard_to_terminal();
            return self.update_focus();
        }
        let show = if self.config.panel_shown() {
            Task::none()
        } else {
            self.update(Message::ToggleSessions)
        };
        let unfocus = self.update(Message::FieldFocus);
        show.chain(unfocus).chain(widget::button::focus(activity_id(
            self.sessions.current_view().icon(),
        )))
    }

    fn modal_open(&self) -> bool {
        self.prompt_open()
            || self.commands.is_busy()
            || self.sessions.is_busy()
            || self.settings_open
    }

    /// A question is shown, over the settings if they are open.
    fn prompt_open(&self) -> bool {
        self.exit_prompt.is_some()
            || self.close_prompt.is_some()
            || self.paste_prompt.is_some()
            || self.reconnect_prompt.is_some()
            || self.broadcast.reviewing()
            || self.history.asking()
            || self.keyring_notice.is_some()
            || self.shortcut_conflict.is_some()
            || self.restore_prompt.is_some()
            || self.row_actions.is_some()
            || self.tab_rename.is_some()
    }

    fn handle_panel_request(&mut self, request: sessions::panel::Request) -> Task<Message> {
        use sessions::panel::{Purpose, Request};
        match request {
            Request::Launch(launch) => self.open_session(launch),
            Request::OpenFolder(path) => self.open_folder_of(&path),
            Request::Browse(session_id) => self.browse_session(session_id),
            Request::SaveWorkspace(name) => {
                let mut ids = Vec::new();
                for (_, tabs) in self.pane_model.panes.iter() {
                    for entity in tabs.iter() {
                        // A workspace reopens sessions, not what was done in them.
                        if tabs
                            .data::<connections::Connection>(entity)
                            .is_some_and(|c| c.client == connections::ssh::Client::Sftp)
                        {
                            continue;
                        }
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
                        filename: {
                            let t = session_log::local_now();
                            format!(
                                "termora-backup-{}-{:02}-{:02}.json",
                                t.tm_year + 1900,
                                t.tm_mon + 1,
                                t.tm_mday
                            )
                        },
                    },
                    Purpose::ImportTermora | Purpose::ImportZash | Purpose::IdentityFile => {
                        DialogKind::OpenFile
                    }
                };
                let mut settings = DialogSettings::new().kind(kind);
                if let Some(folder) = self.sessions.start_folder(purpose) {
                    settings = settings.path(folder);
                }
                let (dialog, command) = Dialog::new(
                    settings,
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
                self.stop_tunnels(&session_id);
                Task::none()
            }
            Request::OpenSftp {
                tab,
                session_id,
                name,
                target,
                credential,
            } => {
                // The files belong to the tab: they stay on the server it is
                // connected to, even if the session leads elsewhere now.
                let same = self.tab_connection(tab).is_some_and(|connection| {
                    target.validated().is_ok_and(|t| t == connection.target)
                });
                if !same {
                    self.sessions.report_files(tab, fl!("sftp-session-moved"));
                    return self.sync_files();
                }
                let attempt = self.next_attempt();
                self.sftp_attempts.insert(tab, attempt);
                self.prepare_background(
                    BackgroundLaunch::Sftp {
                        attempt,
                        tab,
                        session_id,
                        name,
                        target,
                    },
                    credential,
                )
            }
            Request::ShowSftp(tab) => self.show_files(tab, sessions::sftp_view::FilesTab::Files),
            Request::TerminalFolder(tab) => {
                let folder = self.tab_folder(tab);
                self.sessions.go_to_folder(tab, folder)
            }
            Request::CloseSftp(control) => {
                self.stop_files(&control);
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
        if let BackgroundLaunch::Sftp {
            attempt, tab, name, ..
        } = &launch
        {
            self.wait_for_sftp(*tab, *attempt, name.clone());
        }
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
        let sessions::LaunchKind::Ssh { target, client, .. } = launch.kind else {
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
        // In the private directory of the broker's socket.
        let control = self
            .ssh_broker
            .as_ref()
            .filter(|_| client == connections::ssh::Client::Shell)
            .and_then(|broker| broker.socket_path().parent())
            .map(|dir| dir.join(format!("tab-{}-{id}.sock", process::id())));
        let hook = hooks.local_command.as_deref();
        let (program, args) = match (client, &control) {
            (connections::ssh::Client::Shell, Some(control)) => {
                ("ssh", target.shared_args(hook, control))
            }
            (connections::ssh::Client::Shell, None) => ("ssh", target.args(hook)),
            (connections::ssh::Client::Sftp, _) => ("sftp", target.sftp_args()),
        };
        let env = hooks.env;
        let options = tty::Options {
            shell: Some(host::shell(program.to_string(), args, &env)),
            // Where `get` saves and `put` looks for files.
            working_directory: (client == connections::ssh::Client::Sftp)
                .then(std::env::home_dir)
                .flatten(),
            // Keep ssh's last messages (e.g. why it failed) on screen.
            drain_on_exit: true,
            env,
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
                    .text(launch.name.clone())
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
            self.new_term_config(),
            options,
            &self.config,
            colors,
            None,
            Some(launch.name.clone()),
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
            broker.set_pid(token, terminal.shell_pid(), client);
        }
        let opened = sessions::OpenedSession(launch.session_id.clone());
        let production = launch.production || self.sessions.is_production(&launch.session_id);
        let mut connection = connections::Connection::new(
            id,
            launch.session_id,
            launch.name.clone(),
            target,
            client,
            token,
        );
        connection.control = control;
        if let Some(tab_model) = self.pane_model.panes.get_mut(pane) {
            connection.production = production
                || tab_model
                    .data::<connections::Connection>(entity)
                    .is_some_and(|old| old.production);
            if let Some(old) = tab_model.data::<Mutex<Terminal>>(entity) {
                terminal.log.take_over(&old.lock().unwrap().log);
            }
            tab_model.data_set::<Mutex<Terminal>>(entity, Mutex::new(terminal));
            tab_model.data_set::<connections::Connection>(entity, connection);
            tab_model.data_set(entity, opened);
            tab_model.data_set(entity, SessionName(launch.name));
            if let Some(name) = launch.tab_name {
                tab_model.data_set(entity, CustomTitle(name));
            }
            if created {
                // Its first connection's.
                tab_model.data_set(entity, TabId(id));
            }
            if launch.files {
                tab_model.data_set(entity, FilesWanted);
            }
            tab_model.activate(entity);
        }
        self.name_tab(pane, entity);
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
        let launch = self
            .sessions
            .launch_spec(&connection.session_id)
            .unwrap_or(sessions::LaunchSpec {
                session_id: connection.session_id,
                name: connection.name,
                tab_name: None,
                files: false,
                production: false,
                kind: sessions::LaunchKind::Ssh {
                    target: connection.target,
                    credential: false,
                    client: connection.client,
                },
            })
            .with_client(connection.client);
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

    /// A tab of the focused pane: the given one, or the active one.
    fn tab_in_focus(
        &self,
        entity: Option<segmented_button::Entity>,
    ) -> Option<(pane_grid::Pane, segmented_button::Entity)> {
        let tabs = self.pane_model.active()?;
        let entity = entity.unwrap_or_else(|| tabs.active());
        tabs.contains_item(entity)
            .then(|| (self.pane_model.focused(), entity))
    }

    /// Connects to the server of an SSH tab again. The session gives its
    /// settings and password only while it still leads to that server.
    fn connect_like(&mut self, connection: &connections::Connection) -> sessions::LaunchSpec {
        self.sessions
            .launch_spec(&connection.session_id)
            .filter(|spec| {
                matches!(
                    &spec.kind,
                    sessions::LaunchKind::Ssh { target, .. }
                        if target.validated().is_ok_and(|t| t == connection.target)
                )
            })
            .unwrap_or_else(|| sessions::LaunchSpec {
                session_id: connection.session_id.clone(),
                name: connection.name.clone(),
                tab_name: None,
                files: false,
                production: false,
                kind: sessions::LaunchKind::Ssh {
                    target: connection.target.clone(),
                    credential: false,
                    client: connection.client,
                },
            })
    }

    fn open_tab_sftp(&mut self, entity: Option<segmented_button::Entity>) -> Task<Message> {
        let Some(connection) = self.tab_in_focus(entity).and_then(|(pane, entity)| {
            let tabs = self.pane_model.panes.get(pane)?;
            tabs.data::<connections::Connection>(entity).cloned()
        }) else {
            return Task::none();
        };
        let mut launch = self
            .connect_like(&connection)
            .with_client(connections::ssh::Client::Sftp);
        launch.production = connection.production;
        self.open_session(launch)
    }

    /// Opens what a tab shows once more: the same connection, or a local
    /// shell in the directory the original is in.
    fn duplicate_tab(&mut self, entity: Option<segmented_button::Entity>) -> Task<Message> {
        let Some((pane, entity)) = self.tab_in_focus(entity) else {
            return Task::none();
        };
        let Some(tabs) = self.pane_model.panes.get(pane) else {
            return Task::none();
        };
        let tab_name = tabs.data::<CustomTitle>(entity).map(|t| t.0.clone());
        if let Some(connection) = tabs.data::<connections::Connection>(entity).cloned() {
            let mut launch = self
                .connect_like(&connection)
                .with_client(connection.client);
            launch.tab_name = tab_name;
            launch.production = connection.production;
            return self.open_session(launch);
        }
        let Some(terminal) = tabs.data::<Mutex<Terminal>>(entity) else {
            return Task::none();
        };
        let (profile, directory) = {
            let terminal = terminal.lock().unwrap();
            (terminal.profile_id_opt, terminal.working_directory())
        };
        let directory = directory.filter(|path| path.is_dir());
        let session = tabs
            .data::<sessions::OpenedSession>(entity)
            .and_then(|opened| self.sessions.session_spec(&opened.0));
        if let Some(mut launch) = session
            && let sessions::LaunchKind::Local {
                working_directory, ..
            } = &mut launch.kind
        {
            if directory.is_some() {
                *working_directory = directory;
            }
            launch.tab_name = tab_name;
            return self.open_session(launch);
        }
        let options = tty::Options {
            working_directory: directory,
            ..tty::Options::default()
        };
        // A startup command not consumed yet belongs to another terminal.
        let pending = self.startup_options.replace(options);
        let opened = self.next_connection_id;
        let task = self.create_and_focus_new_terminal(pane, profile, false);
        self.startup_options = pending;
        if let Some(name) = tab_name
            && self.next_connection_id > opened
            && let Some(tabs) = self.pane_model.panes.get_mut(pane)
        {
            let entity = tabs.active();
            tabs.data_set(entity, CustomTitle(name));
            self.name_tab(pane, entity);
        }
        Task::batch([task, self.update_title(Some(pane))])
    }

    /// A connection opened on production stays so; one whose session became
    /// production is from then on.
    fn on_production(&self, connection: &connections::Connection) -> bool {
        connection.production || self.sessions.is_production(&connection.session_id)
    }

    /// The sessions changed: a tab may be on production now.
    fn refresh_production(&mut self) -> Task<Message> {
        let tabs: Vec<_> = self
            .pane_model
            .panes
            .iter()
            .flat_map(|(pane, tabs)| tabs.iter().map(move |entity| (*pane, entity, tabs)))
            .filter_map(|(pane, entity, tabs)| {
                let connection = tabs.data::<connections::Connection>(entity)?;
                Some((pane, entity, self.on_production(connection)))
            })
            .collect();
        for (pane, entity, production) in tabs {
            if production {
                // From now on, even if the session is changed back.
                if let Some(connection) = self
                    .pane_model
                    .panes
                    .get_mut(pane)
                    .and_then(|tabs| tabs.data_mut::<connections::Connection>(entity))
                {
                    connection.production = true;
                }
                if let Some(tab) = self.tab_id(pane, entity) {
                    self.sessions.mark_production(tab);
                }
            }
            self.name_tab(pane, entity);
        }
        self.show_title(self.pane_model.focused())
    }

    /// Names a tab after what the user, its session or its shell calls it.
    /// Tabs with the same name, in any pane, get a number that stays theirs.
    fn name_tab(&mut self, pane: pane_grid::Pane, entity: segmented_button::Entity) {
        let Some(tabs) = self.pane_model.panes.get(pane) else {
            return;
        };
        if !tabs.contains_item(entity) {
            return;
        }
        let mut prefix = String::new();
        let mut path = false;
        let directory = shell_directory(tabs, entity);
        // Production stays identifiable as text; first, so that the tab
        // bar's clipping can never cut it.
        if tabs
            .data::<sessions::OpenedSession>(entity)
            .is_some_and(|opened| self.sessions.is_production(&opened.0))
            || tabs
                .data::<connections::Connection>(entity)
                .is_some_and(|connection| connection.production)
        {
            prefix = format!("{} · ", fl!("sessions-production-badge"));
        }
        let name = if let Some(custom) = tabs.data::<CustomTitle>(entity) {
            custom.0.clone()
        } else if let Some(session) = tabs.data::<SessionName>(entity) {
            if tabs
                .data::<connections::Connection>(entity)
                .is_some_and(|c| c.client == connections::ssh::Client::Sftp)
            {
                prefix.push_str("SFTP · ");
            }
            session.0.clone()
        } else {
            tabs.data::<Mutex<Terminal>>(entity)
                .and_then(|t| t.lock().unwrap().tab_title_override.clone())
                .or_else(|| {
                    let label = match &directory {
                        Some(directory) => directory_label(directory),
                        None => title_directory(&tabs.data::<FullTitle>(entity)?.0)?.to_string(),
                    };
                    path = true;
                    Some(label)
                })
                .or_else(|| tabs.data::<FullTitle>(entity).map(|title| title.0.clone()))
                .unwrap_or_else(|| fl!("new-terminal"))
        };
        let same = |title: &&TabTitle| title.prefix == prefix && title.name == name;
        // Shells come and go through directories: a number would jump around.
        let number = if path {
            0
        } else {
            match tabs.data::<TabTitle>(entity).filter(same) {
                Some(title) => title.number,
                None => {
                    let used: Vec<usize> = self
                        .pane_model
                        .panes
                        .iter()
                        .flat_map(|(p, tabs)| tabs.iter().map(move |e| (*p, tabs, e)))
                        .filter(|(p, _, e)| (*p, *e) != (pane, entity))
                        .filter_map(|(_, tabs, e)| tabs.data::<TabTitle>(e))
                        .filter(same)
                        .map(|title| title.number)
                        .collect();
                    (0..).find(|n| !used.contains(n)).unwrap_or_default()
                }
            }
        };
        let title = TabTitle {
            prefix,
            name,
            number,
            path,
        };
        if let Some(tabs) = self.pane_model.panes.get_mut(pane) {
            let text = title.text();
            if tabs.text(entity) != Some(text.as_str()) {
                tabs.text_set(entity, text);
            }
            tabs.data_set(entity, title);
            if let Some(directory) = directory {
                tabs.data_set(entity, ShellDirectory(directory));
            }
        }
    }

    /// Renames the tabs whose shells went to another directory, and takes
    /// their files there. Read from the system, so it works with any shell and
    /// prompt.
    fn check_directories(&mut self) -> Task<Message> {
        let mut moved = Vec::new();
        let mut tasks = Vec::new();
        for (pane, tabs) in self.pane_model.panes.iter() {
            for entity in tabs.iter() {
                let now = shell_directory(tabs, entity);
                // Not only if moved: a shell title may have renamed the tab.
                if let (Some(tab), Some(folder)) = (tabs.data::<TabId>(entity), &now) {
                    tasks.push(self.sessions.follow_terminal(tab.0, folder));
                }
                if now.is_some() && now.as_ref() != tabs.data(entity).map(|d: &ShellDirectory| &d.0)
                {
                    moved.push((*pane, entity));
                }
            }
        }
        if !moved.is_empty() {
            for (pane, entity) in moved {
                self.name_tab(pane, entity);
            }
            tasks.push(self.show_title(self.pane_model.focused()));
        }
        Task::batch(tasks)
    }

    /// The log slot of a tab of the focused pane.
    fn tab_log(
        &self,
        entity: Option<segmented_button::Entity>,
    ) -> Option<std::sync::Arc<session_log::LogSlot>> {
        let (pane, entity) = self.tab_in_focus(entity)?;
        let tabs = self.pane_model.panes.get(pane)?;
        let terminal = tabs.data::<Mutex<Terminal>>(entity)?;
        Some(terminal.lock().unwrap().log.clone())
    }

    fn ask_log_file(&mut self, entity: Option<segmented_button::Entity>) -> Task<Message> {
        if self.dialog_opt.is_some() || self.tab_log(entity).is_none_or(|log| log.is_on()) {
            return Task::none();
        }
        let Some((pane, entity)) = self.tab_in_focus(entity) else {
            return Task::none();
        };
        let Some(tabs) = self.pane_model.panes.get(pane) else {
            return Task::none();
        };
        let name = tabs.data::<TabTitle>(entity).map_or("", |t| &t.name);
        let host = tabs
            .data::<connections::Connection>(entity)
            .map_or("", |c| &c.target.host);
        let (mut dialog, command) = Dialog::new(
            DialogSettings::new().kind(DialogKind::SaveFile {
                filename: session_log::file_name(name, host),
            }),
            |msg| Message::DialogMessage(Box::new(msg)),
            move |result| Message::TabLogPicked(pane, entity, result),
        );
        let title = dialog.set_title(fl!("session-log-save"));
        self.dialog_opt = Some(dialog);
        Task::batch([command, title])
    }

    fn start_log(
        &mut self,
        pane: pane_grid::Pane,
        entity: segmented_button::Entity,
        path: PathBuf,
    ) -> Task<Message> {
        let id = self.next_attempt();
        // The tab may be gone since the dialog opened.
        let Some(terminal) = self
            .pane_model
            .panes
            .get(pane)
            .and_then(|tabs| tabs.data::<Mutex<Terminal>>(entity))
        else {
            return Task::none();
        };
        let outcome = {
            let terminal = terminal.lock().unwrap();
            let line = terminal.line_before_cursor();
            terminal.log.start(id, path.clone(), &line)
        };
        self.log_notice = None;
        cosmic::task::future(async move {
            let result = outcome
                .await
                .unwrap_or_else(|_| Err(fl!("session-log-failed")));
            Message::TabLogEnded(pane, entity, id, path, result)
        })
    }

    fn open_folder_of(&mut self, path: &std::path::Path) -> Task<Message> {
        if let Some(folder) = path.parent()
            && let Err(error) = open::that_detached(folder)
        {
            log::warn!("failed to open {folder:?}: {error}");
            self.sessions.report_error(error.to_string());
        }
        Task::none()
    }

    fn ask_tab_name(&mut self, entity: Option<segmented_button::Entity>) -> Task<Message> {
        let Some((pane, entity)) = self.tab_in_focus(entity) else {
            return Task::none();
        };
        let Some(tabs) = self.pane_model.panes.get(pane) else {
            return Task::none();
        };
        // Without the number that tells equal names apart.
        let text = tabs
            .data::<TabTitle>(entity)
            .map(|title| title.name.clone())
            .unwrap_or_default();
        self.tab_rename = Some(TabRename { pane, entity, text });
        self.pane_model.unfocus_all_terminals();
        Task::batch([
            widget::text_input::focus(TAB_NAME_ID.clone()),
            widget::text_input::select_all(TAB_NAME_ID.clone()),
        ])
    }

    fn rename_tab(&mut self) -> Task<Message> {
        let Some(TabRename { pane, entity, text }) = self.tab_rename.take() else {
            return Task::none();
        };
        // Pasted text may bring line breaks a tab cannot show.
        let name: String = text.chars().filter(|c| !c.is_control()).collect();
        let name = name.trim().to_string();
        if let Some(tabs) = self.pane_model.panes.get_mut(pane)
            && tabs.contains_item(entity)
        {
            if name.is_empty() {
                tabs.data_remove::<CustomTitle>(entity);
            } else {
                tabs.data_set(entity, CustomTitle(name));
            }
            self.name_tab(pane, entity);
        }
        Task::batch([self.leave_dialog(), self.update_title(Some(pane))])
    }

    /// Files dropped on `sftp` are sent, as its `put` would.
    fn drop_on_sftp(
        &self,
        pane: pane_grid::Pane,
        entity: segmented_button::Entity,
        paths: &[PathBuf],
    ) -> bool {
        let Some(tabs) = self.pane_model.panes.get(pane) else {
            return false;
        };
        let Some(connection) = tabs
            .data::<connections::Connection>(entity)
            .filter(|c| c.client == connections::ssh::Client::Sftp)
        else {
            return false;
        };
        if connection.state == connections::State::Connected
            && let Some(terminal) = tabs.data::<Mutex<Terminal>>(entity)
        {
            let terminal = terminal.lock().unwrap();
            for command in paths
                .iter()
                .filter_map(|p| connections::sftp::put_command(p))
            {
                terminal.input_scroll(command.into_bytes());
            }
        }
        true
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
        let tab = self.tab_id(pane, entity);
        self.forget_waits(entity, tab);
        if let Some(tab) = tab {
            self.sftp_attempts.remove(&tab);
            if let Some(control) = self.sessions.close_files(tab) {
                self.stop_files(&control);
            }
        }
        // It closed by itself while being asked about.
        let asked = self
            .close_prompt
            .take_if(|prompt| (prompt.pane, prompt.entity) == (pane, entity));
        if asked.is_some() {
            self.keyboard_to_terminal();
        }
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
        } else if !self.context_open() && !self.modal_open() {
            self.pane_model.update_terminal_focus();
        }
        Task::batch([history, self.update_title(None)])
    }

    /// A panel, the find bar or the drawer has the keyboard, not a terminal.
    fn field_has_keyboard(&self) -> bool {
        self.panel_focus || self.find || self.context_open()
    }

    fn list_has_keyboard(&self) -> bool {
        self.sessions_tree_focused() || self.commands_tree_focused() || self.history_focused()
    }

    /// Gives the keyboard back once a dialog closed: to the row whose actions
    /// opened it, otherwise to the terminal.
    fn leave_dialog(&mut self) -> Task<Message> {
        if let Some(row) = self.row_focus.take().filter(|_| self.config.panel_shown()) {
            return self
                .update(Message::FieldFocus)
                .chain(widget::button::focus(row));
        }
        self.keyboard_to_terminal();
        self.update_focus()
    }

    /// The focused pane's terminal gets the keyboard back: no field or list
    /// claims it any more.
    fn keyboard_to_terminal(&mut self) {
        self.panel_focus = false;
        self.row_focus = None;
        self.sessions.blur_tree();
        self.commands.blur_tree();
        self.history.blur();
        if !self.context_open() && !self.modal_open() {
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

    /// Whose system the status bar shows: this computer for a local terminal,
    /// the server for a connected SSH one. None while there is no server to
    /// ask, so local numbers never pass for its own.
    fn system_source(&self) -> Option<system::Source> {
        let tabs = self.pane_model.active()?;
        let Some(connection) = tabs.data::<connections::Connection>(tabs.active()) else {
            return Some(system::Source::Local);
        };
        let control = connection.control.as_ref()?;
        (connection.state == connections::State::Connected).then(|| {
            system::Source::Remote(
                connection.id,
                system::remote_args(&connection.target, control),
            )
        })
    }

    /// Distribution, processor, memory and disk of [`Self::system_source`].
    /// Usage is only icons and numbers when the bar has little room; what the bar
    /// says of the terminal comes first.
    fn system_status(&self, color: Color) -> Option<Element<'_, Message>> {
        let source = self.system_source()?;
        let (connection, report) = &self.system;
        // The state of a connection takes more room.
        let room = if connection.is_some() { 800.0 } else { 640.0 };
        // Still the report of the tab shown before.
        if self.window_width < room
            || *connection != source.connection()
            || *report == system::Report::default()
        {
            return None;
        }
        let compact = self.window_width < 1100.0
            || self.log_notice.is_some()
            || !self.keyring_waits.is_empty()
            || self.sessions.transfers_pending() > 0;
        let item = |icon: &'static str, label: String| {
            widget::row::with_capacity(2)
                .push(
                    icon_cache_get(icon, 14).class(cosmic::theme::Svg::Custom(std::rc::Rc::new(
                        move |_| cosmic::iced::widget::svg::Style { color: Some(color) },
                    ))),
                )
                .push(
                    widget::text::caption(label)
                        .class(cosmic::theme::Text::Color(color))
                        .wrapping(cosmic::iced::widget::text::Wrapping::None),
                )
                .spacing(4)
                .align_y(Alignment::Center)
        };
        let cpu = report.cpu.map(|value| fl!("status-cpu", value = value));
        let memory = report
            .memory
            .map(|value| fl!("status-memory", value = value));
        let disk = report.disk.map(|value| fl!("status-disk", value = value));
        let mut tip = vec![
            self.pane_model
                .active()
                .and_then(|tabs| tabs.data::<connections::Connection>(tabs.active()))
                .map_or_else(|| fl!("status-this-computer"), |c| c.name.clone()),
        ];
        tip.extend(report.distribution.clone());
        tip.extend([&cpu, &memory, &disk].into_iter().flatten().cloned());

        let mut row = widget::row::with_capacity(4)
            .spacing(12)
            .align_y(Alignment::Center);
        if let Some(name) = &report.distribution {
            row = row.push(item("system-computer-symbolic", name.clone()));
        }
        for (icon, label, value) in [
            ("system-cpu-symbolic", cpu, report.cpu),
            ("system-memory-symbolic", memory, report.memory),
            ("system-disk-symbolic", disk, report.disk),
        ] {
            if let Some((label, value)) = label.zip(value) {
                row = row.push(item(
                    icon,
                    if compact { format!("{value}%") } else { label },
                ));
            }
        }
        Some(
            widget::tooltip(
                widget::container(row).padding([0, 0, 0, 12]),
                widget::text::caption(tip.join("\n")),
                widget::tooltip::Position::Top,
            )
            .into(),
        )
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
                        crate::icon_cache::from_name(connection.state.icon_name())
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
                if self.on_production(connection) {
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
                    .push(muted(
                        match connection.client {
                            connections::ssh::Client::Shell => "SSH",
                            connections::ssh::Client::Sftp => "SFTP",
                        }
                        .into(),
                    ))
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
        if let Some(path) = self.tab_log(None).and_then(|log| log.path()) {
            let color: Color = c.destructive_text_color().into();
            row = row.push(widget::tooltip(
                widget::row::with_capacity(2)
                    .push(
                        crate::icon_cache::from_name("media-record-symbolic")
                            .size(12)
                            .icon()
                            .class(cosmic::theme::Svg::Custom(std::rc::Rc::new(move |_| {
                                cosmic::iced::widget::svg::Style { color: Some(color) }
                            }))),
                    )
                    .push(
                        widget::text::caption(fl!("session-log-on"))
                            .class(cosmic::theme::Text::Color(color)),
                    )
                    .spacing(4)
                    .align_y(Alignment::Center),
                widget::text::caption(path.display().to_string()),
                widget::tooltip::Position::Top,
            ));
        }
        // Takes what the rest leaves: with little room, the system gives way
        // and never the production warning of the broadcast.
        let mut row = widget::row::with_capacity(8)
            .push(
                widget::container(row.push(self.system_status(secondary)))
                    .width(Length::Fill)
                    .clip(true),
            )
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(notice) = &self.log_notice {
            let file = notice
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (label, tip) = match &notice.error {
                None => (
                    muted(fl!("session-log-saved", file = file)),
                    fl!(
                        "session-log-saved-tooltip",
                        path = notice.path.display().to_string()
                    ),
                ),
                Some(error) => (
                    widget::text::caption(fl!("session-log-failed")).class(
                        cosmic::theme::Text::Color(c.destructive_text_color().into()),
                    ),
                    format!("{}\n{error}", notice.path.display()),
                ),
            };
            row = row.push(widget::tooltip(
                widget::button::custom(label.wrapping(cosmic::iced::widget::text::Wrapping::None))
                    .on_press(Message::LogNoticeOpen)
                    .class(cosmic::theme::Button::Text)
                    .padding([0, 4]),
                widget::text::caption(tip),
                widget::tooltip::Position::Top,
            ));
        }
        if !self.keyring_waits.is_empty() {
            row = row
                .push(muted_status_icon("dialog-password-symbolic"))
                .push(widget::text::caption_heading(format!(
                    "{} {}",
                    fl!("keyring-waiting"),
                    self.keyring_waits
                        .iter()
                        .map(|w| w.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )))
                .push(
                    widget::button::custom(widget::text::caption(fl!("cancel")))
                        .on_press(Message::KeyringCancel)
                        .class(cosmic::theme::Button::Text)
                        .padding([0, 4]),
                );
        }
        let pending = self.sessions.transfers_pending();
        if pending > 0 {
            let mut servers: Vec<&str> = Vec::new();
            for (_, name) in self.sessions.busy_files() {
                if !servers.contains(&name) {
                    servers.push(name);
                }
            }
            // Opens the file browser wherever it fits (right or side panel).
            row = row.push(
                widget::button::custom(
                    widget::row::with_capacity(2)
                        .push(muted_status_icon("folder-download-symbolic"))
                        .push(muted(fl!(
                            "status-transfers",
                            count = pending,
                            server = servers.join(", ")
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
                        .is_some_and(|c| self.broadcast.is_selected(c.id) && self.on_production(c))
                })
            });
            let color: Color = if production {
                c.warning_text_color().into()
            } else {
                c.text_button.on.into()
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
                            crate::icon_cache::from_name(sessions::panel::View::Broadcast.icon())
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
            .push(crate::icon_cache::from_name(icon).size(16))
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
                widget::button::icon(crate::icon_cache::from_name("window-close-symbolic"))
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

fn tab_state(
    tabs: &segmented_button::SingleSelectModel,
    entity: segmented_button::Entity,
) -> menu::TabState {
    menu::TabState {
        shared: false,
        ssh: tabs.data::<connections::Connection>(entity).is_some(),
        logging: tabs
            .data::<Mutex<Terminal>>(entity)
            .is_some_and(|terminal| terminal.lock().unwrap().log.is_on()),
    }
}

/// The shell's own title of a tab, before compacting.
struct FullTitle(String);

/// Where the shell of a tab was when the tab got its name.
struct ShellDirectory(PathBuf);

/// The directory a local shell is in, if the system tells: in a sandbox the
/// shell runs outside, where it cannot be seen.
fn shell_directory(
    tabs: &segmented_button::SingleSelectModel,
    entity: segmented_button::Entity,
) -> Option<PathBuf> {
    if host::flatpak_id().is_some() {
        return None;
    }
    tabs.data::<LocalTerminal>(entity)?;
    let terminal = tabs.data::<Mutex<Terminal>>(entity)?;
    terminal.lock().unwrap().working_directory()
}

/// A directory as tabs show it: whole, or from `~` inside the home.
fn directory_label(path: &std::path::Path) -> String {
    let label =
        match env::home_dir().and_then(|home| Some(path.strip_prefix(home).ok()?.to_owned())) {
            Some(inside) if !inside.as_os_str().is_empty() => format!("~/{}", inside.display()),
            _ => path.display().to_string(),
        };
    label.replace(char::is_control, "\u{fffd}")
}

/// The directory in a shell title such as `user@host:/some/dir`.
fn title_directory(title: &str) -> Option<&str> {
    let (_, path) = title.rsplit_once(':')?;
    (path.starts_with('/') || path.starts_with('~')).then_some(path)
}

/// What a tab shows. Equal names are told apart: `web`, `web(1)`, `web(2)`.
struct TabTitle {
    prefix: String,
    name: String,
    number: usize,
    /// The name is a directory: its end says the most.
    path: bool,
}

impl TabTitle {
    fn suffix(&self) -> String {
        match self.number {
            0 => String::new(),
            n => format!("({n})"),
        }
    }

    fn full(&self) -> String {
        format!("{}{}{}", self.prefix, self.name, self.suffix())
    }

    /// Short enough for a tab, whose end is clipped: the name gives way, not
    /// the number.
    fn text(&self) -> String {
        let suffix = self.suffix();
        let room = TAB_CHARS
            .saturating_sub(self.prefix.chars().count() + suffix.len())
            .max(6);
        let short = if self.path {
            design::truncate_path(&self.name, room)
        } else {
            design::truncate_middle(&self.name, room)
        };
        match short {
            Some(name) => format!("{}{name}{suffix}", self.prefix),
            None => self.full(),
        }
    }
}

/// OpenSSH got through; the secret is not needed any more.
fn established(
    connection: &mut connections::Connection,
    broker: Option<&connections::broker::Broker>,
) {
    connection.established();
    if let (Some(broker), Some(token)) = (broker, &connection.token) {
        broker.clear_secret(token);
    }
}

fn muted_status_icon<'a>(name: &'static str) -> Element<'a, Message> {
    crate::icon_cache::from_name(name)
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
        // Tab is handled here, see [`access::TabStep`].
        core.set_keyboard_nav(false);
        core.window.content_container = false;
        core.window.header_title = identity::APP_NAME.to_string();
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
        let sessions_load = if flags.config.panel_shown() {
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
        app_themes.extend(design::palettes().map(|p| p.name.to_string()));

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
            // Bundled: the system may not have it installed, or have an older one.
            .icon(widget::icon::from_svg_bytes(include_bytes!(
                "../res/icons/hicolor/256x256/apps/io.github.leoberbert.Termora.svg"
            )))
            .version(env!("CARGO_PKG_VERSION"))
            .author("Leonardo Berbert")
            .comments(fl!("app-description"))
            .license("GPL-3.0-only")
            .license_url("https://github.com/leoberbert/termora/blob/main/LICENSE")
            .copyright(format!(
                "© 2026 Leonardo Berbert\n{} · © System76",
                fl!("about-upstream")
            ))
            .links([
                (fl!("repository"), "https://github.com/leoberbert/termora"),
                (
                    fl!("support"),
                    "https://github.com/leoberbert/termora/issues",
                ),
                (
                    fl!("about-changes"),
                    "https://github.com/leoberbert/termora/blob/main/CHANGELOG.md",
                ),
                (fl!("about-author"), "https://github.com/leoberbert"),
            ]);

        let key_binds = key_binds(&flags.shortcuts_config);
        let sidebar_slide = slide::animation(flags.config.show_sidebar);
        let panel_slide = slide::animation(flags.config.panel_shown());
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
            context_page: ContextPage::Settings(settings::Page::default()),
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
            shortcut_capture: None,
            shortcut_conflict: None,
            shortcut_search_id: widget::Id::unique(),
            shortcut_search_regex: None,
            shortcut_search_value: String::new(),
            modifiers: Modifiers::empty(),
            #[cfg(feature = "password_manager")]
            password_mgr: Default::default(),
            sessions,
            panel_drag: None,
            sidebar_slide,
            panel_slide,
            system: Default::default(),
            exit_prompt: None,
            close_prompt: None,
            paste_prompt: None,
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
            sftp_attempts: HashMap::new(),
            reconnect_prompt: None,
            settings_open: false,
            settings_page: settings::Page::default(),
            can_blur: flags.can_blur,
            settings_scroll_id: widget::Id::unique(),
            settings_scroll: 0.0,
            restore_prompt: None,
            tab_rename: None,
            log_notice: None,
            directories_due: false,
            launch_directory: env::current_dir().ok(),
            row_actions: None,
            row_focus: None,
            keyring_waits: Vec::new(),
            keyring_notice: None,
            shortcut_error: None,
        };
        // No file manager is open yet, so there is nothing to start.
        let _ = app.apply_transfer_settings();

        app.set_curr_font_weights_and_stretches();
        let command = Task::batch([app.update_config(), app.update_title(None), sessions_load]);

        (app, command)
    }

    /// The window's close button: running tunnel groups would end with it.
    fn on_app_exit(&mut self) -> Option<Message> {
        self.leaving_interrupts().then_some(Message::AskExit(false))
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        (self.core.main_window_id() == Some(id)).then_some(Message::Exit)
    }

    //TODO: currently the first escape unfocuses, and the second calls this function
    fn on_escape(&mut self) -> Task<Message> {
        // Escape comes from any window, and the file picker closes itself.
        if self.dialog_opt.is_some() {
            return Task::none();
        }
        if self.exit_prompt.is_some() {
            return self.update(Message::ExitCancel);
        }
        if self.close_prompt.is_some() {
            return self.update(Message::TabCloseCancel);
        }
        if self.paste_prompt.is_some() {
            return self.update(Message::PasteCancel);
        }
        if self.row_actions.take().is_some() {
            return Task::none();
        }
        if self.tab_rename.is_some() {
            return self.update(Message::TabRenameCancel);
        }
        if self.reconnect_prompt.is_some() {
            return self.update(Message::ReconnectCancel);
        }
        if self.keyring_notice.is_some() {
            return self.keyring_dismiss();
        }
        if self.broadcast.reviewing() {
            return self.update_broadcast(broadcast::Message::CancelReview);
        }
        if self.history.cancel() {
            return self.leave_dialog();
        }
        if self.shortcut_conflict.take().is_some() || self.restore_prompt.take().is_some() {
            return self.settings_scroll_to(self.settings_scroll);
        }
        if self.settings_open {
            if self.shortcut_capture.take().is_some() {
                self.shortcut_error = None;
                return Task::none();
            }
            return match self.settings_parent() {
                Some(page) => self.open_context(page),
                None => self.close_context(),
            };
        }
        if self.commands.cancel_pending() {
            if !self.commands.is_busy() {
                return self.leave_dialog();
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
            return self.leave_dialog();
        }
        if self.core.show_context() {
            return self.close_context();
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
        if self.context_open() {
            Task::none()
        } else {
            self.update_focus()
        }
    }

    /// Handle application events here.
    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        let task = self.update_message(message);
        self.sync_connection_icons();
        self.sync_broadcast();
        if !self.commands.started()
            && self.config.panel_shown()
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

    /// Only "about"; every other page is in the settings dialog.
    fn context_drawer(&self) -> ContextDrawer<'_, Message> {
        context_drawer(
            about(&self.about, |s| Message::LaunchUrl(s.to_string())),
            Message::ToggleContextPage(ContextPage::About),
        )
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        let (name, dialog) = self.current_dialog()?;
        let first = matches!(name, "session-editor" | "session-export")
            .then(|| self.sessions.first_field());
        Some(access::dialog(dialog, name, first).into())
    }

    fn header_start(&self) -> Vec<Element<'_, Self::Message>> {
        let shown = self.config.show_sidebar;
        vec![
            named(
                widget::button::custom(icon_cache_get(
                    if shown {
                        "sidebar-shown-symbolic"
                    } else {
                        "sidebar-hidden-symbolic"
                    },
                    16,
                ))
                .on_press(Message::ToggleSidebar)
                .padding(8)
                .class(style::Button::Icon),
                if shown {
                    fl!("hide-sidebar")
                } else {
                    fl!("show-sidebar")
                },
            ),
            menu_bar(
                &self.core,
                &self.config,
                &self.key_binds,
                self.broadcast.open,
            ),
        ]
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
        // Panes meet each other and the bars around them in straight lines.
        let pane_corner_radius = iced::border::Radius::from(0.0);
        let left = if self.config.panel_shown() {
            f32::from(self.config.panel_width) + design::RESIZE_HANDLE_WIDTH
        } else {
            0.0
        };
        let right = if self.sftp_docked() {
            self.sftp_width() + design::RESIZE_HANDLE_WIDTH
        } else {
            0.0
        };
        let pane_widths = self.pane_model.panes.layout().pane_regions(
            0.0,
            0.0,
            iced::Size::new(
                (self.window_width - self.activity_bar_width() - left - right).max(0.0),
                self.central_height(),
            ),
        );
        let pane_grid = PaneGrid::new(&self.pane_model.panes, |pane, tab_model, _is_maximized| {
            let mut tab_column = widget::column::with_capacity(1);

            let tabs = tab_model.iter().count();
            if tabs > 1 {
                // Tabs share the width equally; capping the bar keeps a few
                // tabs at a readable size, left-aligned, instead of
                // stretching across wide windows. Many tabs overflow into
                // the bar's scroll arrows.
                let overflows = tabs as f32 * f32::from(TAB_MIN_WIDTH + TAB_GAP)
                    > pane_widths.get(&pane).map_or(0.0, |r| r.width - 12.0);
                let bar_width = tabs as f32 * f32::from(TAB_MAX_WIDTH + TAB_GAP);
                tab_column = tab_column.push(
                    widget::container(
                        widget::container(
                            widget::tab_bar::horizontal(tab_model)
                                .enable_tab_drag(String::from("x-termora/tab"))
                                .on_reorder(move |event| Message::ReorderTab(pane, event))
                                .tab_drag_threshold(25.)
                                .style(cosmic::theme::SegmentedButton::Custom(Box::new(
                                    design::tab_bar_style,
                                )))
                                .button_height(design::TAB_HEIGHT)
                                .spacing(TAB_GAP)
                                .button_spacing(space_xxs)
                                .minimum_button_width(TAB_MIN_WIDTH)
                                // Inactive tabs give the close button's room
                                // to their title until hovered.
                                .show_close_icon_on_hover(true)
                                .maximum_button_width(TAB_MAX_WIDTH)
                                .on_activate(Message::TabActivate)
                                .context_menu(Some(menu::tab_menus(
                                    &self.key_binds,
                                    tab_model.iter().map(|entity| menu::TabState {
                                        shared: overflows,
                                        ..tab_state(tab_model, entity)
                                    }),
                                )))
                                .on_context(move |entity| Message::TabPressed(pane, entity))
                                .window_id_maybe(self.core.main_window_id())
                                .on_surface_action(Message::Surface)
                                .on_close(move |entity| Message::TabCloseIn(pane, entity)),
                        )
                        .width(Length::Fill)
                        .max_width(bar_width),
                    )
                    .padding([3, 6])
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
                    .disabled(self.context_open() || self.modal_open())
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
                let tab = menu::TabState {
                    shared: false,
                    ssh: tab_model.data::<connections::Connection>(entity).is_some(),
                    logging: terminal.lock().unwrap().log.is_on(),
                };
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
                        menu::context_menu(&self.config, &self.key_binds, entity, link, tab)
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
            let left = if self.config.panel_shown() {
                f32::from(self.config.panel_width) + design::RESIZE_HANDLE_WIDTH
            } else {
                0.0
            };
            let width = self.window_width - self.activity_bar_width() - left - 24.0;
            let view = if broadcast {
                let pending = self
                    .files_bottom_available()
                    .then(|| self.sessions.front_transfers());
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
                    broadcast::Tab::Compose => {
                        let targets = self.terminal_targets();
                        let active = self
                            .active_terminal()
                            .filter(|id| targets.iter().any(|t| t.id == *id));
                        self.broadcast
                            .composer(&targets, active, recording, width, height)
                            .map(Message::Broadcast)
                    }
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
        let mut content = widget::row::with_capacity(6);
        // All sampled at the same instant. The places stay in the row when
        // empty, so what comes after them keeps its state.
        let now = Instant::now();
        let progress = |slide: &Animation<bool>| slide.interpolate(0.0_f32, 1.0, now);
        // Width in view of what is sliding.
        let mut sliding = 0.0;
        let shown = progress(&self.sidebar_slide);
        if shown > 0.0 {
            let width = design::ACTIVITY_BAR_WIDTH;
            if shown < 1.0 {
                sliding += width * shown;
            }
            content = content.push(slide::panel(self.activity_bar(), width * (1.0 - shown)));
        } else {
            content = content.push(widget::Space::new());
        }
        let shown = progress(&self.panel_slide);
        if shown > 0.0 {
            // Keep room for the terminal in narrow windows.
            let max = (self.window_width - self.activity_bar_width() - 360.0)
                .max(f32::from(config::PANEL_WIDTH_MIN));
            let width = self
                .panel_drag
                .unwrap_or(f32::from(self.config.panel_width))
                .min(max);
            let panel = widget::row::with_capacity(2)
                .push(
                    widget::container(match self.sessions.current_view() {
                        sessions::panel::View::Broadcast => self
                            .broadcast
                            .sidebar(&self.terminal_targets(), width, self.core.main_window_id())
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
                                history::panel::Tab::Connections => self
                                    .sessions
                                    .connection_history(width)
                                    .map(Message::Sessions),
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
            let width = width + design::RESIZE_HANDLE_WIDTH;
            if shown < 1.0 {
                sliding += width * shown;
            }
            content = content.push(slide::panel(panel, width * (1.0 - shown)));
        } else {
            content = content.push(widget::Space::new());
        }
        // Always the same wrapper, so the widget tree (and the handle's
        // double-click state) is stable; it only listens while dragging.
        content = content.push(slide::beside(main, sliding));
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
                .push(
                    widget::container(widget::Space::new().width(Length::Fill).height(1))
                        .class(cosmic::theme::Container::custom(design::separator_style)),
                )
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

    /// libcosmic fills maximized windows with an opaque color, behind the
    /// transparent terminal. Every area here draws its own background.
    fn style(&self) -> Option<iced::theme::Style> {
        if self.config.opacity >= 100 || self.core.system_theme().transparent {
            return None;
        }
        let on = Color::from(cosmic::theme::active().cosmic().on_bg_color());
        Some(iced::theme::Style {
            background_color: Color::TRANSPARENT,
            icon_color: on,
            text_color: on,
        })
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

        let now = Instant::now();
        let sliding = self.sidebar_slide.is_animating(now) || self.panel_slide.is_animating(now);

        Subscription::batch([
            if sliding {
                // The same source of frames as libcosmic's own animations.
                #[cfg(feature = "wayland")]
                let frames = window::wayland_frames().map(|_| Message::SlideFrame);
                #[cfg(not(feature = "wayland"))]
                let frames = window::frames().map(|_| Message::SlideFrame);
                frames
            } else {
                Subscription::none()
            },
            cosmic::keyboard_nav::subscription().map(Message::KeyboardNav),
            event::listen_with(|event, status, window_id| {
                let message = match event {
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
                            return Some(Message::InWindow(
                                window_id,
                                Box::new(Message::FieldEscape),
                            ));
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
                    Event::Window(iced::window::Event::Opened { .. }) => {
                        Some(Message::WindowOpened)
                    }
                    Event::Window(iced::window::Event::CloseRequested) => {
                        Some(Message::CloseRequested)
                    }
                    _ => None,
                };
                message.map(|m| Message::InWindow(window_id, Box::new(m)))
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
            // Another tab is another source: the one before stops.
            match self.system_source() {
                Some(source) => {
                    Subscription::run_with(source, system::watch).map(Message::SystemUsage)
                }
                None => Subscription::none(),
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
    let tm = session_log::local_now();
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

/// Asks the application to show the actions of a panel row in a dialog.
fn row_actions<M: 'static>(
    row: Option<widget::Id>,
    actions: Vec<(String, M)>,
    to_app: impl Fn(M) -> Message,
) -> Task<Message> {
    let actions = actions
        .into_iter()
        .map(|(label, message)| (label, to_app(message)))
        .collect();
    cosmic::task::message(cosmic::Action::App(Message::RowActions(row, actions)))
}

/// An activity bar button, told apart by its icon. Fixed ids: one that moved
/// with the selection would stay with the button that had it first.
fn activity_id(icon: &'static str) -> widget::Id {
    widget::Id::new(icon)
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

    #[cfg(feature = "wayland")]
    #[test]
    fn only_a_niri_session_draws_the_window_border() {
        use super::is_niri;
        assert!(is_niri(Some("niri"), true));
        assert!(is_niri(Some("Niri:GNOME"), false));
        assert!(is_niri(None, true));
        // Left over from an earlier niri session.
        assert!(!is_niri(Some("KDE"), true));
        assert!(!is_niri(None, false));
    }

    #[test]
    fn pasted_text_is_shown_as_it_is() {
        use super::paste_preview;
        let shown = paste_preview("a\r\nb\rc\n", false);
        assert_eq!((shown.lines, shown.text.as_str()), (3, "a\nb\nc\n"));
        assert!(!shown.cut);
        assert_eq!(
            paste_preview("a\x1b[2Jb\t|\n", false).text,
            "a\\u{1b}[2Jb    |\n"
        );
    }

    #[test]
    fn a_paste_tells_what_it_leaves_out_and_can_show_it() {
        use super::paste_preview;
        // One line too many, and a command far to the right.
        for text in ["x\n".repeat(201), format!("{}; rm x\n", "a".repeat(20_000))] {
            assert!(paste_preview(&text, false).cut);
            let whole = paste_preview(&text, true);
            assert!(!whole.cut && whole.text == text);
        }
        assert!(!paste_preview(&"x\n".repeat(200), false).cut);
        assert!(!paste_preview(&format!("{}\n", "a".repeat(600)), false).cut);
    }

    #[test]
    fn tab_numbers_survive_long_names() {
        let title = |prefix: &str, name: &str, number| super::TabTitle {
            prefix: prefix.into(),
            name: name.into(),
            number,
            path: false,
        };
        assert_eq!(title("", "zeus-oci", 0).text(), "zeus-oci");
        assert_eq!(title("", "zeus-oci", 2).text(), "zeus-oci(2)");
        let long = title("PROD · SFTP · ", "kubernetes-master-01", 12);
        assert!(long.text().starts_with("PROD · SFTP · kube"));
        assert!(long.text().ends_with("(12)"));
        assert!(long.text().chars().count() <= super::TAB_CHARS);
        assert_eq!(long.full(), "PROD · SFTP · kubernetes-master-01(12)");
    }

    #[test]
    fn directories_read_whole_or_from_home() {
        use super::{directory_label, title_directory};
        let home = std::env::home_dir().unwrap();
        assert_eq!(directory_label(&home), home.display().to_string());
        assert_eq!(directory_label(&home.join("a/b")), "~/a/b");
        assert_eq!(directory_label("/etc".as_ref()), "/etc");
        assert_eq!(directory_label("/a\nb".as_ref()), "/a\u{fffd}b");
        assert_eq!(title_directory("leo@athena:/tmp/x"), Some("/tmp/x"));
        assert_eq!(title_directory("leo@athena:~"), Some("~"));
        assert_eq!(title_directory("vim notes: draft"), None);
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
