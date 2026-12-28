// SPDX-License-Identifier: GPL-3.0-only

//! Termora's interface themes, built on libcosmic's theme builder.
//!
//! A theme styles the interface (surfaces, text, accent, states, radii). Its
//! ANSI colors live in `terminal_theme`, which the user may replace.

use cosmic::cosmic_theme::{
    Component, Container, CornerRadii, Density, ThemeBuilder,
    palette::{Srgb, Srgba},
};
use std::sync::Arc;

use crate::ported_themes::PORTED;

/// Design tokens of one interface theme.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub name: &'static str,
    pub dark: bool,
    /// Window and terminal surroundings.
    pub background: u32,
    /// Sidebars, headers, menus.
    pub panel: u32,
    /// Inputs, cards, secondary surfaces.
    pub surface: u32,
    pub text: u32,
    /// Used sparingly: selection, focus, primary buttons.
    pub accent: u32,
    pub success: u32,
    pub warning: u32,
    pub error: u32,
}

pub const GRAPHITE: Palette = Palette {
    name: "Graphite",
    dark: true,
    background: 0x111318,
    panel: 0x171A21,
    surface: 0x1D2129,
    text: 0xDCE0E8,
    accent: 0x7295C4,
    success: 0x83B69E,
    warning: 0xC6A66B,
    error: 0xD79CA2,
};

pub const OBSIDIAN: Palette = Palette {
    name: "Obsidian",
    dark: true,
    background: 0x111111,
    panel: 0x171717,
    surface: 0x1F1F1F,
    text: 0xE0E0E0,
    accent: 0xA8A8A8,
    success: 0x8DAD97,
    warning: 0xC2A874,
    error: 0xCF9898,
};

pub const NORDIC: Palette = Palette {
    name: "Nordic",
    dark: true,
    background: 0x1E2330,
    panel: 0x252B38,
    surface: 0x2E3440,
    text: 0xECEFF4,
    accent: 0x88C0D0,
    success: 0xB3C9A0,
    warning: 0xDDBF81,
    error: 0xE4B7BC,
};

pub const CARBON: Palette = Palette {
    name: "Carbon",
    dark: true,
    background: 0x111314,
    panel: 0x181B1C,
    surface: 0x1F2324,
    text: 0xDCE3DF,
    accent: 0x6FAF8E,
    success: 0x7DB894,
    warning: 0xC9AC6E,
    error: 0xD79D9D,
};

pub const PAPER: Palette = Palette {
    name: "Paper",
    dark: false,
    background: 0xF4F5F7,
    panel: 0xEBEDF0,
    surface: 0xE1E4E9,
    text: 0x1F2329,
    accent: 0x3D6AA3,
    success: 0x276247,
    warning: 0x715216,
    error: 0x983443,
};

const PALETTES: [Palette; 5] = [GRAPHITE, OBSIDIAN, NORDIC, CARBON, PAPER];

/// Every theme: Termora's own, then the ported ones.
pub fn palettes() -> impl Iterator<Item = &'static Palette> {
    PALETTES
        .iter()
        .chain(PORTED.iter().map(|ported| &ported.palette))
}

fn rgb(hex: u32) -> Srgb {
    Srgb::new(
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    )
}

pub(crate) fn rgba(hex: u32) -> Srgba {
    let c = rgb(hex);
    Srgba::new(c.red, c.green, c.blue, 1.0)
}

/// Small, consistent radii: flat surfaces without pill shapes.
fn radii() -> CornerRadii {
    CornerRadii {
        radius_0: [0.0; 4],
        radius_xs: [2.0; 4],
        radius_s: [4.0; 4],
        radius_m: [4.0; 4],
        radius_l: [6.0; 4],
        radius_xl: [6.0; 4],
    }
}

// ---- menu and button states ----

/// Lightness (L*) steps of a filled button when hovered and pressed.
const FILLED_STEPS: [f32; 2] = [5.0, 10.0];
/// Lowest contrast of accent-colored button text on any surface below it.
const TEXT_BUTTON_CONTRAST: f32 = 4.7;

