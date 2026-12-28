// SPDX-License-Identifier: GPL-3.0-only

//! Rows, sections and keyboard steps shared by the side panel trees
//! (sessions and saved commands).

use crate::{access::with_menu_key, design};
use cosmic::{
    Element,
    iced::{Alignment, Length, widget::text::Wrapping, window},
    widget,
};
use std::collections::HashSet;

/// Tree sections the user can collapse.
pub const SECTION_FAVORITES: &str = "favorites";
pub const SECTION_RECENT: &str = "recent";
pub const SECTION_ALL: &str = "all";
/// Two clicks on the same row within this time open it.
pub const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(400);

/// Keys a tree handles while it has keyboard focus.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Enter,
    Rename,
}

/// A visible tree item: the same entry can appear in several sections.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cursor {
    pub section: &'static str,
    pub folder: bool,
    pub id: String,
}

/// What a navigation key does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    Stay,
    /// Highlight the item with this index.
    Move(usize),
    /// Expand or collapse the highlighted folder.
    Toggle,
    /// Open the highlighted entry.
    Open,
    Rename,
}

/// Applies a key to the visible `items`. `parent` gives the folder that holds
/// an item.
pub fn step(
    nav: Nav,
    items: &[Cursor],
    cursor: Option<&Cursor>,
    expanded: &HashSet<String>,
    parent: impl Fn(&Cursor) -> Option<String>,
) -> Step {
    if items.is_empty() {
        return Step::Stay;
    }
    let last = items.len() - 1;
    let Some(i) = cursor.and_then(|c| items.iter().position(|item| item == c)) else {
        // Nothing highlighted yet: any key starts at the top.
        return Step::Move(0);
    };
    let item = &items[i];
    let open = item.folder && expanded.contains(&item.id);
    match nav {
        Nav::Home => Step::Move(0),
        Nav::End => Step::Move(last),
        Nav::Down => Step::Move((i + 1).min(last)),
        Nav::Up => Step::Move(i.saturating_sub(1)),
        Nav::Right if item.folder && !open => Step::Toggle,
        Nav::Right if item.folder => Step::Move((i + 1).min(last)),
        Nav::Right => Step::Stay,
        Nav::Left if open => Step::Toggle,
        Nav::Left => parent(item)
            .and_then(|parent| items.iter().position(|c| c.folder && c.id == parent))
            .map_or(Step::Stay, Step::Move),
        Nav::Enter if item.folder => Step::Toggle,
        Nav::Enter => Step::Open,
        Nav::Rename => Step::Rename,
    }
}

/// Scroll position that shows visible item `index` below `headers` section
/// headers, or `None` when it is already in the `(offset, height)` viewport.
/// Row height follows the density.
pub fn scroll_offset(index: usize, headers: usize, (offset, height): (f32, f32)) -> Option<f32> {
    let spacing = cosmic::theme::active().cosmic().spacing;
    let row = 2.0 * f32::from((spacing.space_xxs / 2).saturating_sub(1)) + 22.0;
    let top = index as f32 * row + headers as f32 * 26.0;
    if top < offset {
        Some(top)
    } else if height > 0.0 && top + row > offset + height {
        Some(top + row - height)
    } else {
        None
    }
}

/// Characters that fit in a panel `width` wide, next to the icons at this
/// depth, with `trailing` pixels of badges. Approximate (no text measuring API
/// is used): the UI font averages under 8 px per character at 14 px.
pub fn fit(width: f32, depth: usize, trailing: f32) -> usize {
    // Panel and row padding, chevron and type icons with their spacing.
    let used = 26.0 + 12.0 + indent(width) * depth as f32 + 16.0 + 16.0 + 12.0 + trailing;
    (((width - used) / 8.8).floor() as usize).max(4)
}

/// Indentation per tree level: narrower panels indent less so deep trees keep
/// room for names.
fn indent(width: f32) -> f32 {
    if width < 230.0 {
        8.0
    } else if width < 280.0 {
        10.0
    } else {
        12.0
    }
}

/// Collapsible section header: chevron, small caps label and count.
pub fn section<'a, M: Clone + 'static>(
    label: &str,
    count: usize,
    collapsed: bool,
    on_press: M,
) -> Element<'a, M> {
    let row = widget::row::with_capacity(3)
        .push(
            crate::icon_cache::from_name(chevron(!collapsed))
                .size(12)
                .icon()
                .opacity(0.7),
        )
        .push(
            widget::text::caption_heading(label.to_uppercase())
                .class(cosmic::theme::Text::Color(muted_color()))
                .width(Length::Fill),
        )
        .push(
            widget::text::caption(count.to_string())
                .class(cosmic::theme::Text::Color(muted_color())),
        )
        .spacing(6)
        .align_y(Alignment::Center);
    widget::button::custom(row)
        .on_press(on_press)
        .class(design::list_row(false))
        .padding([6, 6, 2, 6])
        .width(Length::Fill)
        .into()
}

/// Content of a folder row, and whether its name was cut.
pub fn folder_content<'a, M: 'static>(
    name: &str,
    depth: usize,
    expanded: bool,
    count: usize,
    width: f32,
    selected: bool,
) -> (Element<'a, M>, bool) {
    let count = count.to_string();
    let shown = design::truncate_middle(name, fit(width, depth, 6.0 + 8.0 * count.len() as f32));
    let cut = shown.is_some();
    let row = widget::row::with_capacity(4)
        .push(muted_icon(chevron(expanded)))
        .push(muted_icon(if expanded {
            "folder-open-symbolic"
        } else {
            "folder-symbolic"
        }))
        .push(name_label(
            shown.unwrap_or_else(|| name.to_string()),
            selected,
        ))
        .push(widget::text::caption(count))
        .spacing(6)
        .align_y(Alignment::Center);
    (row.into(), cut)
}

