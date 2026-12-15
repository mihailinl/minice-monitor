//! Small pieces every tab uses: the tab capsule, cards, tiles, plates.

use crate::lang::tr;
use super::{Msg, Tab};
use iced::widget::{Space, button, container, row, text};
use iced::{Alignment, Background, Border, Color, Element, Font, Length, Shadow, Vector};
use minice_glass::{Tokens, fonts, glyph, titlebar};
use std::path::Path;

pub const LABEL: f32 = 13.0;
pub const SMALL: f32 = 12.0;

/// A segmented capsule (tabs, ranges): plate `field`, padding 3, gap 2; the
/// chosen one white 14 % with the glass edge.
pub fn segmented<'a, T: Copy + PartialEq + 'a>(
    t: &Tokens,
    items: &[(T, &'static str)],
    chosen: T,
    font_size: f32,
    pad_x: f32,
    on: impl Fn(T) -> Msg + 'a,
) -> Element<'a, Msg> {
    let mut r = row![].spacing(2);
    for (value, label) in items.iter().copied() {
        let on_it = value == chosen;
        let (ink, muted, white14, top) = (t.ink, t.muted, t.white(0.14), t.white(0.3));
        let b = button(container(text(label).size(font_size).font(fonts::MEDIUM).color(if on_it { ink } else { muted })).center_y(28))
            .height(28)
            .padding([0.0, pad_x])
            .on_press(on(value))
            .style(move |_, status| {
                let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: if on_it {
                        Some(white14.into())
                    } else if hover {
                        Some(Color { a: 0.05, ..white14 }.into())
                    } else {
                        None
                    },
                    text_color: if on_it || hover { ink } else { muted },
                    border: Border { radius: 999.0.into(), ..Default::default() },
                    shadow: if on_it {
                        Shadow { color: Color { a: top.a * 0.5, ..top }, offset: Vector::new(0.0, 0.5), blur_radius: 0.0 }
                    } else {
                        Shadow::default()
                    },
                    ..Default::default()
                }
            });
        r = r.push(container(b).center_y(28));
    }
    let field = t.field;
    container(r.align_y(Alignment::Center))
        .padding(3)
        .style(move |_| container::Style {
            background: Some(field.into()),
            border: Border { radius: 999.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

pub fn tabs<'a>(t: &Tokens, tab: Tab) -> Element<'a, Msg> {
    let items: Vec<(Tab, &'static str)> = Tab::ALL.iter().map(|t| (*t, tr(t.label()))).collect();
    row![Space::new().width(4), segmented(t, &items, tab, 14.0, 14.0, Msg::Tab)].into()
}

/// A Monitor card filling its cell: radius 20, `card`, top highlight (glass)
/// or 1 px ring (flat).
pub fn card<'a>(t: &Tokens, content: impl Into<Element<'a, Msg>>, padding: iced::Padding) -> Element<'a, Msg> {
    let inner = container(content).padding(padding).width(Length::Fill).height(Length::Fill);
    super::card::card(inner, t.card, t.card_ring, t.glass, 20.0).into()
}

/// Card heading: label 13 `muted` over a name 15 / 500.
pub fn heading<'a>(t: &Tokens, label: &'a str, name: String) -> Element<'a, Msg> {
    iced::widget::column![
        text(label).size(LABEL).color(t.muted),
        text(name).size(15).font(fonts::MEDIUM).color(t.ink).wrapping(text::Wrapping::None)
    ]
    .spacing(2)
    .width(Length::Fill)
    .into()
}

/// The big value: 30 / 600.
pub fn big<'a>(t: &Tokens, v: String) -> Element<'a, Msg> {
    text(v).size(30).font(fonts::SEMIBOLD).color(t.ink).line_height(1.0).into()
}

/// An app's tile: the glass tile (silver) with the app's own icon, or a
/// mockup glyph when it has none.
pub fn app_tile<'a>(t: &Tokens, icon: Option<&Path>, fallback: &'static str, size: f32) -> Element<'a, Msg> {
    let radius = match size as u32 {
        0..=24 => 7.0,
        25..=28 => 8.0,
        _ => 12.0,
    };
    let inner = (size * 0.66).round();
    match icon {
        Some(p) => titlebar::tile(t, "silver", "", size, radius, 0.0, false).icon(titlebar::TileIcon::from_path(p), inner).into(),
        None => {
            let hue = if fallback == super::glyphs::TERM { "matcha" } else { "silver" };
            titlebar::tile(t, hue, fallback, size, radius, (size * 0.58).round(), false).into()
        }
    }
}

