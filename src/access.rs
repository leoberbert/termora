// SPDX-License-Identifier: GPL-3.0-only

//! Keyboard focus for controls the toolkit leaves out.
//!
//! Switches, check boxes, radio buttons, sliders and drop-down lists cannot
//! take the keyboard focus in libcosmic. [`Access`] wraps such a control,
//! draws the focus ring and turns keys into what a click would do. It also
//! gives rows a menu key and dialogs their first focus. Everything else goes
//! to the wrapped control unchanged.
//!
//! Nothing here speaks to screen readers: libcosmic builds accessibility
//! nodes but never hands them to the platform.

use cosmic::{
    Element, Renderer, Theme,
    iced::{
        Border, Color, Length, Rectangle, Size, Vector,
        advanced::{
            Clipboard, Layout, Shell, Widget, layout, overlay,
            renderer::{self, Renderer as _},
            widget::{
                Id, Operation, Tree,
                operation::{Focusable, Outcome, Scrollable, scrollable::AbsoluteOffset},
                tree::{State as TreeState, Tag},
            },
        },
        event::Event,
        keyboard::{self, Key, key::Named},
        mouse,
    },
    widget,
};
use std::borrow::Cow;

/// How the keyboard drives the control.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// Enter and space click it.
    Click,
    /// The arrows go to the control as if the pointer were over it.
    Slider,
    /// The arrows take the previous or next choice.
    Choice,
    /// A row with a context menu, which the Menu key shows as a dialog.
    Menu,
    /// The content of a modal dialog. The text tells dialogs apart, so one
    /// that replaces another does not inherit which button had the focus.
    Dialog(&'static str),
}

/// Moves the focus to the next or previous control, passing over `skip`: a
/// terminal takes Tab for itself, so whatever comes after it would be out of
/// reach.
pub struct TabStep {
    skip: Vec<Id>,
    back: bool,
    seen: usize,
    focused: Option<usize>,
    target: Option<usize>,
    /// What must be visible: the control focused in this pass.
    reveal: Option<Rectangle>,
    /// Whether the last container visited holds it.
    inside: bool,
    /// Goes to this control instead of the next one.
    only: Option<Id>,
}

impl TabStep {
    /// Focuses one control and scrolls the lists around it to show it.
    pub fn to(id: Id) -> Self {
        Self {
            only: Some(id),
            ..Self::new(Vec::new(), false)
        }
    }

    pub fn new(skip: Vec<Id>, back: bool) -> Self {
        Self {
            skip,
            back,
            seen: 0,
            focused: None,
            target: None,
            reveal: None,
            inside: false,
            only: None,
        }
    }
}

/// How far a list scrolled by `offset` must move to show all of `target`.
fn scroll_needed(target: Rectangle, list: Rectangle, offset: f32) -> f32 {
    // Keeps the focus ring off the edge.
    const MARGIN: f32 = 6.0;
    let above = target.y - MARGIN - (list.y + offset);
    let below = target.y + target.height + MARGIN - (list.y + offset + list.height);
    if above < 0.0 {
        above
    } else {
        // A target taller than the list shows its top.
        below.clamp(0.0, above)
    }
}

/// The control to focus among `total`, wrapping around at the ends.
fn tab_target(focused: Option<usize>, total: usize, back: bool) -> Option<usize> {
    let last = total.checked_sub(1)?;
    Some(match (focused, back) {
        (None | Some(0), true) => last,
        (Some(index), true) => index - 1,
        (Some(index), false) if index < last => index + 1,
        (_, false) => 0,
    })
}

