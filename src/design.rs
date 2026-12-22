// SPDX-License-Identifier: GPL-3.0-only

//! Termora's interface themes, built on libcosmic's theme builder.
//!
//! A theme only styles the interface (surfaces, text, accent, states, radii).
//! Terminal colors stay with the ANSI color scheme chosen separately.

use cosmic::cosmic_theme::{
    CornerRadii, Density, ThemeBuilder,
    palette::{Srgb, Srgba},
};
use std::sync::Arc;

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
    success: 0x73AD91,
    warning: 0xC6A66B,
    error: 0xC87880,
};

pub const OBSIDIAN: Palette = Palette {
    name: "Obsidian",
    dark: true,
    background: 0x111111,
    panel: 0x171717,
    surface: 0x1F1F1F,
    text: 0xE0E0E0,
    accent: 0xA8A8A8,
    success: 0x86A890,
    warning: 0xC2A874,
    error: 0xC98A8A,
};

pub const NORDIC: Palette = Palette {
    name: "Nordic",
    dark: true,
    background: 0x1E2330,
    panel: 0x252B38,
    surface: 0x2E3440,
    text: 0xECEFF4,
    accent: 0x88C0D0,
    success: 0xA3BE8C,
    warning: 0xD8B56E,
    error: 0xCF7F87,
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
    error: 0xCB7E7E,
};

pub const PAPER: Palette = Palette {
    name: "Paper",
    dark: false,
    background: 0xF4F5F7,
    panel: 0xEBEDF0,
    surface: 0xE1E4E9,
    text: 0x1F2329,
    accent: 0x3D6AA3,
    success: 0x2E7353,
    warning: 0x85601A,
    error: 0xA8394A,
};

pub const PALETTES: [Palette; 5] = [GRAPHITE, OBSIDIAN, NORDIC, CARBON, PAPER];

fn rgb(hex: u32) -> Srgb {
    Srgb::new(
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    )
}

fn rgba(hex: u32) -> Srgba {
    let c = rgb(hex);
    Srgba::new(c.red, c.green, c.blue, 1.0)
}

/// Small, consistent radii: flat surfaces without pill shapes.
fn radii() -> CornerRadii {
    CornerRadii {
        radius_0: [0.0; 4],
        radius_xs: [2.0; 4],
        radius_s: [4.0; 4],
        radius_m: [6.0; 4],
        radius_l: [8.0; 4],
        radius_xl: [10.0; 4],
    }
}

impl Palette {
    pub fn cosmic(&self) -> cosmic::cosmic_theme::Theme {
        if self.dark {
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
        .build()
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn contrast(a: Srgba, b: Srgba) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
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
        for palette in PALETTES {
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
}
