// SPDX-License-Identifier: GPL-3.0-only

//! Side panels that slide in and out like libcosmic's context drawer, whose
//! own widget is private.

use cosmic::{
    Element, Renderer, Theme,
    iced::{
        Animation, Length, Rectangle, Size, Vector,
        advanced::{
            Clipboard, Layout, Shell, Widget,
            clipboard::DndDestinationRectangles,
            layout, overlay,
            renderer::{self, Renderer as _},
            widget::{
                Id, Operation, Tree,
                tree::{State, Tag},
            },
        },
        animation::Easing,
        event::Event,
        mouse,
    },
};

/// Same duration and easing as the context drawer.
pub fn animation(shown: bool) -> Animation<bool> {
    Animation::new(shown).quick().easing(Easing::EaseInOutQuint)
}

/// Shows part of its content while something slides.
pub struct Slide<'a, Message> {
    content: Element<'a, Message>,
    /// Pixels of the content out of view on the left.
    hidden: f32,
    /// Pixels the content is wider than its place, out of view on the right.
    extra: f32,
}

/// A panel with its first `hidden` pixels past the left edge.
pub fn panel<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    hidden: f32,
) -> Slide<'a, Message> {
    Slide {
        content: content.into(),
        hidden,
        extra: 0.0,
    }
}

/// What is beside the sliding panels. It keeps the width it has without them
/// until they stop, so terminals are resized once and not on every frame.
pub fn beside<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    extra: f32,
) -> Slide<'a, Message> {
    Slide {
        content: content.into(),
        hidden: 0.0,
        extra,
    }
}

impl<Message> Slide<'_, Message> {
    fn moving(&self) -> bool {
        self.hidden > 0.0 || self.extra > 0.0
    }

    /// Only what is in view can be pointed at.
    fn cursor(&self, layout: Layout<'_>, cursor: mouse::Cursor) -> mouse::Cursor {
        if self.moving() && !cursor.is_over(layout.bounds()) {
            mouse::Cursor::Unavailable
        } else {
            cursor
        }
    }
}

fn inner(layout: Layout<'_>) -> Layout<'_> {
    layout.children().next().unwrap_or(layout)
}

impl<Message> Widget<Message, Theme, Renderer> for Slide<'_, Message> {
    fn tag(&self) -> Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&mut self, tree: &mut Tree) {
        self.content.as_widget_mut().diff(tree);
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
        let max = limits.max();
        let wide = layout::Limits::new(limits.min(), Size::new(max.width + self.extra, max.height));
        let child = self.content.as_widget_mut().layout(tree, renderer, &wide);
        let size = child.size();
        let width = (size.width - self.hidden - self.extra).max(0.0);
        layout::Node::with_children(
            Size::new(width, size.height),
            vec![child.translate(Vector::new(-self.hidden, 0.0))],
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation<()>,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, inner(layout), renderer, operation);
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
        let cursor = self.cursor(layout, cursor);
        self.content.as_widget_mut().update(
            tree,
            event,
            inner(layout),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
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
            tree,
            inner(layout),
            self.cursor(layout, cursor),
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
        let cursor = self.cursor(layout, cursor);
        let draw = |renderer: &mut Renderer| {
            self.content.as_widget().draw(
                tree,
                renderer,
                theme,
                style,
                inner(layout),
                cursor,
                viewport,
            );
        };
        if self.moving() {
            renderer.with_layer(layout.bounds(), draw);
        } else {
            draw(renderer);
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
        // Tooltips and menus are not clipped: only once the panel is in place.
        if self.hidden > 0.0 {
            return None;
        }
        self.content
            .as_widget_mut()
            .overlay(tree, inner(layout), renderer, viewport, translation)
    }

    fn drag_destinations(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        rectangles: &mut DndDestinationRectangles,
    ) {
        self.content
            .as_widget()
            .drag_destinations(tree, inner(layout), renderer, rectangles);
    }

    fn id(&self) -> Option<Id> {
        self.content.as_widget().id()
    }

    fn set_id(&mut self, id: Id) {
        self.content.as_widget_mut().set_id(id);
    }
}

impl<'a, Message: 'a> From<Slide<'a, Message>> for Element<'a, Message> {
    fn from(slide: Slide<'a, Message>) -> Self {
        Element::new(slide)
    }
}
