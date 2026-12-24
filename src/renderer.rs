// SPDX-License-Identifier: GPL-3.0-only

//! Drawing without the graphics card.
//!
//! A graphics driver may drop the application's device, which iced does not
//! recover from: the window freezes and the next menu or tooltip panics. The
//! software renderer never opens the device. iced only takes the choice from
//! the environment, once, when the first window is created.

use std::{
    collections::HashMap,
    env,
    path::Path,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

const BACKEND: &str = "ICED_BACKEND";

/// This process set [`BACKEND`]; it was not in the user's environment.
static SET: AtomicBool = AtomicBool::new(false);

/// The user's choice, or else on for the NVIDIA driver on Wayland: the only
/// combination the failure was seen on.
pub fn software(choice: Option<bool>) -> bool {
    static AFFECTED: LazyLock<bool> = LazyLock::new(|| {
        env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty())
            && Path::new("/sys/module/nvidia").exists()
    });
    choice.unwrap_or_else(|| *AFFECTED)
}

/// Applies the preference. A backend chosen in the environment wins.
///
/// # Safety
///
/// Changes the environment: no other thread may be running.
pub unsafe fn select(software: bool) {
    if software && env::var_os(BACKEND).is_none() {
        unsafe { env::set_var(BACKEND, "tiny-skia") };
        SET.store(true, Ordering::Relaxed);
    }
}

/// Keeps the choice from the programs run in a terminal: an empty value is
/// iced's default, and a pty can only add variables.
pub fn hide(env: &mut HashMap<String, String>) {
    if SET.load(Ordering::Relaxed) {
        env.insert(BACKEND.to_string(), String::new());
    }
}

/// The same for another window of Termora, which reads its own preference.
pub fn forget(command: &mut std::process::Command) {
    if SET.load(Ordering::Relaxed) {
        command.env_remove(BACKEND);
    }
}