/// `amount` of `b` over `a`, in sRGB.
pub(crate) fn mix(a: Srgba, b: Srgba, amount: f32) -> Srgba {
    let channel = |a: f32, b: f32| ((a + (b - a) * amount) * 255.0).round() / 255.0;
    Srgba::new(
        channel(a.red, b.red),
        channel(a.green, b.green),
        channel(a.blue, b.blue),
        1.0,
    )
}

fn with_alpha(mut color: Srgba, alpha: f32) -> Srgba {
    color.alpha = alpha;
    color
}

/// WCAG relative luminance.
fn luminance(c: Srgba) -> f32 {
    let channel = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.red) + 0.7152 * channel(c.green) + 0.0722 * channel(c.blue)
}

/// WCAG contrast ratio between two opaque colors.
pub(crate) fn contrast(a: Srgba, b: Srgba) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// CIE L*, the perceived lightness from 0 to 100.
fn lightness(c: Srgba) -> f32 {
    let y = luminance(c);
    if y <= 0.008_856 {
        y * 903.3
    } else {
        116.0 * y.cbrt() - 16.0
    }
}

/// First mix of `from` towards `to`, in 1% steps, that `accept` takes.
fn mix_until(from: Srgba, to: Srgba, accept: impl Fn(Srgba) -> bool) -> Srgba {
    (0..100)
        .map(|step| mix(from, to, step as f32 / 100.0))
        .find(|&color| accept(color))
        .unwrap_or(to)
}

fn set_states(component: &mut Component, [base, hover, pressed]: [Srgba; 3], on: Srgba) {
    component.base = base;
    component.hover = hover;
    component.pressed = pressed;
    component.selected = hover;
    component.on = on;
    component.on_disabled = with_alpha(on, 0.5);
}

/// Replaces the menu and button states libcosmic derives with one rule for all
/// palettes: states move away from the panel, lighter in dark themes and darker
/// in light ones, and keep their text readable.
fn equalize(theme: &mut cosmic::cosmic_theme::Theme) {
    let panel = theme.primary(false).base;
    let text = theme.background(false).on;
    let neutral = |amounts: [f32; 3]| amounts.map(|amount| mix(panel, text, amount));

    let menu = neutral([0.06, 0.16, 0.26]);
    let mut background = theme.background(false).clone();
    let mut primary = theme.primary(false).clone();
    for container in [&mut background, &mut primary] {
        set_states(&mut container.component, menu, text);
        container.component.divider = with_alpha(text, 0.2);
    }
    set_containers(theme, &background, &primary);

    let button = neutral([0.08, 0.18, 0.28]);
    set_states(&mut theme.button, button, text);
    theme.button.disabled = button[0];

    let (away, on_filled) = if theme.is_dark {
        (rgba(0xffffff), rgba(0x000000))
    } else {
        (rgba(0x000000), rgba(0xffffff))
    };
    for filled in [
        &mut theme.accent_button,
        &mut theme.success_button,
        &mut theme.destructive_button,
        &mut theme.warning_button,
    ] {
        let base = filled.base;
        let [hover, pressed] = FILLED_STEPS.map(|step| {
            mix_until(base, away, |c| {
                (lightness(c) - lightness(base)).abs() >= step
            })
        });
        set_states(filled, [base, hover, pressed], on_filled);
    }

    // Transparent, so they fit any surface.
    let clear = [0.0, 0.08, 0.16].map(|alpha| with_alpha(text, alpha));
    set_states(&mut theme.icon_button, clear, text);
    let label = mix_until(theme.accent.base, text, |c| {
        [background.base, panel, menu[0]].iter().all(|&surface| {
            clear
                .iter()
                .all(|state| contrast(c, mix(surface, text, state.alpha)) >= TEXT_BUTTON_CONTRAST)
        })
    });
    set_states(&mut theme.text_button, clear, label);

    // libcosmic paints the menus and window controls of the header with it while
    // the window is focused.
    theme.accent_text = Some(text);
}

