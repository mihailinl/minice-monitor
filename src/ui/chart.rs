//! Line and area charts that glide: a new sample enters from the right and
//! the whole line slides one step left over 0.95 s (handoff §5 Motion).

use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineDash, LineJoin, Path, Stroke, gradient};
use iced::{Color, Point, Rectangle, Renderer, Theme, mouse};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    None,
    /// Accent at `alpha` at the top fading to nothing at the bottom.
    Fade(f32),
    Solid(Color),
}

#[derive(Debug, Clone)]
pub struct Line {
    /// Oldest first; the last value is the newest sample.
    pub values: Vec<f32>,
    pub color: Color,
    pub width: f32,
    pub dashed: bool,
    pub fill: Fill,
}

#[derive(Debug, Clone)]
pub struct Chart {
    pub lines: Vec<Line>,
    /// Value at the top of the chart.
    pub max: f32,
    /// Slots across the width: the chart shows `slots` points edge to edge.
    pub slots: usize,
    /// How far the newest point has slid in, 0 (just arrived, still off the
    /// right edge) to 1 (at the right edge).
    pub glide: f32,
    /// Horizontal guide lines at these fractions of the height (0 = bottom).
    pub grid: Vec<f32>,
    pub grid_color: Color,
}

/// x of the point `k` samples old (0 = newest) on a chart `width` wide.
pub fn x_of(k: usize, slots: usize, glide: f32, width: f32) -> f32 {
    let step = width / (slots.max(2) - 1) as f32;
    width - (k as f32 - 1.0 + glide) * step
}

/// y of `v` on a chart `height` high: 2 % margin top and bottom, as the mockup.
pub fn y_of(v: f32, max: f32, height: f32) -> f32 {
    let f = if max > 0.0 { (v / max).clamp(0.0, 1.0) } else { 0.0 };
    height * (1.0 - 0.02 - f * 0.96)
}

impl Chart {
    fn points(&self, line: &Line, size: iced::Size) -> Vec<Point> {
        let n = line.values.len();
        // One point beyond each edge so the line runs off both sides while gliding.
        let first = n.saturating_sub(self.slots + 1);
        line.values[first..]
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let k = n - 1 - (first + i);
                Point::new(x_of(k, self.slots, self.glide, size.width), y_of(*v, self.max, size.height))
            })
            .collect()
    }
}

impl<M> canvas::Program<M> for Chart {
    type State = ();

    fn draw(&self, _s: &(), renderer: &Renderer, _t: &Theme, bounds: Rectangle, _c: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let size = bounds.size();
        for g in &self.grid {
            let y = (size.height * (1.0 - g)).round() + 0.5;
            let p = Path::line(Point::new(0.0, y), Point::new(size.width, y));
            frame.stroke(&p, Stroke::default().with_color(self.grid_color).with_width(1.0));
        }
        frame.with_clip(Rectangle::new(Point::ORIGIN, size), |frame| {
            for line in &self.lines {
                let pts = self.points(line, size);
                if pts.len() < 2 {
                    continue;
                }
                let path = Path::new(|b| {
                    b.move_to(pts[0]);
                    for p in &pts[1..] {
                        b.line_to(*p);
                    }
                });
                match line.fill {
                    Fill::None => {}
                    _ => {
                        let area = Path::new(|b| {
                            b.move_to(Point::new(pts[0].x, size.height));
                            for p in &pts {
                                b.line_to(*p);
                            }
                            b.line_to(Point::new(pts[pts.len() - 1].x, size.height));
                            b.close();
                        });
                        match line.fill {
                            Fill::Fade(a) => {
                                let g = gradient::Linear::new(Point::ORIGIN, Point::new(0.0, size.height))
                                    .add_stop(0.0, Color { a, ..line.color })
                                    .add_stop(1.0, Color { a: 0.0, ..line.color });
                                frame.fill(&area, g);
                            }
                            Fill::Solid(c) => frame.fill(&area, c),
                            Fill::None => {}
                        }
                    }
                }
                let dash: &[f32] = if line.dashed { &[4.0, 4.0] } else { &[] };
                frame.stroke(
                    &path,
                    Stroke {
                        width: line.width,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        line_dash: LineDash { segments: dash, offset: 0 },
                        ..Stroke::default().with_color(line.color)
                    },
                );
            }
        });
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glide_moves_newest_from_off_edge_to_edge() {
        let w = 590.0;
        // Just arrived: newest one step past the right edge, previous at the edge.
        assert!((x_of(0, 60, 0.0, w) - (w + 10.0)).abs() < 1e-3);
        assert!((x_of(1, 60, 0.0, w) - w).abs() < 1e-3);
        // Settled: newest at the edge, the oldest visible at 0.
        assert!((x_of(0, 60, 1.0, w) - w).abs() < 1e-3);
        assert!(x_of(59, 60, 1.0, w).abs() < 1e-3);
    }

    #[test]
    fn y_keeps_margins_and_clamps() {
        assert!((y_of(0.0, 1.0, 100.0) - 98.0).abs() < 1e-4);
        assert!((y_of(1.0, 1.0, 100.0) - 2.0).abs() < 1e-4);
        assert_eq!(y_of(5.0, 1.0, 100.0), y_of(1.0, 1.0, 100.0));
        assert_eq!(y_of(1.0, 0.0, 100.0), y_of(0.0, 1.0, 100.0));
    }

    #[test]
    fn draws_one_extra_point_past_each_edge() {
        let c = Chart {
            lines: vec![],
            max: 1.0,
            slots: 3,
            glide: 0.5,
            grid: vec![],
            grid_color: Color::WHITE,
        };
        let line = Line { values: (0..10).map(|v| v as f32).collect(), color: Color::WHITE, width: 1.0, dashed: false, fill: Fill::None };
        let pts = c.points(&line, iced::Size::new(100.0, 10.0));
        assert_eq!(pts.len(), 4);
        assert!(pts[0].x < 0.0 && pts[3].x > 100.0 - 1e-3);
    }
}
