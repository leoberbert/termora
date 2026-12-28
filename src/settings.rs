// SPDX-License-Identifier: GPL-3.0-only

//! The settings dialog: categories on the left, one page on the right.
//! Changes apply at once; only destructive actions ask.

use super::*;

/// Categories, in navigation order.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Page {
    #[default]
    Appearance,
    Terminal,
    Ssh,
    Files,
    Shortcuts,
    Privacy,
    Advanced,
}

impl Page {
    const ALL: [Self; 7] = [
        Self::Appearance,
        Self::Terminal,
        Self::Ssh,
        Self::Files,
        Self::Shortcuts,
        Self::Privacy,
        Self::Advanced,
    ];

    fn title(self) -> String {
        match self {
            Self::Appearance => fl!("settings-page-appearance"),
            Self::Terminal => fl!("settings-page-terminal"),
            Self::Ssh => fl!("settings-page-ssh"),
            Self::Files => fl!("settings-page-files"),
            Self::Shortcuts => fl!("settings-page-shortcuts"),
            Self::Privacy => fl!("settings-page-privacy"),
            Self::Advanced => fl!("settings-page-advanced"),
        }
    }

    fn description(self) -> String {
        match self {
            Self::Appearance => fl!("settings-page-appearance-description"),
            Self::Terminal => fl!("settings-page-terminal-description"),
            Self::Ssh => fl!("settings-page-ssh-description"),
            Self::Files => fl!("settings-page-files-description"),
            Self::Shortcuts => fl!("settings-page-shortcuts-description"),
            Self::Privacy => fl!("settings-page-privacy-description"),
            Self::Advanced => fl!("settings-page-advanced-description"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Appearance => "applications-graphics-symbolic",
            Self::Terminal => "utilities-terminal-symbolic",
            Self::Ssh => "network-server-symbolic",
            Self::Files => "folder-symbolic",
            Self::Shortcuts => "input-keyboard-symbolic",
            Self::Privacy => "security-high-symbolic",
            Self::Advanced => "preferences-other-symbolic",
        }
    }
}

/// What a confirmed "restore defaults" resets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Restore {
    Preferences,
    Shortcuts,
}

/// Largest size of the dialog; smaller windows shrink it.
const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 700.0;
/// Title, buttons, spacing and padding around the page.
const CHROME: f32 = 172.0;

fn muted<'a>(text: String) -> Element<'a, Message> {
    widget::text::caption(text)
        .class(cosmic::theme::Text::Color(design::secondary_text()))
        .into()
}

fn heading<'a>(title: String, description: String) -> Element<'a, Message> {
    widget::column::with_capacity(2)
        .push(widget::text::title4(title))
        .push(muted(description))
        .spacing(2)
        .into()
}

/// A button that opens another page of the dialog.
fn open_page<'a>(label: String, page: ContextPage) -> Element<'a, Message> {
    widget::button::standard(label)
        .on_press(Message::ContextPage(page))
        .into()
}

impl App {
    /// The category a page belongs to.
    fn settings_category(&self) -> Page {
        match self.context_page {
            ContextPage::Settings(page) => page,
            ContextPage::ColorSchemes(_) => Page::Appearance,
            ContextPage::Profiles | ContextPage::About => Page::Advanced,
            #[cfg(feature = "password_manager")]
            ContextPage::PasswordManager => Page::Ssh,
        }
    }

    /// Escape and "back" leave a page opened from a category first.
    pub(super) fn settings_parent(&self) -> Option<ContextPage> {
        (!matches!(self.context_page, ContextPage::Settings(_)))
            .then(|| ContextPage::Settings(self.settings_category()))
    }

    pub(super) fn settings_dialog(&self) -> Element<'_, Message> {
        let compact = self.window_width < WIDTH + 40.0 || self.window_height < HEIGHT + 48.0;
        let width = (self.window_width - 32.0).clamp(328.0, WIDTH);
        let height = (self.window_height - 48.0).min(HEIGHT);
        let body_height = (height - CHROME).max(120.0);
        let (nav_width, gap) = if compact { (148.0, 16) } else { (172.0, 24) };