/// The containers of a theme have no setter, but the theme is plain data.
fn set_containers(
    theme: &mut cosmic::cosmic_theme::Theme,
    background: &Container,
    primary: &Container,
) {
    let rebuilt = serde_json::to_value(&*theme).and_then(|mut value| {
        value["background"] = serde_json::to_value(background)?;
        value["primary"] = serde_json::to_value(primary)?;
        serde_json::from_value(value)
    });
    match rebuilt {
        Ok(rebuilt) => *theme = rebuilt,
        Err(err) => log::error!("failed to set the menu colors of the theme: {err}"),
    }
}

impl Palette {
    pub fn cosmic(&self) -> cosmic::cosmic_theme::Theme {
        let mut theme = if self.dark {
            ThemeBuilder::dark()
        } else {
            ThemeBuilder::light()
        }
        .bg_color(rgba(self.background))
        .primary_container_bg(rgba(self.panel))
        .neutral_tint(rgb(self.surface))
        .text_tint(rgb(self.text))
        .accent(rgb(self.accent))
        .success(rgb(self.success))
        .warning(rgb(self.warning))
        .destructive(rgb(self.error))
        .corner_radii(radii())
        .build();
        equalize(&mut theme);
        theme
    }

    pub fn theme(&self) -> cosmic::Theme {
        cosmic::Theme::custom(Arc::new(self.cosmic()))
    }
}

/// Applies an interface density to any theme. `Standard` keeps the theme as
/// is, so "match desktop" keeps following desktop changes.
pub fn with_density(theme: cosmic::Theme, density: Density) -> cosmic::Theme {
    if density == Density::Standard {
        return theme;
    }
    let transparent = theme.transparent;
    let mut cosmic = theme.cosmic().clone();
    cosmic.spacing = density.into();
    let mut theme = cosmic::Theme::custom(Arc::new(cosmic));
    theme.transparent = transparent;
    theme
}

// ---- shared widget styles ----

use cosmic::{iced::Color, theme, widget::button};

/// Width of the activity bar.
pub const ACTIVITY_BAR_WIDTH: f32 = 44.0;
/// Grab area of the side panel's resize handle.
pub const RESIZE_HANDLE_WIDTH: f32 = 6.0;

/// The same ring libcosmic draws around its own focused buttons. A style
/// without it leaves keyboard users unable to tell where they are.
fn focus_ring(focused: bool, t: &cosmic::Theme) -> button::Style {
    let mut style = button::Style::new();
    if focused {
        style.outline_width = 1.0;
        style.outline_color = t.cosmic().accent.base.into();
        style.border_width = 2.0;
        style.border_color = Color::TRANSPARENT;
    }
    style
}

/// Rows of the session tree and other side panel lists: flat, a subtle
/// hover, and a selection that does not depend on color alone (bold text is
/// added by the caller).
pub fn list_row(selected: bool) -> theme::Button {
    table_row(selected, false)
}

/// Rows of the file table: like [`list_row`], plus a faint tone on every
/// other row (`striped`) so long rows stay readable across columns.
pub fn table_row(selected: bool, striped: bool) -> theme::Button {
    let style = move |focused: bool, hovered: bool, pressed: bool, t: &cosmic::Theme| {
        let c = t.cosmic();
        let container = c.primary(t.transparent);
        let background = if selected {
            Some(Color::from(c.accent.base).scale_alpha(0.22))
        } else if pressed {
            Some(Color::from(container.component.pressed))
        } else if hovered {
            Some(Color::from(container.component.hover))
        } else if striped {
            Some(Color::from(container.on).scale_alpha(0.03))
        } else {
            None
        };
        button::Style {
            background: background.map(Into::into),
            border_radius: c.corner_radii.radius_s.into(),
            text_color: Some(container.on.into()),
            icon_color: Some(container.on.into()),
            ..focus_ring(focused, t)
        }
    };
    theme::Button::Custom {
        active: Box::new(move |f, t| style(f, false, false, t)),
        disabled: Box::new(move |t| style(false, false, false, t)),
        hovered: Box::new(move |f, t| style(f, true, false, t)),
        pressed: Box::new(move |f, t| style(f, true, true, t)),
    }
}