impl<T: 'static> Operation<T> for TabStep {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        let before = self.reveal.is_some();
        operate(self);
        self.inside = !before && self.reveal.is_some();
    }

    // Called right after the traversal of its content.
    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if let Some(target) = self.reveal.filter(|_| self.inside) {
            let y = scroll_needed(target, bounds, translation.y);
            if y != 0.0 {
                state.scroll_by(AbsoluteOffset { x: 0.0, y }, bounds, content_bounds);
            }
            // Around it, another list would have to show this one.
            self.reveal = Some(bounds);
        }
    }

    fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if id.is_some_and(|id| self.skip.contains(id)) {
            return;
        }
        if self.only.is_some() {
            if id == self.only.as_ref() {
                state.focus();
                self.reveal = Some(bounds);
            } else {
                state.unfocus();
            }
            return;
        }
        match self.target {
            Some(target) if target == self.seen => {
                state.focus();
                self.reveal = Some(bounds);
            }
            Some(_) => state.unfocus(),
            None if state.is_focused() => self.focused = Some(self.seen),
            None => {}
        }
        self.seen += 1;
    }

    fn finish(&self) -> Outcome<T> {
        // With `only`, nothing is counted and there is no second pass.
        match tab_target(self.focused, self.seen, self.back) {
            Some(target) if self.target.is_none() => Outcome::Chain(Box::new(Self {
                target: Some(target),
                ..Self::new(self.skip.clone(), self.back)
            })),
            _ => Outcome::None,
        }
    }
}

/// Whether this control has the keyboard focus.
#[derive(Default)]
struct Focus(bool);

/// The dialog that was last given the focus.
#[derive(Default)]
struct Shown(&'static str);

/// What to do with the focus of everything inside a control.
#[derive(Clone, Copy, PartialEq)]
enum Visit {
    Find,
    First,
}

/// The last field is the control found or, for [`Visit::First`], the only
/// one that will do.
struct Visitor(Visit, bool, Option<Id>);

impl Operation for Visitor {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        match self.0 {
            Visit::Find if state.is_focused() => {
                self.1 = true;
                self.2 = id.cloned();
            }
            Visit::Find => {}
            Visit::First if self.1 || (self.2.is_some() && self.2.as_ref() != id) => {
                state.unfocus();
            }
            Visit::First => {
                state.focus();
                self.1 = true;
            }
        }
    }
}

impl Focusable for Focus {
    fn is_focused(&self) -> bool {
        self.0
    }
    fn focus(&mut self) {
        self.0 = true;
    }
    fn unfocus(&mut self) {
        self.0 = false;
    }
}

pub struct Access<'a, Message> {
    content: Element<'a, Message>,
    id: Id,
    kind: Kind,
    /// Choices before and after the current one, taken with the arrow keys.
    previous: Option<Message>,
    next: Option<Message>,
    /// The row the arrow keys are on.
    highlighted: bool,
    /// Asks for the context menu of the row, given its control if focused.
    menu: Option<Box<dyn Fn(Option<Id>) -> Message + 'a>>,
    /// Where a dialog starts, when not at its first control.
    first: Option<Id>,
}

/// Lets the keyboard drive `content` as `kind`.
pub fn access<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    kind: Kind,
) -> Access<'a, Message> {
    Access {
        content: content.into(),
        id: Id::unique(),
        kind,
        previous: None,
        next: None,
        highlighted: false,
        menu: None,
        first: None,
    }
}

/// The content of a modal dialog, which starts at `first` if it is there.
pub fn dialog<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    name: &'static str,
    first: Option<Id>,
) -> Access<'a, Message> {
    Access {
        first,
        ..access(content, Kind::Dialog(name))
    }
}

/// A switch that can be focused and turned with the keyboard.
pub fn toggler<'a, Message: Clone + 'static>(
    on: bool,
    message: impl Fn(bool) -> Message + 'a,
) -> Access<'a, Message> {
    access(widget::toggler(on).on_toggle(message), Kind::Click)
}

/// A drop-down list that can be focused and changed with the arrow keys.
pub fn dropdown<'a, S, Message>(
    choices: impl Into<Cow<'a, [S]>>,
    selected: Option<usize>,
    width: Length,
    message: impl Fn(usize) -> Message + Send + Sync + 'static,
) -> Access<'a, Message>
where
    S: AsRef<str> + Clone + Send + Sync + 'static,
    Message: Clone + 'static,
{
    let choices = choices.into();
    let (previous, next) = neighbours(selected, choices.len());
    let (previous, next) = (previous.map(&message), next.map(&message));
    Access {
        previous,
        next,
        ..access(
            widget::dropdown(choices, selected, message).width(width),
            Kind::Choice,
        )
    }
}