        let category = self.settings_category();
        let mut nav = widget::column::with_capacity(Page::ALL.len()).spacing(2);
        for page in Page::ALL {
            let active = page == category;
            let label = widget::text::body(page.title());
            nav = nav.push(
                widget::button::custom(
                    widget::row::with_capacity(2)
                        .push(
                            crate::icon_cache::from_name(page.icon())
                                .size(16)
                                .icon()
                                .opacity(0.7),
                        )
                        .push(if active {
                            label.font(cosmic::font::semibold())
                        } else {
                            label
                        })
                        .spacing(8)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::ContextPage(ContextPage::Settings(page)))
                .class(design::list_row(active))
                .padding([6, 8])
                .width(Length::Fill),
            );
        }

        let page: Element<'_, Message> = match self.context_page {
            ContextPage::Settings(page) => {
                let mut content = widget::column::with_capacity(6)
                    .push(heading(page.title(), page.description()))
                    .spacing(gap);
                for section in match page {
                    Page::Appearance => self.appearance_page(),
                    Page::Terminal => self.terminal_page(),
                    Page::Ssh => self.ssh_page(),
                    Page::Files => self.files_page(),
                    Page::Shortcuts => self.shortcuts_page(),
                    Page::Privacy => self.privacy_page(),
                    Page::Advanced => self.advanced_page(),
                } {
                    content = content.push(section);
                }
                content.into()
            }
            ContextPage::ColorSchemes(kind) => {
                self.sub_page(fl!("color-schemes"), self.color_schemes(kind))
            }
            ContextPage::Profiles => {
                let mut content = widget::column::with_capacity(2).spacing(8);
                if self.config.profiles.is_empty() {
                    content = content.push(muted(fl!("settings-profiles-empty")));
                }
                self.sub_page(fl!("profiles"), content.push(self.profiles()).into())
            }
            #[cfg(feature = "password_manager")]
            ContextPage::PasswordManager => self.sub_page(
                fl!("passwords-title"),
                self.password_mgr.context_page(self.core.system_theme()),
            ),
            // Shown in the drawer.
            ContextPage::About => widget::Space::new().into(),
        };

        let divider = widget::container(widget::Space::new().width(1).height(body_height)).class(
            cosmic::theme::Container::custom(design::handle_style(false)),
        );
        let body = widget::row::with_capacity(3)
            .push(widget::container(nav).width(Length::Fixed(nav_width)))
            .push(divider)
            .push(
                widget::scrollable(
                    // Room for the scrollbar, which overlays the content.
                    widget::container(page).padding(iced::Padding::ZERO.left(2.0).right(16.0)),
                )
                .id(self.settings_scroll_id.clone())
                .on_scroll(|viewport| Message::SettingsScrolled(viewport.absolute_offset().y))
                .height(Length::Fixed(body_height))
                .width(Length::Fill),
            )
            .spacing(16);
        widget::dialog()
            .title(fl!("settings"))
            .control(body)
            .width(Length::Fixed(width))
            .tertiary_action(muted(fl!("settings-saved")))
            .primary_action(
                widget::button::suggested(fl!("settings-close"))
                    .on_press(Message::ToggleContextPage(self.context_page)),
            )
            .into()
    }

    fn sub_page<'a>(&self, title: String, content: Element<'a, Message>) -> Element<'a, Message> {
        let back = self
            .settings_parent()
            .unwrap_or(ContextPage::Settings(Page::default()));
        widget::column::with_capacity(2)
            .push(
                widget::row::with_capacity(2)
                    .push(named(
                        widget::button::custom(icon_cache_get("go-previous-symbolic", 16))
                            .on_press(Message::ContextPage(back))
                            .padding(8)
                            .class(style::Button::Icon),
                        fl!("settings-back"),
                    ))
                    .push(widget::text::title4(title))
                    .spacing(8)
                    .align_y(Alignment::Center),
            )
            .push(content)
            .spacing(16)
            .into()
    }

    fn appearance_page(&self) -> Vec<Element<'_, Message>> {
        let theme = AppTheme::ALL
            .iter()
            .position(|t| *t == self.config.app_theme)
            .unwrap_or(0);
        let dark = self
            .theme_names_dark
            .iter()
            .position(|name| name == &self.config.syntax_theme_dark);
        let light = self
            .theme_names_light
            .iter()
            .position(|name| name == &self.config.syntax_theme_light);
        let kind = self.config.color_scheme_kind(self.core.system_theme());
        let themed = self.config.uses_theme_colors();
        let mut colors = widget::settings::section()
            .title(fl!("settings-terminal-colors"))
            .add(
                widget::settings::item::builder(fl!("theme-colors"))
                    .description(fl!("theme-colors-description"))
                    .control(access::toggler(themed, Message::ThemeColors)),
            );
        // Only what has an effect: the desktop may switch between both.
        let both = self.config.app_theme == AppTheme::System;
        if !themed && (both || kind == ColorSchemeKind::Dark) {
            colors = colors.add(widget::settings::item::builder(fl!("syntax-dark")).control(
                access::dropdown(&self.theme_names_dark, dark, Length::Shrink, |index| {
                    Message::SyntaxTheme(ColorSchemeKind::Dark, index)
                }),
            ));
        }
        if !themed && (both || kind == ColorSchemeKind::Light) {
            colors = colors.add(
                widget::settings::item::builder(fl!("syntax-light")).control(access::dropdown(
                    &self.theme_names_light,
                    light,
                    Length::Shrink,
                    |index| Message::SyntaxTheme(ColorSchemeKind::Light, index),
                )),
            );
        }
        // With the desktop's frosted glass, the desktop sets the opacity.
        if !self.core.system_theme().transparent {
            let transparency = 100 - self.config.opacity.min(100);
            colors = colors.add(
                widget::settings::item::builder(fl!("transparency"))
                    .description(fl!("transparency-description"))
                    .control(
                        widget::row::with_capacity(2)
                            .push(
                                // Fixed: the row must not move while dragging.
                                widget::text::body(format!("{transparency}%"))
                                    .width(Length::Fixed(40.0))
                                    .align_x(Alignment::End),
                            )
                            .push(access(
                                widget::slider(0..=100, transparency, |value| {
                                    Message::Opacity(100 - value)
                                })
                                .width(Length::Fixed(140.0)),
                                Kind::Slider,
                            ))
                            .spacing(8)
                            .align_y(Alignment::Center),
                    ),
            );
            let blur = widget::settings::item::builder(fl!("blur"));
            colors = colors.add(if self.can_blur {
                blur.description(fl!("blur-description"))
                    .control(access::toggler(self.config.blur, Message::Blur))
            } else {
                blur.description(fl!("blur-unsupported"))
                    .control(widget::toggler(false))
            });
        }
        let mut page = vec![
            widget::settings::section()
                .title(fl!("settings-interface"))
                .add(
                    widget::settings::item::builder(fl!("theme")).control(access::dropdown(
                        &self.app_themes,
                        Some(theme),
                        Length::Shrink,
                        |index| {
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
                    widget::settings::item::builder(fl!("density"))
                        .description(fl!("density-description"))
                        .control(access::dropdown(
                            &self.densities,
                            Some(match self.config.density {
                                Density::Compact => 0,
                                Density::Standard => 1,
                                Density::Spacious => 2,
                            }),
                            Length::Shrink,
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
                    widget::settings::item::builder(fl!("show-headerbar"))
                        .description(fl!("show-header-description"))
                        .control(access::toggler(
                            self.config.show_headerbar,
                            Message::ShowHeaderBar,
                        )),
                )
                .into(),
            colors.into(),
        ];
        if !themed {
            page.push(open_page(
                fl!("settings-manage-schemes"),
                ContextPage::ColorSchemes(kind),
            ));
        }
        page
    }

    fn terminal_page(&self) -> Vec<Element<'_, Message>> {
        let font = {
            let mut font_system = font_system().write().unwrap();
            let current = font_system.raw().db().family_name(&Family::Monospace);
            self.font_names.iter().position(|name| name == current)
        };
        let size = self
            .font_sizes
            .iter()
            .position(|size| size == &self.config.font_size);
        let zoom = self
            .zoom_steps
            .iter()
            .position(|step| step == &self.config.font_size_zoom_step_mul_100);
        let behavior = widget::settings::section()
            .title(fl!("settings-behavior"))
            .add(
                widget::settings::item::builder(fl!("settings-scrollback"))
                    .description(fl!("settings-scrollback-description"))
                    .control(access::dropdown(
                        config::SCROLLBACK
                            .map(|lines| fl!("settings-scrollback-value", lines = grouped(lines)))
                            .to_vec(),
                        config::SCROLLBACK
                            .iter()
                            .position(|lines| *lines == self.config.scrollback),
                        Length::Shrink,
                        Message::Scrollback,
                    )),
            )
            .add(
                widget::settings::item::builder(fl!("tab-new-inherit-working-directory"))
                    .description(fl!("tab-new-inherit-working-directory-description"))
                    .control(access::toggler(
                        self.config.tab_new_inherit_working_directory,
                        Message::TabNewInheritWorkingDirectory,
                    )),
            )
            .add(
                widget::settings::item::builder(fl!("paste-confirm"))
                    .description(fl!("paste-confirm-description"))
                    .control(
                        widget::toggler(self.config.paste_confirm).on_toggle(Message::PasteConfirm),
                    ),
            );
        vec![
            widget::settings::section()
                .title(fl!("font"))
                .add(
                    widget::settings::item::builder(fl!("default-font")).control(access::dropdown(
                        &self.font_names,
                        font,
                        Length::Shrink,
                        Message::DefaultFont,
                    )),
                )
                .add(
                    widget::settings::item::builder(fl!("default-font-size")).control(
                        access::dropdown(
                            &self.font_size_names,
                            size,
                            Length::Shrink,
                            Message::DefaultFontSize,
                        ),
                    ),
                )
                .add(
                    widget::settings::item::builder(fl!("default-zoom-step")).control(
                        access::dropdown(
                            &self.zoom_step_names,
                            zoom,
                            Length::Shrink,
                            Message::DefaultZoomStep,
                        ),
                    ),
                )
                .into(),
            behavior.into(),
            widget::settings::section()
                .title(fl!("splits"))
                .add(
                    widget::settings::item::builder(fl!("focus-follow-mouse"))
                        .description(fl!("settings-focus-follow-description"))
                        .control(access::toggler(
                            self.config.focus_follow_mouse,
                            Message::FocusFollowMouse,
                        )),
                )
                .add(
                    widget::settings::item::builder(fl!("show-pane-borders")).control(
                        access::toggler(self.config.show_pane_borders, Message::ShowPaneBorders),
                    ),
                )
                .into(),
        ]
    }

    fn ssh_page(&self) -> Vec<Element<'_, Message>> {
        let mut page = vec![
            widget::settings::section()
                .title(fl!("tunnels-title"))
                .add(
                    widget::settings::item::builder(fl!("settings-tunnel-timeout"))
                        .description(fl!("settings-tunnel-timeout-description"))
                        .control(access::dropdown(
                            config::TUNNEL_TIMEOUT
                                .map(|s| fl!("settings-seconds", seconds = s))
                                .to_vec(),
                            config::TUNNEL_TIMEOUT
                                .iter()
                                .position(|s| *s == self.config.tunnel_timeout),
                            Length::Shrink,
                            Message::TunnelTimeout,
                        )),
                )
                .into(),
        ];
        #[cfg(feature = "password_manager")]
        page.push(
            widget::settings::section()
                .title(fl!("passwords-title"))
                .add(
                    widget::settings::item::builder(fl!("settings-passwords"))
                        .description(fl!("settings-passwords-description"))
                        .control(open_page(
                            fl!("settings-manage"),
                            ContextPage::PasswordManager,
                        )),
                )
                .into(),
        );
        page.push(muted(fl!("settings-ssh-note")));
        page
    }

    fn files_page(&self) -> Vec<Element<'_, Message>> {
        let chosen = !self.config.download_dir.is_empty();
        let missing = chosen && !std::path::Path::new(&self.config.download_dir).is_dir();
        let directory = if chosen {
            widget::text::monotext(self.config.download_dir.clone())
        } else {
            widget::text::body(fl!("settings-downloads-default"))
        };
        let mut buttons = widget::row::with_capacity(2).spacing(8);
        if chosen {
            buttons = buttons.push(
                widget::button::text(fl!("settings-use-default"))
                    .on_press(Message::DownloadDir(None)),
            );
        }
        buttons = buttons.push(
            widget::button::standard(fl!("settings-choose")).on_press(Message::PickDownloadDir),
        );
        let mut downloads = widget::column::with_capacity(4)
            .push(widget::text::body(fl!("settings-downloads")))
            .push(widget::text::caption(fl!("settings-downloads-description")))
            .push(
                widget::row::with_capacity(2)
                    .push(directory.width(Length::Fill))
                    .push(buttons)
                    .spacing(12)
                    .align_y(Alignment::Center),
            )
            .spacing(4);
        if missing {
            downloads = downloads.push(
                widget::text::caption(fl!("settings-downloads-missing"))
                    .class(cosmic::theme::Text::Color(design::error_text())),
            );
        }
        vec![
            widget::settings::section()
                .title(fl!("settings-file-manager"))
                .add(
                    widget::settings::item::builder(fl!("files-position"))
                        .description(fl!("files-position-description"))
                        .control(access::toggler(
                            self.config.files_right,
                            Message::FilesRight,
                        )),
                )
                .into(),
            widget::settings::section()
                .title(fl!("settings-transfers"))
                .add(downloads)
                .add(
                    widget::settings::item::builder(fl!("settings-parallel"))
                        .description(fl!("settings-parallel-description"))
                        .control(access::dropdown(
                            config::SFTP_PARALLEL.map(|n| n.to_string()).to_vec(),
                            config::SFTP_PARALLEL
                                .iter()
                                .position(|n| *n == self.config.sftp_parallel),
                            Length::Shrink,
                            Message::SftpParallel,
                        )),
                )
                .into(),
        ]
    }

    fn shortcuts_page(&self) -> Vec<Element<'_, Message>> {
        let matches = |texts: &[&str]| {
            self.shortcut_search_regex
                .as_ref()
                .is_none_or(|regex| texts.iter().any(|text| regex.is_match(text)))
        };
        let mut search = widget::row::with_capacity(2)
            .push(
                widget::text_input::search_input(
                    fl!("settings-shortcut-search"),
                    &self.shortcut_search_value,
                )
                .id(self.shortcut_search_id.clone())
                .on_input(Message::ShortcutSearch)
                .width(Length::Fill),
            )
            .spacing(8)
            .align_y(Alignment::Center);
        if !self.shortcuts_config.custom.0.is_empty() {
            search = search.push(
                widget::button::text(fl!("settings-shortcuts-restore"))
                    .on_press(Message::AskRestore(Restore::Shortcuts)),
            );
        }
        let mut page: Vec<Element<'_, Message>> = vec![search.into()];

        for group in shortcuts::shortcut_groups() {
            let mut section = widget::settings::section().title(group.title);
            let mut found = false;
            for action in group.actions {
                let label = shortcuts::action_label(action);
                let (bindings, changed) = self.shortcuts_config.bindings_for_action(action);
                let displays: Vec<String> = bindings
                    .iter()
                    .map(|b| shortcuts::binding_display(&b.binding))
                    .collect();
                let mut texts: Vec<&str> = displays.iter().map(String::as_str).collect();
                texts.push(&label);
                if !matches(&texts) {
                    continue;
                }
                found = true;
                section = section.add(self.shortcut_row(action, label, bindings, changed));
            }
            if found {
                page.push(section.into());
            }
        }

        let mut fixed = widget::settings::section().title(fl!("settings-shortcuts-fixed"));
        let mut found = false;
        for shortcut in shortcuts::fixed_shortcuts() {
            let keys = shortcut.display();
            if !matches(&[&shortcut.label, &keys, &shortcut.context]) {
                continue;
            }
            found = true;
            fixed = fixed.add(
                widget::settings::item::builder(shortcut.label)
                    .description(shortcut.context)
                    .control(
                        widget::row::with_capacity(2)
                            .push(widget::text::body(keys))
                            .push(
                                crate::icon_cache::from_name("changes-prevent-symbolic")
                                    .size(14)
                                    .icon()
                                    .opacity(0.7),
                            )
                            .spacing(8)
                            .align_y(Alignment::Center),
                    ),
            );
        }
        if found {
            page.push(fixed.into());
            page.push(muted(fl!("settings-shortcuts-fixed-note")));
        }
        if page.len() == 1 {
            page.push(muted(fl!("settings-shortcuts-none")));
        }
        page
    }

    /// An action, its key combinations, and the capture of another one.
    fn shortcut_row(
        &self,
        action: shortcuts::KeyBindAction,
        label: String,
        bindings: Vec<shortcuts::ResolvedBinding>,
        changed: bool,
    ) -> Element<'_, Message> {
        let icon = |name: &'static str, message: Message, label: String| {
            named(
                widget::button::custom(icon_cache_get(name, 16))
                    .class(style::Button::Icon)
                    .on_press(message),
                label,
            )
        };
        let mut keys = widget::column::with_capacity(bindings.len().max(1)).align_x(Alignment::End);
        if bindings.is_empty() {
            keys = keys.push(muted(fl!("no-shortcuts")));
        }
        for resolved in bindings {
            keys = keys.push(
                widget::row::with_capacity(2)
                    .push(widget::text::body(shortcuts::binding_display(
                        &resolved.binding,
                    )))
                    .push(icon(
                        "edit-delete-symbolic",
                        Message::ShortcutRemove(resolved.binding, resolved.source),
                        fl!("shortcut-remove"),
                    ))
                    .spacing(4)
                    .align_y(Alignment::Center),
            );
        }
        let mut row = widget::row::with_capacity(4)
            .push(widget::text::body(label).width(Length::Fill))
            .push(keys)
            .spacing(4)
            .align_y(Alignment::Center);
        if changed {
            row = row.push(icon(
                "edit-undo-symbolic",
                Message::ShortcutReset(action),
                fl!("reset-to-default"),
            ));
        }
        row = row.push(icon(
            "list-add-symbolic",
            Message::ShortcutCaptureStart(action),
            fl!("add-another-keybinding"),
        ));
        let mut column = widget::column::with_capacity(3).push(row).spacing(4);
        if self.shortcut_capture == Some(action) {
            column = column.push(
                widget::row::with_capacity(2)
                    .push(
                        widget::text::body(fl!("shortcut-capture-hint"))
                            .class(cosmic::theme::Text::Accent)
                            .width(Length::Fill),
                    )
                    .push(
                        widget::button::text(fl!("cancel"))
                            .on_press(Message::ShortcutCaptureCancel),
                    )
                    .align_y(Alignment::Center),
            );
            if let Some(error) = &self.shortcut_error {
                column = column.push(
                    widget::text::caption(error.clone())
                        .class(cosmic::theme::Text::Color(design::error_text())),
                );
            }
        }
        column.into()
    }

    fn privacy_page(&self) -> Vec<Element<'_, Message>> {
        vec![
            widget::settings::section()
                .title(fl!("settings-history"))
                .add(
                    widget::settings::item::builder(fl!("settings-history-record"))
                        .description(fl!("settings-history-record-description"))
                        .control(access::toggler(
                            self.config.command_history,
                            Message::CommandHistory,
                        )),
                )
                .add(
                    widget::settings::item::builder(fl!("settings-history-days"))
                        .description(fl!("settings-history-days-description"))
                        .control(access::dropdown(
                            config::HISTORY_DAYS
                                .map(|days| fl!("settings-history-days-value", days = days))
                                .to_vec(),
                            config::HISTORY_DAYS
                                .iter()
                                .position(|d| *d == self.config.command_history_days),
                            Length::Shrink,
                            Message::CommandHistoryDays,
                        )),
                )
                .add(
                    widget::settings::item::builder(fl!("settings-history-entries")).control(
                        access::dropdown(
                            config::HISTORY_ENTRIES.map(|n| n.to_string()).to_vec(),
                            config::HISTORY_ENTRIES
                                .iter()
                                .position(|n| *n == self.config.command_history_entries),
                            Length::Shrink,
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
                )
                .into(),
            muted(fl!("settings-privacy-note")),
        ]
    }

    fn advanced_page(&self) -> Vec<Element<'_, Message>> {
        let weight = |value: u16| self.curr_font_weights.iter().position(|w| *w == value);
        let stretch = self
            .curr_font_stretches
            .iter()
            .position(|s| s == &self.config.typed_font_stretch());
        vec![
            widget::settings::section()
                .title(fl!("profiles"))
                .add(
                    widget::settings::item::builder(fl!("settings-profiles"))
                        .description(fl!("settings-profiles-description"))
                        .control(open_page(fl!("settings-manage"), ContextPage::Profiles)),
                )
                .into(),
            widget::settings::section()
                .title(fl!("advanced-font-settings"))
                .add(
                    widget::settings::item::builder(fl!("default-font-stretch")).control(
                        access::dropdown(
                            &self.curr_font_stretch_names,
                            stretch,
                            Length::Shrink,
                            Message::DefaultFontStretch,
                        ),
                    ),
                )
                .add(
                    widget::settings::item::builder(fl!("default-font-weight")).control(
                        access::dropdown(
                            &self.curr_font_weight_names,
                            weight(self.config.font_weight),
                            Length::Shrink,
                            Message::DefaultFontWeight,
                        ),
                    ),
                )
                .add(
                    widget::settings::item::builder(fl!("default-dim-font-weight")).control(
                        access::dropdown(
                            &self.curr_font_weight_names,
                            weight(self.config.dim_font_weight),
                            Length::Shrink,
                            Message::DefaultDimFontWeight,
                        ),
                    ),
                )
                .add(
                    widget::settings::item::builder(fl!("default-bold-font-weight")).control(
                        access::dropdown(
                            &self.curr_font_weight_names,
                            weight(self.config.bold_font_weight),
                            Length::Shrink,
                            Message::DefaultBoldFontWeight,
                        ),
                    ),
                )
                .add(
                    widget::settings::item::builder(fl!("use-bright-bold")).control(
                        access::toggler(self.config.use_bright_bold, Message::UseBrightBold),
                    ),
                )
                .into(),
            widget::settings::section()
                .title(fl!("settings-graphics"))
                .add(
                    widget::settings::item::builder(fl!("settings-use-gpu"))
                        .description(fl!("settings-use-gpu-description"))
                        .control(access::toggler(!self.config.software_rendering, |on| {
                            Message::SoftwareRendering(!on)
                        })),
                )
                .into(),
            widget::settings::section()
                .title(fl!("settings-restore"))
                .add(
                    widget::settings::item::builder(fl!("settings-restore-preferences"))
                        .description(fl!("settings-restore-description"))
                        .control(
                            widget::button::standard(fl!("settings-restore-action"))
                                .on_press(Message::AskRestore(Restore::Preferences)),
                        ),
                )
                .into(),
        ]
    }

    pub(super) fn restore_dialog(&self, what: Restore) -> Element<'_, Message> {
        let (title, body, confirm) = match what {
            Restore::Preferences => (
                fl!("settings-restore-title"),
                fl!("settings-restore-body"),
                fl!("settings-restore-confirm"),
            ),
            Restore::Shortcuts => (
                fl!("settings-shortcuts-restore-title"),
                fl!("settings-shortcuts-restore-body"),
                fl!("settings-shortcuts-restore"),
            ),
        };
        widget::dialog()
            .title(title)
            .body(body)
            .secondary_action(
                widget::button::standard(fl!("cancel")).on_press(Message::RestoreCancel),
            )
            .primary_action(widget::button::suggested(confirm).on_press(Message::RestoreConfirm))
            .into()
    }
}

/// `100000` as `100 000`, readable in every language.
fn grouped(value: u32) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + 2);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn thousands_are_grouped() {
        assert_eq!(super::grouped(1_000), "1\u{202f}000");
        assert_eq!(super::grouped(100_000), "100\u{202f}000");
    }
}