/// A value on a small plate tinted with the accent by load (8 % to 50 %;
/// nothing at no load), at least `min_width` wide (48 CPU, 60 memory).
pub fn plate<'a>(t: &Tokens, label: String, heat: f32, min_width: f32) -> Element<'a, Msg> {
    let bg = if heat <= 0.0 { Color::TRANSPARENT } else { t.accent_at((0.08 + 0.42 * heat.min(1.0)).min(0.5)) };
    let width = min_width.max(text_width_13(&label) + 16.0);
    container(text(label).size(LABEL).color(t.ink).wrapping(text::Wrapping::None))
        .padding([3, 8])
        .width(width)
        .align_x(iced::alignment::Horizontal::Right)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: 7.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

/// Width of short numeric labels in Geist 13 px, a little generous, so a
/// plate can grow with its text (iced lays out no "min-width").
pub fn text_width_13(s: &str) -> f32 {
    s.chars()
        .map(|c| match c {
            '0'..='9' => 7.8,
            '.' | ',' | ' ' => 3.8,
            '%' | 'M' => 11.5,
            'G' | 'K' | 'B' => 9.2,
            _ => 8.5,
        })
        .sum()
}

/// A legend swatch: a 14 × 2 line, solid or dashed.
pub fn swatch<'a>(color: Color, dashed: bool) -> Element<'a, Msg> {
    if dashed {
        let dash = |c: Color| {
            container(Space::new().width(4).height(2)).style(move |_| container::Style { background: Some(c.into()), ..Default::default() })
        };
        row![dash(color), Space::new().width(2), dash(color), Space::new().width(2), dash(color)].width(14).into()
    } else {
        container(Space::new().width(14).height(2))
            .style(move |_| container::Style {
                background: Some(color.into()),
                border: Border { radius: 1.0.into(), ..Default::default() },
                ..Default::default()
            })
            .into()
    }
}

/// A coloured dot (8 px).
pub fn dot<'a>(color: Color) -> Element<'a, Msg> {
    container(Space::new().width(8).height(8))
        .style(move |_| container::Style {
            background: Some(color.into()),
            border: Border { radius: 4.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

/// A horizontal bar of `height` with segments (fraction, colour) over `track`.
pub fn bar<'a>(track: Color, height: f32, radius: f32, segments: &[(f32, Color)]) -> Element<'a, Msg> {
    let mut r = row![];
    let mut used = 0.0;
    for (f, c) in segments {
        let f = f.clamp(0.0, 1.0 - used);
        used += f;
        let portion = (f * 10_000.0).round() as u16;
        if portion == 0 {
            continue;
        }
        let c = *c;
        r = r.push(
            container(Space::new().height(height))
                .width(Length::FillPortion(portion))
                .style(move |_| container::Style { background: Some(c.into()), ..Default::default() }),
        );
    }
    let rest = ((1.0 - used) * 10_000.0).round() as u16;
    if rest > 0 {
        r = r.push(Space::new().width(Length::FillPortion(rest)).height(height));
    }
    container(r)
        .height(height)
        .width(Length::Fill)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(track.into()),
            border: Border { radius: radius.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

/// A table pane's corner radius (Processes, Services); the sticky header's
/// plate follows it at the top.
pub const PANE_R: f32 = 18.0;

/// A 1 px rule across.
pub fn hline<'a>(c: Color) -> Element<'a, Msg> {
    container(Space::new().height(1))
        .width(Length::Fill)
        .style(move |_| container::Style { background: Some(c.into()), ..Default::default() })
        .into()
}

/// The header's dark plate. The pane's `clip` is rectangular, so a square
/// plate would poke out of the pane's rounded top corners: round its top.
pub fn header_plate(bg: Color) -> container::Style {
    container::Style {
        background: Some(bg.into()),
        border: Border { radius: iced::border::top(PANE_R), ..Default::default() },
        ..Default::default()
    }
}

/// A table's sticky header: the cells on the dark plate, a rule under them.
/// `cells` leaves 10 px on the right for the scroll bar.
pub fn table_header<'a>(t: &Tokens, cells: iced::widget::Row<'a, Msg>) -> Element<'a, Msg> {
    let bg = Color { a: 0.28, ..Color::BLACK };
    iced::widget::column![
        container(cells.padding(iced::Padding { right: 10.0, ..iced::Padding::ZERO })).style(move |_| header_plate(bg)),
        hline(t.white(0.08))
    ]
    .into()
}

/// A table pane: header, scrolling rows, a rule and the status line, on the
/// `view` plate with a 1 px ring.
pub fn table_pane<'a>(
    t: &Tokens,
    header: Element<'a, Msg>,
    rows: impl Into<Element<'a, Msg>>,
    status: impl Into<Element<'a, Msg>>,
) -> Element<'a, Msg> {
    let (view, ring) = (t.view, t.white(0.05));
    let scroller = iced::widget::scrollable(rows).height(Length::Fill).style(scroll_style);
    container(iced::widget::column![header, scroller, hline(t.white(0.05)), status.into()])
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(view.into()),
            border: Border { radius: PANE_R.into(), width: 1.0, color: ring },
            ..Default::default()
        })
        .into()
}

/// A thin scroll thumb, white 18 %, on no rail.
pub fn scroll_style(th: &iced::Theme, st: iced::widget::scrollable::Status) -> iced::widget::scrollable::Style {
    let mut s = iced::widget::scrollable::default(th, st);
    s.vertical_rail.background = None;
    s.vertical_rail.scroller.background = Color { a: 0.18, ..Color::WHITE }.into();
    s.vertical_rail.border = Border::default();
    s
}

/// The status line's "Paused" pill while Ctrl holds a list still.
pub fn paused<'a>(t: &Tokens) -> Element<'a, Msg> {
    let (bg, fg) = (t.accent_at(0.22), t.ink);
    container(text(tr("Paused")).size(11).font(fonts::MEDIUM).color(fg))
        .padding([2, 8])
        .style(move |_| container::Style {
            background: Some(bg.into()),
            border: Border { radius: 999.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

pub fn mono() -> Font {
    fonts::MONO
}

pub fn icon<'a>(d: &'static str, size: f32, stroke: f32, color: Color) -> Element<'a, Msg> {
    glyph::icon(d, size, stroke, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_plate_follows_the_pane_corners() {
        let r = header_plate(Color::BLACK).border.radius;
        assert_eq!((r.top_left, r.top_right), (PANE_R, PANE_R), "rounded like the pane at the top");
        assert_eq!((r.bottom_left, r.bottom_right), (0.0, 0.0), "square where it meets the rows");
    }
}