/// Confirms something that needs attention but destroys nothing.
pub fn warning_button() -> theme::Button {
    let style = |focused: bool, hovered: bool, t: &cosmic::Theme| {
        let c = t.cosmic();
        let component = &c.warning_button;
        button::Style {
            background: Some(
                Color::from(if hovered {
                    component.hover
                } else {
                    component.base
                })
                .into(),
            ),
            border_radius: c.corner_radii.radius_s.into(),
            text_color: Some(component.on.into()),
            ..focus_ring(focused, t)
        }
    };
    theme::Button::Custom {
        active: Box::new(move |f, t| style(f, false, t)),
        disabled: Box::new(move |t| style(false, false, t)),
        hovered: Box::new(move |f, t| style(f, true, t)),
        pressed: Box::new(move |f, t| style(f, true, t)),
    }
}

/// Activity bar buttons: muted icons, the active one in the accent color.
pub fn activity_button(active: bool) -> theme::Button {
    let style = move |focused: bool, hovered: bool, t: &cosmic::Theme| {
        let c = t.cosmic();
        let on = Color::from(c.background(t.transparent).on);
        let icon = if active {
            Color::from(c.text_button.on)
        } else if hovered {
            on
        } else {
            on.scale_alpha(0.7)
        };
        button::Style {
            background: (hovered || active)
                .then(|| Color::from(c.background(t.transparent).component.hover).into()),
            border_radius: c.corner_radii.radius_s.into(),
            icon_color: Some(icon),
            text_color: Some(icon),
            ..focus_ring(focused, t)
        }
    };
    theme::Button::Custom {
        active: Box::new(move |f, t| style(f, false, t)),
        disabled: Box::new(move |t| style(false, false, t)),
        hovered: Box::new(move |f, t| style(f, true, t)),
        pressed: Box::new(move |f, t| style(f, true, t)),
    }
}

/// Small outlined badge, e.g. "PROD": text plus a border, never color alone.
pub fn badge_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    let c = t.cosmic();
    let color = Color::from(c.warning_text_color());
    cosmic::iced::widget::container::Style {
        text_color: Some(color),
        border: cosmic::iced::Border {
            color: color.scale_alpha(0.7),
            width: 1.0,
            radius: c.corner_radii.radius_s.into(),
        },
        ..Default::default()
    }
}

