// SPDX-License-Identifier: GPL-3.0-only

use cosmic::{
    cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry},
    cosmic_theme::Density,
    theme,
};
use cosmic_text::{Metrics, Stretch, Weight};
use hex_color::HexColor;
use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::{design, fl, localize::LANGUAGE_SORTER, shortcuts::Shortcuts};

pub const CONFIG_VERSION: u64 = 1;
pub const COSMIC_THEME_DARK: &str = "COSMIC Dark";
pub const COSMIC_THEME_LIGHT: &str = "COSMIC Light";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum AppTheme {
    Dark,
    Light,
    System,
    Graphite,
    Obsidian,
    Nordic,
    Carbon,
    Paper,
    AyuMirage,
    CatppuccinLatte,
    CatppuccinMocha,
    Dracula,
    EverforestDark,
    EverforestGreen,
    EverforestLight,
    GitHubDark,
    GitHubLight,
    GruvboxDarkHard,
    GruvboxLight,
    HorizonDark,
    KanagawaWave,
    MaterialOcean,
    Monokai,
    Moonfly,
    NightOwl,
    Nord,
    OneDarkPro,
    OxocarbonDark,
    Palenight,
    PinkLight,
    RosePine,
    SolarizedDark,
    SolarizedLight,
    TokyoNight,
    VsCodeDarkPlus,
}

impl AppTheme {
    pub fn theme(&self) -> theme::Theme {
        match self {
            Self::Dark => {
                let mut t = theme::system_dark();
                t.theme_type.prefer_dark(Some(true));
                t
            }
            Self::Light => {
                let mut t = theme::system_light();
                if t.cosmic().is_dark {
                    // Outside the COSMIC desktop there is no light theme to
                    // load, and libcosmic falls back to its dark one.
                    t = theme::Theme::light();
                }
                t.theme_type.prefer_dark(Some(false));
                t
            }
            Self::System => theme::system_preference(),
            _ => self.palette().unwrap_or(&design::NORDIC).theme(),
        }
    }

    /// Tokens of Termora's own themes; `None` for the desktop's.
    pub fn palette(&self) -> Option<&'static design::Palette> {
        let index = Self::ALL.iter().position(|theme| theme == self)?;
        design::palettes().nth(index.checked_sub(Self::DESKTOP)?)
    }

    /// How many of [`Self::ALL`] come from the desktop instead of a palette.
    const DESKTOP: usize = 3;

    /// Order of the settings list: the desktop's themes, then the ones of
    /// [`design::palettes`], in the same order.
    pub const ALL: [Self; 35] = [
        Self::System,
        Self::Dark,
        Self::Light,
        Self::Graphite,
        Self::Obsidian,
        Self::Nordic,
        Self::Carbon,
        Self::Paper,
        Self::AyuMirage,
        Self::CatppuccinLatte,
        Self::CatppuccinMocha,
        Self::Dracula,
        Self::EverforestDark,
        Self::EverforestGreen,
        Self::EverforestLight,
        Self::GitHubDark,
        Self::GitHubLight,
        Self::GruvboxDarkHard,
        Self::GruvboxLight,
        Self::HorizonDark,
        Self::KanagawaWave,
        Self::MaterialOcean,
        Self::Monokai,
        Self::Moonfly,
        Self::NightOwl,
        Self::Nord,
        Self::OneDarkPro,
        Self::OxocarbonDark,
        Self::Palenight,
        Self::PinkLight,
        Self::RosePine,
        Self::SolarizedDark,
        Self::SolarizedLight,
        Self::TokyoNight,
        Self::VsCodeDarkPlus,
    ];
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum ColorSchemeKind {
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct ColorSchemeId(pub u64);

//TODO: there is a lot of extra code to keep the exported color scheme clean,
//consider how to reduce this
fn de_color_opt<'de, D>(deserializer: D) -> Result<Option<HexColor>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let hex_color: HexColor = Deserialize::deserialize(deserializer)?;
    Ok(Some(hex_color))
}

