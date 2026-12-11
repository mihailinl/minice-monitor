//! The Monitor card: a rounded body with the glass top highlight drawn as a
//! thin filled path. A container's `Shadow` would give the same look, but the
//! software renderer paints shadows pixel by pixel over the whole card: on
//! five large cards that was most of the cost of every frame.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, overlay};
use iced::mouse::{self, Cursor};
use iced::{Border, Color, Element, Event, Length, Rectangle, Size, Vector};

pub struct Card<'a, M> {
    content: Element<'a, M>,
    bg: Color,
    /// 1 px ring (no blur) or the top highlight (glass).
    ring: Color,
    glass: bool,
    radius: f32,
}

pub fn card<'a, M>(content: impl Into<Element<'a, M>>, bg: Color, ring: Color, glass: bool, radius: f32) -> Card<'a, M> {
    Card { content: content.into(), bg, ring, glass, radius }
}

impl<'a, M> Widget<M, iced::Theme, iced::Renderer> for Card<'a, M> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], r, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout.children().next().unwrap(), r, op);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: Cursor,
        r: &iced::Renderer,
        c: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        v: &Rectangle,
    ) {
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout.children().next().unwrap(), cursor, r, c, shell, v);
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut iced::Renderer,
        t: &iced::Theme,
        s: &renderer::Style,
        layout: Layout<'_>,
        cursor: Cursor,
        v: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let b = layout.bounds();
        let border = if self.glass {
            Border { radius: self.radius.into(), ..Default::default() }
        } else {
            Border { radius: self.radius.into(), width: 1.0, color: self.ring }
        };
        r.fill_quad(Quad { bounds: b, border, ..Default::default() }, self.bg);
        if self.glass {
            minice_glass::shape::draw_glass_edge(r, b, self.radius, self.ring, Color::TRANSPARENT);
        }
        self.content.as_widget().draw(&tree.children[0], r, t, s, layout.children().next().unwrap(), cursor, v);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: Cursor, v: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, v, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &iced::Renderer,
        v: &Rectangle,
        tr: Vector,
    ) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, v, tr)
    }
}

impl<'a, M: 'a> From<Card<'a, M>> for Element<'a, M> {
    fn from(c: Card<'a, M>) -> Self {
        Element::new(c)
    }
}