/// Filled dot for an established connection.
pub fn dot_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    let c = t.cosmic();
    cosmic::iced::widget::container::Style {
        background: Some(Color::from(c.success_color()).into()),
        border: cosmic::iced::Border {
            radius: 4.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn notice(color: Color, t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    let c = t.cosmic();
    cosmic::iced::widget::container::Style {
        icon_color: Some(color),
        background: Some(Color::from(c.background(t.transparent).base).into()),
        border: cosmic::iced::Border {
            color: color.scale_alpha(0.6),
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

/// End-of-connection notice inside a pane, by severity.
pub fn notice_error_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    notice(Color::from(t.cosmic().destructive_text_color()), t)
}

pub fn notice_warning_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    notice(Color::from(t.cosmic().warning_text_color()), t)
}

pub fn notice_neutral_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    notice(Color::from(t.cosmic().background(t.transparent).divider), t)
}

/// Text colors of the active theme, for labels that carry a state.
pub fn secondary_text() -> Color {
    let theme = cosmic::theme::active();
    Color::from(theme.cosmic().background(false).on).scale_alpha(0.75)
}

pub fn success_text() -> Color {
    Color::from(cosmic::theme::active().cosmic().success_text_color())
}

pub fn warning_text() -> Color {
    Color::from(cosmic::theme::active().cosmic().warning_text_color())
}

pub fn error_text() -> Color {
    Color::from(cosmic::theme::active().cosmic().destructive_text_color())
}

/// A tinted panel for a failure (`warning` false) or an interruption: the
/// tint and border carry the state, while text and buttons inside keep their
/// normal colors, since retrying or editing is not destructive.
pub fn notice_style(
    warning: bool,
) -> impl Fn(&cosmic::Theme) -> cosmic::iced::widget::container::Style {
    move |t| {
        let c = t.cosmic();
        let color = Color::from(if warning {
            c.warning_text_color()
        } else {
            c.destructive_text_color()
        });
        cosmic::iced::widget::container::Style {
            background: Some(color.scale_alpha(0.08).into()),
            border: cosmic::iced::Border {
                color: color.scale_alpha(0.55),
                width: 1.0,
                radius: c.corner_radii.radius_s.into(),
            },
            ..Default::default()
        }
    }
}

/// Inline validation message in dialogs.
pub fn error_banner_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    let c = t.cosmic();
    let color = Color::from(c.destructive_text_color());
    cosmic::iced::widget::container::Style {
        text_color: Some(color),
        icon_color: Some(color),
        background: Some(color.scale_alpha(0.08).into()),
        border: cosmic::iced::Border {
            color: color.scale_alpha(0.5),
            width: 1.0,
            radius: c.corner_radii.radius_s.into(),
        },
        ..Default::default()
    }
}

/// Window-wide status bar: activity bar surface with a hairline on top.
pub fn status_bar_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    let c = t.cosmic();
    cosmic::iced::widget::container::Style {
        background: Some(Color::from(c.background(t.transparent).base).into()),
        border: cosmic::iced::Border {
            color: Color::from(c.background(t.transparent).divider),
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

/// The full-width line above the status bar. Opaque: the window is not painted
/// behind it.
pub fn separator_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    cosmic::iced::widget::container::Style {
        background: Some(Color::from(t.cosmic().background(t.transparent).divider).into()),
        ..Default::default()
    }
}

/// Activity bar and side panel surfaces.
pub fn activity_bar_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    let c = t.cosmic();
    cosmic::iced::widget::container::Style {
        background: Some(Color::from(c.background(t.transparent).base).into()),
        ..Default::default()
    }
}

pub fn side_panel_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    let c = t.cosmic();
    cosmic::iced::widget::container::Style {
        background: Some(Color::from(c.primary(t.transparent).base).into()),
        text_color: Some(c.primary(t.transparent).on.into()),
        icon_color: Some(c.primary(t.transparent).on.into()),
        ..Default::default()
    }
}

pub const TAB_HEIGHT: u16 = 28;

/// Terminal tabs: pills, the active one filled with the accent color.
pub fn tab_bar_style(t: &cosmic::Theme) -> cosmic::widget::segmented_button::Appearance {
    use cosmic::iced::{Background, Border};
    use cosmic::widget::segmented_button::{Appearance, ItemAppearance, ItemStatusAppearance};

    let c = t.cosmic();
    let accent = Color::from(c.accent.base);
    let text = Color::from(c.background(t.transparent).on);
    let radius = (f32::from(TAB_HEIGHT) / 2.0).into();
    let pill = |background: Color, edge: Color, text_color| {
        let item = ItemAppearance {
            border: Border {
                radius,
                color: edge,
                width: 1.0,
            },
        };
        ItemStatusAppearance {
            background: Some(Background::Color(background)),
            first: item,
            middle: item,
            last: item,
            text_color,
        }
    };
    let hover = pill(accent.scale_alpha(0.3), accent, text);
    Appearance {
        active: pill(accent, accent, c.accent.on.into()),
        inactive: pill(
            text.scale_alpha(0.05),
            text.scale_alpha(if c.is_high_contrast { 0.8 } else { 0.15 }),
            text,
        ),
        hover,
        pressed: hover,
        ..Default::default()
    }
}