fn ser_color_opt<S>(hex_color_opt: &Option<HexColor>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    use serde::ser::Error as _;
    match hex_color_opt {
        Some(hex_color) => Serialize::serialize(hex_color, serializer),
        None => Err(S::Error::custom("ser_color_opt called with None")),
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColorSchemeAnsi {
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub black: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub red: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub green: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub yellow: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub blue: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub magenta: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub cyan: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub white: Option<HexColor>,
}

impl ColorSchemeAnsi {
    pub fn is_empty(&self) -> bool {
        self.black.is_none()
            && self.red.is_none()
            && self.green.is_none()
            && self.yellow.is_none()
            && self.blue.is_none()
            && self.magenta.is_none()
            && self.cyan.is_none()
            && self.white.is_none()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColorScheme {
    pub name: String,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub foreground: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub background: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub cursor: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub bright_foreground: Option<HexColor>,
    #[serde(
        deserialize_with = "de_color_opt",
        serialize_with = "ser_color_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub dim_foreground: Option<HexColor>,
    #[serde(skip_serializing_if = "ColorSchemeAnsi::is_empty")]
    pub normal: ColorSchemeAnsi,
    #[serde(skip_serializing_if = "ColorSchemeAnsi::is_empty")]
    pub bright: ColorSchemeAnsi,
    #[serde(skip_serializing_if = "ColorSchemeAnsi::is_empty")]
    pub dim: ColorSchemeAnsi,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct ProfileId(pub u64);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub syntax_theme_dark: String,
    #[serde(default)]
    pub syntax_theme_light: String,
    #[serde(default)]
    pub tab_title: String,
    #[serde(default)]
    pub working_directory: String,
    #[serde(default)]
    pub drain_on_exit: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: fl!("new-profile"),
            command: String::new(),
            syntax_theme_dark: COSMIC_THEME_DARK.to_string(),
            syntax_theme_light: COSMIC_THEME_LIGHT.to_string(),
            tab_title: String::new(),
            working_directory: String::new(),
            drain_on_exit: false,
        }
    }
}

#[derive(Clone, CosmicConfigEntry, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Config {
    pub app_theme: AppTheme,
    pub color_schemes_dark: BTreeMap<ColorSchemeId, ColorScheme>,
    pub color_schemes_light: BTreeMap<ColorSchemeId, ColorScheme>,
    pub font_name: String,
    pub font_size: u16,
    pub font_weight: u16,
    pub dim_font_weight: u16,
    pub bold_font_weight: u16,
    pub font_stretch: u16,
    pub font_size_zoom_step_mul_100: u16,
    pub opacity: u8,
    /// Asks the compositor to blur what shows through the terminal.
    pub blur: bool,
    pub profiles: BTreeMap<ProfileId, Profile>,
    pub show_headerbar: bool,
    pub show_pane_borders: bool,
    pub use_bright_bold: bool,
    pub syntax_theme_dark: String,
    pub syntax_theme_light: String,
    /// See [`Config::uses_theme_colors`].
    #[serde(default)]
    pub theme_colors: Option<bool>,
    pub focus_follow_mouse: bool,
    #[serde(default)]
    pub tab_new_inherit_working_directory: bool,
    /// Ask before pasting several lines; production always asks.
    #[serde(default = "default_paste_confirm")]
    pub paste_confirm: bool,
    /// Draw without the graphics card, from the next start. Not a preference
    /// to restore: it works around a driver.
    #[serde(default)]
    pub software_rendering: bool,
    pub default_profile: Option<ProfileId>,
    #[serde(default)]
    pub shortcuts_custom: Shortcuts,
    #[serde(default)]
    pub show_sessions: bool,
    /// The left side: activity bar and panel. Hidden, the panel keeps its state.
    #[serde(default = "default_show_sidebar")]
    pub show_sidebar: bool,
    #[serde(default)]
    pub density: Density,
    /// Side panel width in logical pixels (resizable).
    #[serde(default = "default_panel_width")]
    pub panel_width: u16,
    /// Side panel view picked in the activity bar.
    #[serde(default)]
    pub panel_view: String,
    /// Folder ids expanded in the session tree.
    #[serde(default)]
    pub expanded_folders: Vec<String>,
    /// Session tree sections the user collapsed (favorites, recent, all).
    #[serde(default)]
    pub collapsed_sections: Vec<String>,
    /// The same for the saved commands tree.
    #[serde(default)]
    pub expanded_command_folders: Vec<String>,
    #[serde(default)]
    pub collapsed_command_sections: Vec<String>,
    /// Width of the SFTP panel docked on the right.
    #[serde(default = "default_sftp_width")]
    pub sftp_width: u16,
    /// File manager below the terminal (default) or docked on the right.
    #[serde(default)]
    pub files_right: bool,
    /// Bottom file manager height, percent of the central area.
    #[serde(default = "default_files_height")]
    pub files_height: u16,
    /// Bottom panel height while it shows the broadcast composer, percent.
    #[serde(default = "default_broadcast_height")]
    pub broadcast_height: u16,
    /// Store the commands sent by the composer. Off by default: they are kept
    /// as plain text.
    #[serde(default)]
    pub command_history: bool,
    #[serde(default = "default_history_days")]
    pub command_history_days: u16,
    #[serde(default = "default_history_entries")]
    pub command_history_entries: u16,
    /// Lines kept by each new terminal.
    #[serde(default = "default_scrollback")]
    pub scrollback: u32,
    /// Where downloads go; empty for `~/Downloads`.
    #[serde(default)]
    pub download_dir: String,
    /// SFTP transfers running at once.
    #[serde(default = "default_sftp_parallel")]
    pub sftp_parallel: u16,
    /// Seconds a tunnel group may take to be confirmed, on top of the
    /// session's connect timeout.
    #[serde(default = "default_tunnel_timeout")]
    pub tunnel_timeout: u16,
}

/// Choices offered in the settings.
pub const SCROLLBACK: [u32; 5] = [1_000, 5_000, 10_000, 50_000, 100_000];
pub const SFTP_PARALLEL: [u16; 4] = [1, 2, 3, 4];
pub const TUNNEL_TIMEOUT: [u16; 4] = [15, 30, 60, 120];

fn default_paste_confirm() -> bool {
    true
}

fn default_show_sidebar() -> bool {
    true
}

fn default_scrollback() -> u32 {
    100_000
}

fn default_sftp_parallel() -> u16 {
    2
}

fn default_tunnel_timeout() -> u16 {
    30
}

pub const HISTORY_DAYS: [u16; 4] = [7, 30, 90, 365];
pub const HISTORY_ENTRIES: [u16; 3] = [500, 1000, 5000];

fn default_history_days() -> u16 {
    30
}

fn default_history_entries() -> u16 {
    1000
}

pub const PANEL_WIDTH_DEFAULT: u16 = 244;
pub const PANEL_WIDTH_MIN: u16 = 200;
pub const PANEL_WIDTH_MAX: u16 = 420;

fn default_panel_width() -> u16 {
    PANEL_WIDTH_DEFAULT
}

pub const SFTP_WIDTH_DEFAULT: u16 = 310;
pub const SFTP_WIDTH_MIN: u16 = 260;
pub const SFTP_WIDTH_MAX: u16 = 560;

pub const FILES_HEIGHT_DEFAULT: u16 = 35;
pub const BROADCAST_HEIGHT_DEFAULT: u16 = 28;

fn default_broadcast_height() -> u16 {
    BROADCAST_HEIGHT_DEFAULT
}

fn default_files_height() -> u16 {
    FILES_HEIGHT_DEFAULT
}

fn default_sftp_width() -> u16 {
    SFTP_WIDTH_DEFAULT
}

impl Default for Config {
    fn default() -> Self {
        Self {
            app_theme: AppTheme::Nordic,
            bold_font_weight: Weight::BOLD.0,
            color_schemes_dark: BTreeMap::new(),
            color_schemes_light: BTreeMap::new(),
            dim_font_weight: Weight::NORMAL.0,
            focus_follow_mouse: false,
            tab_new_inherit_working_directory: false,
            paste_confirm: default_paste_confirm(),
            software_rendering: false,
            font_name: "Noto Sans Mono".to_string(),
            font_size: 14,
            font_size_zoom_step_mul_100: 100,
            font_stretch: Stretch::Normal.to_number(),
            font_weight: Weight::NORMAL.0,
            opacity: 100,
            blur: false,
            profiles: BTreeMap::new(),
            show_headerbar: true,
            show_pane_borders: false,
            syntax_theme_dark: COSMIC_THEME_DARK.to_string(),
            syntax_theme_light: COSMIC_THEME_LIGHT.to_string(),
            theme_colors: None,
            use_bright_bold: false,
            default_profile: None,
            shortcuts_custom: Shortcuts::default(),
            show_sessions: false,
            show_sidebar: default_show_sidebar(),
            density: Density::Standard,
            panel_width: PANEL_WIDTH_DEFAULT,
            panel_view: String::new(),
            expanded_folders: Vec::new(),
            collapsed_sections: Vec::new(),
            expanded_command_folders: Vec::new(),
            collapsed_command_sections: Vec::new(),
            sftp_width: SFTP_WIDTH_DEFAULT,
            files_right: false,
            files_height: FILES_HEIGHT_DEFAULT,
            broadcast_height: BROADCAST_HEIGHT_DEFAULT,
            command_history: false,
            command_history_days: default_history_days(),
            command_history_entries: default_history_entries(),
            scrollback: default_scrollback(),
            download_dir: String::new(),
            sftp_parallel: default_sftp_parallel(),
            tunnel_timeout: default_tunnel_timeout(),
        }
    }
}

impl Config {
    /// The same configuration with the preferences of the appearance, terminal,
    /// connection and file categories back to their defaults. Everything else
    /// is kept: the user's own data (profiles, color schemes, shortcuts),
    /// privacy choices, whose defaults could delete history, and the layout.
    pub fn with_default_preferences(&self) -> Self {
        let Self {
            app_theme,
            density,
            show_headerbar,
            syntax_theme_dark,
            syntax_theme_light,
            theme_colors,
            font_name,
            font_size,
            font_weight,
            dim_font_weight,
            bold_font_weight,
            font_stretch,
            font_size_zoom_step_mul_100,
            use_bright_bold,
            opacity,
            blur,
            show_pane_borders,
            focus_follow_mouse,
            tab_new_inherit_working_directory,
            paste_confirm,
            files_right,
            scrollback,
            download_dir,
            sftp_parallel,
            tunnel_timeout,
            ..
        } = Self::default();
        Self {
            app_theme,
            density,
            show_headerbar,
            syntax_theme_dark,
            syntax_theme_light,
            theme_colors,
            font_name,
            font_size,
            font_weight,
            dim_font_weight,
            bold_font_weight,
            font_stretch,
            font_size_zoom_step_mul_100,
            use_bright_bold,
            opacity,
            blur,
            show_pane_borders,
            focus_follow_mouse,
            tab_new_inherit_working_directory,
            paste_confirm,
            files_right,
            scrollback,
            download_dir,
            sftp_parallel,
            tunnel_timeout,
            ..self.clone()
        }
    }

    /// The side panel is on screen.
    pub fn panel_shown(&self) -> bool {
        self.show_sidebar && self.show_sessions
    }

    /// Interface theme with the chosen density applied.
    pub fn ui_theme(&self) -> theme::Theme {
        crate::design::with_density(self.app_theme.theme(), self.density)
    }

    pub fn color_schemes(
        &self,
        color_scheme_kind: ColorSchemeKind,
    ) -> &BTreeMap<ColorSchemeId, ColorScheme> {
        match color_scheme_kind {
            ColorSchemeKind::Dark => &self.color_schemes_dark,
            ColorSchemeKind::Light => &self.color_schemes_light,
        }
    }

    pub fn color_schemes_mut(
        &mut self,
        color_scheme_kind: ColorSchemeKind,
    ) -> &mut BTreeMap<ColorSchemeId, ColorScheme> {
        match color_scheme_kind {
            ColorSchemeKind::Dark => &mut self.color_schemes_dark,
            ColorSchemeKind::Light => &mut self.color_schemes_light,
        }
    }

    pub fn color_scheme_kind(&self, system_theme: &theme::Theme) -> ColorSchemeKind {
        match self.app_theme {
            AppTheme::Dark => ColorSchemeKind::Dark,
            AppTheme::Light => ColorSchemeKind::Light,
            AppTheme::System => {
                if system_theme.theme_type.is_dark() {
                    ColorSchemeKind::Dark
                } else {
                    ColorSchemeKind::Light
                }
            }
            _ => match self.app_theme.palette() {
                Some(palette) if !palette.dark => ColorSchemeKind::Light,
                _ => ColorSchemeKind::Dark,
            },
        }
    }

    // Get a sorted and adjusted for duplicates list of color scheme names and ids
    pub fn color_scheme_names(
        &self,
        color_scheme_kind: ColorSchemeKind,
    ) -> Vec<(String, ColorSchemeId)> {
        let color_schemes = self.color_schemes(color_scheme_kind);
        let mut color_scheme_names =
            Vec::<(String, ColorSchemeId)>::with_capacity(color_schemes.len());
        for (color_scheme_id, color_scheme) in color_schemes {
            let mut name = color_scheme.name.clone();

            let mut copies = 1;
            while color_scheme_names.iter().any(|x| x.0 == name) {
                copies += 1;
                name = format!("{} ({})", color_scheme.name, copies);
            }

            color_scheme_names.push((name, *color_scheme_id));
        }
        color_scheme_names.sort_by(|a, b| LANGUAGE_SORTER.compare(&a.0, &b.0));
        color_scheme_names
    }

    fn font_size_adjusted(&self, zoom_adj: i8) -> f32 {
        let font_size = f32::from(self.font_size).max(1.0);
        let adj = f32::from(zoom_adj);
        let adj_step = f32::from(self.font_size_zoom_step_mul_100) / 100.0;
        (font_size + adj * adj_step).max(1.0)
    }

    // Calculate metrics from font size
    pub fn metrics(&self, zoom_adj: i8) -> Metrics {
        let font_size = self.font_size_adjusted(zoom_adj);
        let line_height = (font_size * 1.4).ceil();
        Metrics::new(font_size, line_height)
    }

    /// Opacity of the terminal background. What is behind a window stands out
    /// long before it is half visible, so the chosen transparency follows a
    /// curve, the one of Zashterminal: gentle at first, complete at 100%.
    pub fn opacity_ratio(&self) -> f32 {
        let transparency = f32::from(100 - self.opacity.min(100)) / 100.0;
        1.0 - transparency.powf(1.6)
    }

    // Get a sorted and adjusted for duplicates list of profile names and ids
    pub fn profile_names(&self) -> Vec<(String, ProfileId)> {
        let mut profile_names = Vec::<(String, ProfileId)>::with_capacity(self.profiles.len());
        for (profile_id, profile) in &self.profiles {
            let mut name = profile.name.clone();

            let mut copies = 1;
            while profile_names.iter().any(|x| x.0 == name) {
                copies += 1;
                name = format!("{} ({})", profile.name, copies);
            }

            profile_names.push((name, *profile_id));
        }
        profile_names.sort_by(|a, b| LANGUAGE_SORTER.compare(&a.0, &b.0));
        profile_names
    }

    /// Terminals follow the interface theme. Until the user decides, only a
    /// color scheme they had already picked says otherwise.
    pub fn uses_theme_colors(&self) -> bool {
        self.theme_colors.unwrap_or(
            self.syntax_theme_dark == COSMIC_THEME_DARK
                && self.syntax_theme_light == COSMIC_THEME_LIGHT,
        )
    }

    // Get current syntax theme based on dark mode
    pub fn syntax_theme(
        &self,
        color_scheme_kind: ColorSchemeKind,
        profile_id_opt: Option<ProfileId>,
    ) -> (String, ColorSchemeKind) {
        let profile = profile_id_opt.and_then(|profile_id| self.profiles.get(&profile_id));
        let (own, standard) = match color_scheme_kind {
            ColorSchemeKind::Dark => (
                profile.map_or(&self.syntax_theme_dark, |p| &p.syntax_theme_dark),
                COSMIC_THEME_DARK,
            ),
            ColorSchemeKind::Light => (
                profile.map_or(&self.syntax_theme_light, |p| &p.syntax_theme_light),
                COSMIC_THEME_LIGHT,
            ),
        };
        // A scheme chosen in a profile wins over the interface theme.
        let theme_name = if self.uses_theme_colors() && (profile.is_none() || own == standard) {
            self.app_theme.palette().map_or(standard, |p| p.name)
        } else {
            own
        }
        .to_string();
        (theme_name, color_scheme_kind)
    }

    pub fn typed_font_stretch(&self) -> Stretch {
        macro_rules! populate_num_typed_map {
            ($($stretch:ident,)+) => {
                let mut map = BTreeMap::new();
                $(map.insert(Stretch::$stretch.to_number(), Stretch::$stretch);)+
                map
            };
        }

        static NUM_TO_TYPED_MAP: OnceLock<BTreeMap<u16, Stretch>> = OnceLock::new();

        NUM_TO_TYPED_MAP.get_or_init(|| {
            populate_num_typed_map! {
                UltraCondensed, ExtraCondensed, Condensed, SemiCondensed,
                Normal, SemiExpanded, Expanded, ExtraExpanded, UltraExpanded,
            }
        })[&self.font_stretch]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_style_is_light_on_every_desktop() {
        assert!(!AppTheme::Light.theme().cosmic().is_dark);
    }

    #[test]
    fn transparency_is_gentle_at_first_and_reaches_both_ends() {
        let ratio = |transparency: u8| {
            Config {
                opacity: 100 - transparency,
                ..Config::default()
            }
            .opacity_ratio()
        };
        assert_eq!(ratio(0), 1.0);
        assert_eq!(ratio(100), 0.0);
        assert!((0.90..0.95).contains(&ratio(20)));
        assert!((1..=100).all(|step| ratio(step) < ratio(step - 1)));
    }

    /// Themes and palettes are matched by position.
    #[test]
    fn every_theme_has_the_palette_of_its_name() {
        let plain = |name: &str| {
            name.replace('+', "Plus")
                .replace('é', "e")
                .replace(' ', "")
                .to_lowercase()
        };
        let (desktop, own) = AppTheme::ALL.split_at(AppTheme::DESKTOP);
        assert!(desktop.iter().all(|theme| theme.palette().is_none()));
        assert_eq!(own.len(), design::palettes().count());
        for theme in own {
            let palette = theme.palette().unwrap();
            assert_eq!(plain(palette.name), format!("{theme:?}").to_lowercase());
            assert_eq!(theme.theme().cosmic().is_dark, palette.dark);
        }
    }

    #[test]
    fn terminal_colors_follow_the_theme_unless_a_scheme_was_chosen() {
        let dark = |config: &Config, profile| config.syntax_theme(ColorSchemeKind::Dark, profile).0;
        let mut config = Config::default();
        assert_eq!(dark(&config, None), "Nordic");
        config.app_theme = AppTheme::Dark;
        assert_eq!(dark(&config, None), COSMIC_THEME_DARK);
        config.app_theme = AppTheme::Carbon;
        // Profiles follow too, except the ones with a scheme of their own.
        let own = Profile {
            syntax_theme_dark: "Mine".into(),
            ..Profile::default()
        };
        config.profiles.insert(ProfileId(1), Profile::default());
        config.profiles.insert(ProfileId(2), own);
        assert_eq!(dark(&config, Some(ProfileId(1))), "Carbon");
        assert_eq!(dark(&config, Some(ProfileId(2))), "Mine");
        // Updating keeps a scheme picked before this setting existed.
        config.syntax_theme_dark = "Mine".into();
        assert_eq!(dark(&config, None), "Mine");
        config.theme_colors = Some(true);
        assert_eq!(dark(&config, None), "Carbon");
        config.theme_colors = Some(false);
        assert_eq!(dark(&config, None), "Mine");
        assert_eq!(dark(&config, Some(ProfileId(1))), COSMIC_THEME_DARK);
    }

    #[test]
    fn restoring_preferences_keeps_data_privacy_and_shortcuts() {
        let mut config = Config {
            app_theme: AppTheme::Paper,
            font_size: 22,
            scrollback: 1_000,
            download_dir: "/srv/files".into(),
            sftp_parallel: 4,
            tunnel_timeout: 120,
            command_history: true,
            command_history_days: 365,
            command_history_entries: 5_000,
            panel_width: 300,
            ..Config::default()
        };
        config.profiles.insert(ProfileId(1), Profile::default());
        config
            .color_schemes_dark
            .insert(ColorSchemeId(1), ColorScheme::default());
        let restored = config.with_default_preferences();
        let default = Config::default();
        assert_eq!(restored.app_theme, default.app_theme);
        assert_eq!(restored.font_size, default.font_size);
        assert_eq!(restored.scrollback, 100_000);
        assert_eq!(restored.download_dir, "");
        assert_eq!((restored.sftp_parallel, restored.tunnel_timeout), (2, 30));
        assert!(restored.command_history);
        assert_eq!(restored.command_history_days, 365);
        assert_eq!(restored.command_history_entries, 5_000);
        assert_eq!(restored.panel_width, 300);
        assert_eq!(restored.profiles, config.profiles);
        assert_eq!(restored.color_schemes_dark, config.color_schemes_dark);
    }
}