/// A row whose context menu also opens with the Menu key or Shift+F10.
/// libcosmic menus cannot be walked with the keyboard, so `message` shows the
/// same actions in a dialog.
pub fn with_menu_key<'a, Message>(
    highlighted: bool,
    content: impl Into<Element<'a, Message>>,
    message: impl Fn(Option<Id>) -> Message + 'a,
) -> Access<'a, Message> {
    Access {
        highlighted,
        menu: Some(Box::new(message)),
        ..access(content, Kind::Menu)
    }
}

fn activates(key: &Key) -> bool {
    matches!(key.as_ref(), Key::Named(Named::Enter) | Key::Character(" "))
}

fn opens_menu(key: &Key, modifiers: keyboard::Modifiers) -> bool {
    match key {
        Key::Named(Named::ContextMenu) => modifiers.is_empty(),
        Key::Named(Named::F10) => modifiers == keyboard::Modifiers::SHIFT,
        _ => false,
    }
}

/// Choices around `selected`; with nothing selected, down takes the first.
fn neighbours(selected: Option<usize>, len: usize) -> (Option<usize>, Option<usize>) {
    match selected {
        Some(index) => (
            index.checked_sub(1),
            Some(index + 1).filter(|next| *next < len),
        ),
        None => (None, (len > 0).then_some(0)),
    }
}

impl<Message> Access<'_, Message> {
    /// Runs `visit` on everything inside; gives the control with the focus.
    fn visit(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        mut visitor: Visitor,
    ) -> Visitor {
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            inner(layout),
            renderer,
            &mut visitor,
        );
        visitor
    }

    /// Rows and dialogs only pass the focus on to what is inside.
    fn focusable(&self) -> bool {
        !matches!(self.kind, Kind::Menu | Kind::Dialog(_))
    }
}

fn inner(layout: Layout<'_>) -> Layout<'_> {
    layout
        .children()
        .next()
        .expect("the wrapper always lays out its content")
        .with_virtual_offset(layout.virtual_offset())
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Access<'_, Message> {
    fn tag(&self) -> Tag {
        match self.kind {
            Kind::Dialog(_) => Tag::of::<Shown>(),
            _ => Tag::of::<Focus>(),
        }
    }

    fn state(&self) -> TreeState {
        match self.kind {
            Kind::Dialog(_) => TreeState::new(Shown::default()),
            _ => TreeState::new(Focus::default()),
        }
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let node = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(node.size(), vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.focusable() {
            let focus = tree.state.downcast_mut::<Focus>();
            operation.focusable(Some(&self.id), layout.bounds(), focus);
        }
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            inner(layout),
            renderer,
            operation,
        );
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Kind::Dialog(name) = self.kind {
            if tree.state.downcast_ref::<Shown>().0 != name {
                tree.state.downcast_mut::<Shown>().0 = name;
                let first = Visitor(Visit::First, false, self.first.clone());
                if !self.visit(tree, layout, renderer, first).1 {
                    self.visit(tree, layout, renderer, Visitor(Visit::First, false, None));
                }
                shell.request_redraw();
            }
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                inner(layout),
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            // What is behind the dialog keeps its focus to get it back
            // later; it must not act on keys meant for the dialog.
            if let Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) = event
                && activates(key)
            {
                shell.capture_event();
                // libcosmic leaves a button pressed after Enter, and it would
                // swallow the next click. Away from it, a release does nothing
                // else.
                let mut none = Vec::new();
                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    &Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                    inner(layout),
                    mouse::Cursor::Unavailable,
                    renderer,
                    clipboard,
                    &mut Shell::new(&mut none),
                    viewport,
                );
            }
            return;
        }
        if matches!(self.kind, Kind::Menu)
            && let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event
            && opens_menu(key, *modifiers)
            && !shell.is_event_captured()
        {
            let find = Visitor(Visit::Find, false, None);
            let focused = self.visit(tree, layout, renderer, find).2;
            if let Some(menu) = &self.menu
                && (focused.is_some() || self.highlighted)
            {
                // The highlighted row leaves the key to a focused one.
                if focused.is_some() {
                    shell.capture_event();
                }
                shell.publish(menu(focused));
                return;
            }
        }
        let mut send = |event: &Event, cursor, shell: &mut Shell<'_, Message>| {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                inner(layout),
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        };
        let focus = tree.state.downcast_mut::<Focus>();
        if focus.0 && !shell.is_event_captured() {
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(_)) => {
                    focus.0 = false;
                    shell.request_redraw();
                }
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                    if modifiers.is_empty() =>
                {
                    let over = mouse::Cursor::Available(layout.bounds().center());
                    let step = match key {
                        Key::Named(Named::ArrowUp | Named::ArrowLeft) => Some(&self.previous),
                        Key::Named(Named::ArrowDown | Named::ArrowRight) => Some(&self.next),
                        _ => None,
                    };
                    match (step, key) {
                        (Some(step), _) if matches!(self.kind, Kind::Choice) => {
                            if let Some(message) = step.clone() {
                                shell.publish(message);
                            }
                            shell.capture_event();
                            return;
                        }
                        // A list opened with the keyboard could not be
                        // walked, so only the arrows change it.
                        (None, key)
                            if activates(key)
                                && !matches!(self.kind, Kind::Choice | Kind::Slider) =>
                        {
                            for event in [
                                mouse::Event::ButtonPressed(mouse::Button::Left),
                                mouse::Event::ButtonReleased(mouse::Button::Left),
                            ] {
                                send(&Event::Mouse(event), over, shell);
                            }
                            shell.capture_event();
                            return;
                        }
                        _ if matches!(self.kind, Kind::Slider) => {
                            send(event, over, shell);
                            return;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        send(event, cursor, shell);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            inner(layout),
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            inner(layout),
            cursor,
            viewport,
        );
        if self.focusable() && tree.state.downcast_ref::<Focus>().0 {
            let cosmic = theme.cosmic();
            let ring = layout.bounds().expand(3.0);
            renderer.with_layer(*viewport, |renderer| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: ring,
                        border: Border {
                            color: cosmic.accent.base.into(),
                            width: 2.0,
                            radius: cosmic.corner_radii.radius_s.into(),
                        },
                        ..Default::default()
                    },
                    Color::TRANSPARENT,
                );
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            inner(layout),
            renderer,
            viewport,
            translation,
        )
    }

    fn id(&self) -> Option<Id> {
        Some(self.id.clone())
    }

    fn set_id(&mut self, id: Id) {
        self.id = id;
    }
}