/// How a row is placed and highlighted.
pub struct RowStyle {
    pub depth: usize,
    pub selected: bool,
    /// The list has the keyboard, so its selected row answers to it.
    pub keyboard: bool,
    /// Current panel width.
    pub width: f32,
    pub window_id: Option<window::Id>,
}

/// A tree row with its tooltip and context menu.
pub fn item<'a, M: Clone + 'static>(
    content: Element<'a, M>,
    tooltip: Option<String>,
    style: RowStyle,
    on_press: M,
    menu: Vec<MenuEntry<M>>,
    surface: fn(cosmic::surface::Action<M>) -> M,
    actions: fn(Option<widget::Id>, Vec<(String, M)>) -> M,
) -> Element<'a, M> {
    let spacing = cosmic::theme::active().cosmic().spacing;
    let button = widget::button::custom(content)
        .on_press(on_press)
        .class(design::list_row(style.selected))
        // 24 / 28 / 34 px rows in compact / standard / spacious density.
        .padding([
            (spacing.space_xxs / 2).saturating_sub(1),
            8,
            (spacing.space_xxs / 2).saturating_sub(1),
            4 + indent(style.width) as u16 * style.depth as u16,
        ])
        .width(Length::Fill);
    // Truncated names show in full on hover.
    let button: Element<'a, M> = match tooltip {
        Some(text) => widget::tooltip(
            button,
            widget::text::body(text),
            widget::tooltip::Position::Right,
        )
        .into(),
        None => button.into(),
    };
    with_menu(
        button,
        style.selected && style.keyboard,
        menu,
        style.window_id,
        surface,
        actions,
    )
}

/// Icon, label and message; `None` is a separator.
pub type MenuEntry<M> = Option<(&'static str, String, M)>;

/// `content` with a right-click menu; `None` entries are separators.
pub fn with_menu<'a, M: Clone + 'static>(
    content: Element<'a, M>,
    highlighted: bool,
    menu: Vec<MenuEntry<M>>,
    window_id: Option<window::Id>,
    surface: fn(cosmic::surface::Action<M>) -> M,
    actions: fn(Option<widget::Id>, Vec<(String, M)>) -> M,
) -> Element<'a, M> {
    let by_key: Vec<_> = menu
        .iter()
        .flatten()
        .map(|(_, label, message)| (label.clone(), message.clone()))
        .collect();
    let last = menu.len().saturating_sub(1);
    let items = menu
        .into_iter()
        .enumerate()
        .filter_map(|(i, entry)| match entry {
            Some((icon, label, message)) => Some(widget::menu::Tree::new(Element::from(
                widget::menu::menu_button(vec![
                    crate::icon_cache::from_name(icon)
                        .size(16)
                        .icon()
                        .opacity(0.7)
                        .into(),
                    widget::Space::new().width(8).height(1).into(),
                    widget::text(label).into(),
                ])
                .on_press(message),
            ))),
            None if i != 0 && i != last => Some(widget::menu::Tree::new(Element::from(
                widget::divider::horizontal::light(),
            ))),
            None => None,
        })
        .collect();
    let mut context = widget::context_menu(content, Some(items))
        .item_width(widget::menu::ItemWidth::Uniform(240))
        .on_surface_action(surface);
    if let Some(window_id) = window_id {
        context = context.window_id(window_id);
    }
    with_menu_key(highlighted, context, move |row| {
        actions(row, by_key.clone())
    })
    .into()
}

pub fn muted_icon<'a, M: 'static>(name: &'static str) -> Element<'a, M> {
    crate::icon_cache::from_name(name)
        .size(16)
        .icon()
        .opacity(0.7)
        .into()
}

pub fn muted_color() -> cosmic::iced::Color {
    let theme = cosmic::theme::active();
    cosmic::iced::Color::from(theme.cosmic().primary(false).on).scale_alpha(0.68)
}

/// A row's name: one line, clipped to its column so it can never run into
/// the badges even when the width estimate is off.
pub fn name_label<'a, M: 'static>(text: String, selected: bool) -> Element<'a, M> {
    let label = widget::text::body(text).wrapping(Wrapping::None);
    let label = if selected {
        label.font(cosmic::font::semibold())
    } else {
        label
    };
    widget::container(label)
        .width(Length::Fill)
        .clip(true)
        .into()
}

pub fn chevron(expanded: bool) -> &'static str {
    if expanded {
        "pan-down-symbolic"
    } else {
        "pan-end-symbolic"
    }
}

/// Icon-only action with a tooltip.
pub fn icon_action<'a, M: Clone + 'static>(
    icon: &'static str,
    tooltip: String,
    message: M,
) -> Element<'a, M> {
    widget::tooltip(
        widget::button::icon(crate::icon_cache::from_name(icon).size(16))
            .on_press(message)
            .padding(6),
        widget::text::caption(tooltip),
        widget::tooltip::Position::Bottom,
    )
    .into()
}

pub fn empty_state<'a, M: 'static>(icon: &'static str, text: String) -> Element<'a, M> {
    widget::column::with_capacity(2)
        .push(crate::icon_cache::from_name(icon).size(32))
        .push(
            widget::text::caption(text)
                .align_x(cosmic::iced::alignment::Horizontal::Center)
                .width(Length::Fill),
        )
        .spacing(8)
        .align_x(Alignment::Center)
        .padding([24, 8])
        .width(Length::Fill)
        .into()
}