/// Column headers of the file table: a slightly raised band.
pub fn table_header_style(t: &cosmic::Theme) -> cosmic::iced::widget::container::Style {
    let c = t.cosmic();
    cosmic::iced::widget::container::Style {
        background: Some(
            Color::from(c.primary(t.transparent).on)
                .scale_alpha(0.05)
                .into(),
        ),
        border: cosmic::iced::Border {
            radius: c.corner_radii.radius_s.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The small pill in the middle of a resize handle, so it reads as
/// draggable; accent while dragged.
pub fn grip_style(
    active: bool,
) -> impl Fn(&cosmic::Theme) -> cosmic::iced::widget::container::Style {
    move |t| {
        let c = t.cosmic();
        let color = if active {
            Color::from(c.accent.base)
        } else {
            Color::from(c.background(t.transparent).on).scale_alpha(0.5)
        };
        cosmic::iced::widget::container::Style {
            background: Some(color.into()),
            border: cosmic::iced::Border {
                radius: 2.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

/// The 1 px divider of the resize handle; accent while hovered or dragged.
pub fn handle_style(
    active: bool,
) -> impl Fn(&cosmic::Theme) -> cosmic::iced::widget::container::Style {
    move |t| {
        let c = t.cosmic();
        let color = if active {
            Color::from(c.accent.base)
        } else {
            Color::from(c.background(t.transparent).on).scale_alpha(0.10)
        };
        cosmic::iced::widget::container::Style {
            background: Some(color.into()),
            ..Default::default()
        }
    }
}

/// Multi-line command field, drawn like the single-line inputs.
pub fn command_field_style(
    t: &cosmic::Theme,
    status: cosmic::widget::text_editor::Status,
) -> cosmic::widget::text_editor::Style {
    use cosmic::widget::text_editor::{Status, Style};
    let c = t.cosmic();
    let on = Color::from(c.background(false).on);
    Style {
        background: Color::from(c.background(false).base).into(),
        border: cosmic::iced::Border {
            color: if matches!(status, Status::Focused { .. }) {
                Color::from(c.accent.base)
            } else {
                on.scale_alpha(0.55)
            },
            width: 1.0,
            radius: c.corner_radii.radius_s.into(),
        },
        placeholder: on.scale_alpha(0.68),
        value: on,
        selection: Color::from(c.accent.base).scale_alpha(0.4),
    }
}

/// Cuts `text` to at most `max` grapheme clusters with "…" in the middle,
/// keeping the end, which is what tells hosts apart (`kubernetes…01`).
/// Returns `None` when it already fits.
pub fn truncate_middle(text: &str, max: usize) -> Option<String> {
    use unicode_segmentation::UnicodeSegmentation;
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    let max = max.max(3);
    if graphemes.len() <= max {
        return None;
    }
    let tail = ((max - 1) / 3).clamp(1, 6);
    let head = max - 1 - tail;
    let mut out = String::with_capacity(text.len());
    out.extend(graphemes[..head].iter().copied());
    out.push('…');
    out.extend(graphemes[graphemes.len() - tail..].iter().copied());
    Some(out)
}

/// Shortens a path from its start, at a directory if one fits.
pub fn truncate_path(path: &str, max: usize) -> Option<String> {
    use unicode_segmentation::UnicodeSegmentation;
    let graphemes: Vec<&str> = path.graphemes(true).collect();
    if graphemes.len() <= max {
        return None;
    }
    let tail = &graphemes[graphemes.len() - max.saturating_sub(1)..];
    let start = tail[..tail.len().saturating_sub(1)]
        .iter()
        .position(|g| *g == "/")
        .unwrap_or(0);
    Some(format!("…{}", tail[start..].concat()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paths_keep_their_end() {
        assert_eq!(truncate_path("/home/leoberbert", 24), None);
        assert_eq!(
            truncate_path("~/github/termora/src/connections", 24).unwrap(),
            "…/src/connections"
        );
        assert_eq!(truncate_path("/abcdefghij", 6).unwrap(), "…fghij");
    }

    #[test]
    fn contrast_matches_wcag_reference_values() {
        let black = rgba(0x000000);
        let white = rgba(0xffffff);
        assert!((contrast(black, white) - 21.0).abs() < 0.01);
        assert!((contrast(rgba(0x777777), white) - 4.48).abs() < 0.02);
    }

    /// Text must stay readable on every surface: WCAG AA (4.5:1) for body
    /// text, 3:1 for the accent and state colors used as indicators.
    #[test]
    fn every_theme_meets_wcag_aa() {
        for palette in palettes() {
            let t = palette.cosmic();
            for (surface, label) in [
                (t.background(false).base, "background"),
                (t.primary(false).base, "primary"),
                (t.secondary(false).base, "secondary"),
            ] {
                let on = match label {
                    "background" => t.background(false).on,
                    "primary" => t.primary(false).on,
                    _ => t.secondary(false).on,
                };
                let ratio = contrast(on, surface);
                assert!(ratio >= 4.5, "{} text on {label}: {ratio:.2}", palette.name);
            }
            for (hex, label) in [(palette.text, "text")] {
                for surface in [palette.background, palette.panel, palette.surface] {
                    let ratio = contrast(rgba(hex), rgba(surface));
                    assert!(
                        ratio >= 4.5,
                        "{} {label} on {surface:06x}: {ratio:.2}",
                        palette.name
                    );
                }
            }
            for (hex, label) in [
                (palette.accent, "accent"),
                (palette.success, "success"),
                (palette.warning, "warning"),
                (palette.error, "error"),
            ] {
                let ratio = contrast(rgba(hex), rgba(palette.background));
                assert!(ratio >= 3.0, "{} {label}: {ratio:.2}", palette.name);
            }
            // Text on accent-filled controls (suggested buttons, selection).
            let ratio = contrast(t.accent_button.on, t.accent_button.base);
            assert!(
                ratio >= 4.5,
                "{} text on accent button: {ratio:.2}",
                palette.name
            );
            assert_eq!(t.is_dark, palette.dark, "{}", palette.name);
        }
    }

    /// Every state of menus and buttons keeps its text readable, and hovering
    /// or pressing is visible.
    #[test]
    fn menu_and_button_states_are_readable_and_distinct() {
        let mut low = Vec::new();
        for palette in palettes() {
            let t = palette.cosmic();
            let (background, panel) = (t.background(false), t.primary(false));
            for (name, c) in [
                ("menu", &background.component),
                ("panel component", &panel.component),
                ("neutral", &t.button),
                ("accent", &t.accent_button),
                ("success", &t.success_button),
                ("destructive", &t.destructive_button),
                ("warning", &t.warning_button),
                ("icon", &t.icon_button),
                ("text", &t.text_button),
            ] {
                for surface in [background.base, panel.base, background.component.base] {
                    let seen = [c.base, c.hover, c.pressed].map(|s| over(s, s.alpha, surface));
                    for state in seen {
                        let ratio = contrast(c.on, state);
                        if ratio < 4.5 {
                            low.push(format!("{} {name} text: {ratio:.2}", palette.name));
                        }
                    }
                    for pair in seen.windows(2) {
                        let step = lightness(pair[1]) - lightness(pair[0]);
                        if step.abs() < 4.0 || (step > 0.0) != palette.dark {
                            low.push(format!("{} {name} step: {step:.2}", palette.name));
                        }
                    }
                }
            }
            for surface in [panel.base, background.component.base, t.button.base] {
                let ratio = contrast(t.accent.base, surface);
                if ratio < 3.0 {
                    low.push(format!("{} focus ring: {ratio:.2}", palette.name));
                }
            }
            // To the 8 bits a theme keeps.
            let hex = |c: Srgba| {
                [c.red, c.green, c.blue]
                    .iter()
                    .fold(0, |hex, v| hex << 8 | (v * 255.0).round() as u32)
            };
            // Window controls: the accent text when focused, the icon color when not.
            assert_eq!(
                hex(t.accent_text_color()),
                hex(t.icon_button.on),
                "{}",
                palette.name
            );
            assert_eq!(
                hex(t.accent_text_color()),
                hex(background.on),
                "{}",
                palette.name
            );
            // Surfaces and accents stay those of the palette.
            assert_eq!(hex(panel.base), palette.panel, "{}", palette.name);
            assert_eq!(
                hex(t.accent_button.base),
                palette.accent,
                "{}",
                palette.name
            );
        }
        assert!(low.is_empty(), "{}", low.join("\n"));
    }

    fn over(top: Srgba, alpha: f32, bottom: Srgba) -> Srgba {
        let mix = |t: f32, b: f32| t * alpha + b * (1.0 - alpha);
        Srgba::new(
            mix(top.red, bottom.red),
            mix(top.green, bottom.green),
            mix(top.blue, bottom.blue),
            1.0,
        )
    }

    /// State text also shows on selected and hovered rows and on tinted
    /// notices, not only on the plain panel.
    #[test]
    fn state_text_is_readable_on_highlighted_rows() {
        let mut low = Vec::new();
        for palette in palettes() {
            let t = palette.cosmic();
            let panel = t.primary(false).base;
            let hover = t.primary(false).component.hover;
            let on = t.primary(false).on;
            let surfaces = [
                ("panel", panel),
                ("selected", over(t.accent.base, 0.22, panel)),
                ("hovered", over(hover, hover.alpha, panel)),
                ("card", over(on, 0.05, panel)),
            ];
            for (label, color) in [
                ("success", t.success_text_color()),
                ("warning", t.warning_text_color()),
                ("error", t.destructive_text_color()),
            ] {
                for (name, surface) in surfaces {
                    let ratio = contrast(color, surface);
                    if ratio < 4.5 {
                        low.push(format!("{} {label} on {name}: {ratio:.2}", palette.name));
                    }
                }
                let notice = over(color, 0.08, panel);
                let ratio = contrast(color, notice);
                if ratio < 4.5 {
                    low.push(format!("{} {label} notice: {ratio:.2}", palette.name));
                }
            }
        }
        assert!(low.is_empty(), "{}", low.join("\n"));
    }

    #[test]
    fn density_changes_spacing_only_when_not_standard() {
        let base = GRAPHITE.theme();
        let standard = with_density(base.clone(), Density::Standard);
        assert_eq!(
            standard.cosmic().spacing.space_m,
            base.cosmic().spacing.space_m
        );
        let compact = with_density(base.clone(), Density::Compact);
        assert!(compact.cosmic().spacing.space_m < base.cosmic().spacing.space_m);
        assert_eq!(
            compact.cosmic().accent_color(),
            base.cosmic().accent_color()
        );
        let spacious = with_density(base.clone(), Density::Spacious);
        assert!(spacious.cosmic().spacing.space_m > base.cosmic().spacing.space_m);
    }

    /// The interface theme picks only the dark/light ANSI scheme slot; it never
    /// rewrites the schemes themselves.
    #[test]
    fn interface_theme_keeps_terminal_schemes() {
        use crate::config::{AppTheme, ColorSchemeKind, Config};
        let light_system = cosmic::Theme::light();
        for (theme, kind) in [
            (AppTheme::Graphite, ColorSchemeKind::Dark),
            (AppTheme::Carbon, ColorSchemeKind::Dark),
            (AppTheme::Paper, ColorSchemeKind::Light),
        ] {
            let config = Config {
                app_theme: theme,
                ..Config::default()
            };
            assert_eq!(config.color_scheme_kind(&light_system), kind);
            assert_eq!(
                config.syntax_theme_dark,
                Config::default().syntax_theme_dark
            );
        }
    }

    #[test]
    fn middle_truncation_keeps_the_distinguishing_end() {
        assert_eq!(truncate_middle("web-01", 10), None);
        assert_eq!(
            truncate_middle("kubernetes-worker-node-producao-01", 14).as_deref(),
            Some("kubernete…o-01")
        );
        // Grapheme clusters stay whole on both sides of the cut.
        assert_eq!(
            truncate_middle("🇧🇷🇧🇷🇧🇷🇧🇷🇧🇷🇧🇷🇧🇷", 4).as_deref(),
            Some("🇧🇷🇧🇷…🇧🇷")
        );
    }
}
