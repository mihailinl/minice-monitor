//! The per-thread bars of one core group: each core a column of its threads'
//! bars, 13 × 32, radius 4 (handoff §5, Overview).

use iced::widget::canvas::{self, Frame, Geometry, Path};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, mouse};

pub const BAR_W: f32 = 13.0;
pub const BAR_H: f32 = 32.0;
pub const GAP_X: f32 = 5.0;
pub const GAP_Y: f32 = 4.0;
const MIN_FILL: f32 = 3.0;

#[derive(Debug, Clone)]
pub struct Bars {
    /// For each core, its threads' loads 0–1 (already eased).
    pub cores: Vec<Vec<f32>>,
    pub track: Color,
    pub fill: Color,
}

impl Bars {
    pub fn size(&self) -> Size {
        let n = self.cores.len() as f32;
        let rows = self.cores.iter().map(Vec::len).max().unwrap_or(1) as f32;
        Size::new(n * BAR_W + (n - 1.0).max(0.0) * GAP_X, rows * BAR_H + (rows - 1.0).max(0.0) * GAP_Y)
    }
}

/// Fill height of a bar for load `v`: never thinner than 3 px, so an idle
/// thread still reads as a bar.
pub fn fill_height(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * BAR_H).round().max(MIN_FILL)
}

/// Bars change only while they ease; between samples the same geometry is
/// reused so the renderer does not repaint them.
#[derive(Default)]
pub struct BarsCache {
    cache: canvas::Cache,
    key: std::cell::RefCell<Vec<u32>>,
}

impl<M> canvas::Program<M> for Bars {
    type State = BarsCache;

    fn draw(&self, st: &BarsCache, renderer: &Renderer, _t: &Theme, bounds: Rectangle, _c: mouse::Cursor) -> Vec<Geometry> {
        let mut key: Vec<u32> = self.cores.iter().flatten().map(|v| fill_height(*v) as u32).collect();
        for c in [self.track, self.fill] {
            key.extend([c.r, c.g, c.b, c.a].map(f32::to_bits));
        }
        if *st.key.borrow() != key {
            st.cache.clear();
            *st.key.borrow_mut() = key;
        }
        vec![st.cache.draw(renderer, bounds.size(), |frame| self.paint(frame))]
    }
}

impl Bars {
    fn paint(&self, frame: &mut Frame) {
        for (ci, core) in self.cores.iter().enumerate() {
            let x = ci as f32 * (BAR_W + GAP_X);
            for (ti, v) in core.iter().enumerate() {
                let y = ti as f32 * (BAR_H + GAP_Y);
                frame.fill(&Path::rounded_rectangle(Point::new(x, y), Size::new(BAR_W, BAR_H), 4.0.into()), self.track);
                let h = fill_height(*v);
                frame.fill(&Path::rounded_rectangle(Point::new(x, y + BAR_H - h), Size::new(BAR_W, h), 4.0.into()), self.fill);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_fill() {
        let b = Bars { cores: vec![vec![0.0, 1.0]; 8], track: Color::BLACK, fill: Color::WHITE };
        assert_eq!(b.size(), Size::new(8.0 * 13.0 + 7.0 * 5.0, 68.0));
        assert_eq!(fill_height(0.0), 3.0);
        assert_eq!(fill_height(0.5), 16.0);
        assert_eq!(fill_height(2.0), 32.0);
    }
}
