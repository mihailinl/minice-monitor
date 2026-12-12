//! Line and area charts that glide: a new sample enters from the right and
//! the whole line slides one step left over a second, at an even speed, until the next sample (handoff §5 Motion).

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

/// Cuts a polyline (x increasing) to 0..=width, interpolating where it leaves,
/// so the chart needs no clip layer of its own.
pub fn clip_x(pts: &[Point], width: f32) -> Vec<Point> {
    let mut out = Vec::with_capacity(pts.len());
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b.x < 0.0 || a.x > width {
            continue;
        }
        let at = |x: f32| {
            let t = if (b.x - a.x).abs() < f32::EPSILON { 0.0 } else { (x - a.x) / (b.x - a.x) };
            Point::new(x, a.y + (b.y - a.y) * t)
        };
        let start = if a.x < 0.0 { at(0.0) } else { a };
        let end = if b.x > width { at(width) } else { b };
        if out.last() != Some(&start) {
            out.push(start);
        }
        out.push(end);
    }
    out
}

impl Chart {
    fn points(&self, line: &Line, size: iced::Size) -> Vec<Point> {
        let n = line.values.len();
        // Points beyond each edge so the line runs off both sides while gliding: two on the left, as a glide starts a
        // little below 0 when the one before had not quite finished (`ui::next_glide_from`).
        let first = n.saturating_sub(self.slots + 2);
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

/// The grid does not move: it is drawn once into a cache, so the renderer sees
/// the same geometry every frame and repaints only the moving lines.
#[derive(Default)]
pub struct GridCache {
    cache: canvas::Cache,
    key: std::cell::RefCell<Option<(Vec<u32>, [u32; 4])>>,
}

impl<M> canvas::Program<M> for Chart {
    type State = GridCache;

    fn draw(&self, st: &GridCache, renderer: &Renderer, _t: &Theme, bounds: Rectangle, _c: mouse::Cursor) -> Vec<Geometry> {
        let size = bounds.size();
        let c = self.grid_color;
        let key = (self.grid.iter().map(|g| g.to_bits()).collect(), [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]);
        if st.key.borrow().as_ref() != Some(&key) {
            st.cache.clear();
            *st.key.borrow_mut() = Some(key);
        }
        let grid = st.cache.draw(renderer, size, |frame| {
            for g in &self.grid {
                let y = (size.height * (1.0 - g)).round() + 0.5;
                let p = Path::line(Point::new(0.0, y), Point::new(size.width, y));
                frame.stroke(&p, Stroke::default().with_color(c).with_width(1.0));
            }
        });
        let mut frame = Frame::new(renderer, size);
        {
            for line in &self.lines {
                let pts = clip_x(&self.points(line, size), size.width);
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
        }
        vec![grid, frame.into_geometry()]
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
    fn clips_to_the_width() {
        let pts = [Point::new(-10.0, 0.0), Point::new(10.0, 20.0), Point::new(50.0, 20.0), Point::new(110.0, 80.0)];
        let c = clip_x(&pts, 100.0);
        assert_eq!(c, vec![Point::new(0.0, 10.0), Point::new(10.0, 20.0), Point::new(50.0, 20.0), Point::new(100.0, 70.0)]);
        assert!(clip_x(&[Point::new(-5.0, 1.0), Point::new(-1.0, 1.0)], 100.0).is_empty());
    }

    #[test]
    fn y_keeps_margins_and_clamps() {
        assert!((y_of(0.0, 1.0, 100.0) - 98.0).abs() < 1e-4);
        assert!((y_of(1.0, 1.0, 100.0) - 2.0).abs() < 1e-4);
        assert_eq!(y_of(5.0, 1.0, 100.0), y_of(1.0, 1.0, 100.0));
        assert_eq!(y_of(1.0, 0.0, 100.0), y_of(0.0, 1.0, 100.0));
    }

    #[test]
    fn draws_points_past_each_edge() {
        let line = Line { values: (0..10).map(|v| v as f32).collect(), color: Color::WHITE, width: 1.0, dashed: false, fill: Fill::None };
        let c = Chart { lines: vec![], max: 1.0, slots: 3, glide: 0.5, grid: vec![], grid_color: Color::WHITE };
        let pts = c.points(&line, iced::Size::new(100.0, 10.0));
        assert_eq!(pts.len(), 5);
        assert!(pts[1].x < 0.0 && pts[4].x > 100.0 - 1e-3);
        // a glide that starts a little below 0 still reaches the left edge (no gap at x = 0)
        let c = Chart { glide: -0.3, ..c };
        let pts = c.points(&line, iced::Size::new(100.0, 10.0));
        assert!(pts[0].x <= 0.0, "the line starts at or left of the edge, not at {}", pts[0].x);
    }
}
