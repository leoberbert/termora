// SPDX-License-Identifier: GPL-3.0-only

//! The icons of the interface, built in: the system's icon theme may lack them.

use cosmic::{Element, widget::icon};
use std::{collections::HashMap, sync::LazyLock};

macro_rules! bundled {
    ($($name:literal,)*) => {
        [$(($name, include_bytes!(concat!("../res/icons/", $name, ".svg")).as_slice()),)*]
    };
}

static ICONS: LazyLock<HashMap<&'static str, icon::Handle>> = LazyLock::new(|| {
    bundled![
        "applications-graphics-symbolic",
        "changes-prevent-symbolic",
        "checkbox-checked-symbolic",
        "checkbox-symbolic",
        "dialog-error-symbolic",
        "dialog-information-symbolic",
        "dialog-password-symbolic",
        "dialog-warning-symbolic",
        "document-new-symbolic",
        "document-open-recent-symbolic",
        "document-properties-symbolic",
        "document-revert-symbolic",
        "document-save-as-symbolic",
        "document-save-symbolic",
        "document-send-symbolic",
        "edit-clear-symbolic",
        "edit-copy-symbolic",
        "edit-delete-symbolic",
        "edit-find-symbolic",
        "edit-symbolic",
        "edit-undo-symbolic",
        "folder-download-symbolic",
        "folder-new-symbolic",
        "folder-open-symbolic",
        "folder-remote-symbolic",
        "folder-symbolic",
        "go-down-symbolic",
        "go-next-symbolic",
        "go-previous-symbolic",
        "go-up-symbolic",
        "input-keyboard-symbolic",
        "insert-link-symbolic",
        "list-add-symbolic",
        "mail-send-receive-symbolic",
        "mail-send-symbolic",
        "media-playback-start-symbolic",
        "media-playback-stop-symbolic",
        "media-record-symbolic",
        "network-disconnected-symbolic",
        "network-error-symbolic",
        "network-server-symbolic",
        "network-transmit-receive-symbolic",
        "network-transmit-symbolic",
        "network-wired-symbolic",
        "non-starred-symbolic",
        "pan-down-symbolic",
        "pan-end-symbolic",
        "preferences-other-symbolic",
        "preferences-system-symbolic",
        "process-stop-symbolic",
        "security-high-symbolic",
        "sidebar-hidden-symbolic",
        "sidebar-shown-symbolic",
        "starred-symbolic",
        "system-computer-symbolic",
        "system-cpu-symbolic",
        "system-disk-symbolic",
        "system-memory-symbolic",
        "text-x-generic-symbolic",
        "utilities-terminal-symbolic",
        "view-fullscreen-symbolic",
        "view-grid-symbolic",
        "view-more-symbolic",
        "view-refresh-symbolic",
        "view-restore-symbolic",
        "window-close-symbolic",
    ]
    .into_iter()
    .map(|(name, data)| (name, icon::from_svg_bytes(data).symbolic(true)))
    .collect()
});

/// Theme for the icons of libcosmic's own widgets, such as the window buttons,
/// when the system lacks the one they expect.
pub fn toolkit_theme() -> Option<&'static str> {
    let shared = std::env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let home = std::env::home_dir().map(|home| home.join(".local/share"));
    let installed = std::env::split_paths(&shared)
        .chain(home)
        .any(|dir| dir.join("icons/Cosmic/index.theme").is_file());
    (!installed).then_some("Adwaita")
}

/// An icon to draw or to put in a button.
pub struct Bundled {
    handle: icon::Handle,
    size: u16,
}

pub fn from_name(name: &str) -> Bundled {
    Bundled {
        handle: ICONS
            .get(name)
            .cloned()
            .unwrap_or_else(|| icon::from_name(name).handle()),
        size: 16,
    }
}

impl Bundled {
    pub fn size(self, size: u16) -> Self {
        Self { size, ..self }
    }

    pub fn icon(self) -> icon::Icon {
        icon::icon(self.handle).size(self.size)
    }
}

impl From<Bundled> for icon::Handle {
    fn from(icon: Bundled) -> Self {
        icon.handle
    }
}

impl<'a, Message: 'static> From<Bundled> for Element<'a, Message> {
    fn from(icon: Bundled) -> Self {
        icon.icon().into()
    }
}