impl<'a, Message: Clone + 'a> From<Access<'a, Message>> for Element<'a, Message> {
    fn from(access: Access<'a, Message>) -> Self {
        Element::new(access)
    }
}

#[cfg(test)]
mod tests {
    use super::{neighbours, scroll_needed, tab_target};
    use cosmic::iced::{Point, Rectangle, Size};

    #[test]
    fn tab_wraps_around_in_both_directions() {
        assert_eq!(tab_target(None, 3, false), Some(0));
        assert_eq!(tab_target(Some(0), 3, false), Some(1));
        assert_eq!(tab_target(Some(2), 3, false), Some(0));
        assert_eq!(tab_target(None, 3, true), Some(2));
        assert_eq!(tab_target(Some(0), 3, true), Some(2));
        assert_eq!(tab_target(Some(2), 3, true), Some(1));
        assert_eq!(tab_target(Some(0), 1, false), Some(0));
        assert_eq!(tab_target(None, 0, false), None);
    }

    #[test]
    fn a_list_scrolls_only_as_far_as_the_focus_needs() {
        let area = |y, height| Rectangle::new(Point::new(0.0, y), Size::new(100.0, height));
        let list = area(50.0, 200.0);
        assert_eq!(scroll_needed(area(100.0, 20.0), list, 0.0), 0.0);
        assert_eq!(scroll_needed(area(300.0, 20.0), list, 0.0), 76.0);
        assert_eq!(scroll_needed(area(300.0, 20.0), list, 76.0), 0.0);
        assert_eq!(scroll_needed(area(60.0, 20.0), list, 100.0), -96.0);
        assert_eq!(scroll_needed(area(300.0, 400.0), list, 0.0), 244.0);
    }

    #[test]
    fn arrow_keys_stop_at_the_ends_of_a_list() {
        assert_eq!(neighbours(Some(0), 3), (None, Some(1)));
        assert_eq!(neighbours(Some(2), 3), (Some(1), None));
        assert_eq!(neighbours(None, 3), (None, Some(0)));
        assert_eq!(neighbours(None, 0), (None, None));
    }
}
