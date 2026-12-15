//! The last 30 minutes of one-per-second samples, and the bucketing the
//! charts use: 1 min = 60 points of 1 s, 5 min = 100 of 3 s, 30 min = 180 of 10 s.

use crate::data::sampler::Snapshot;
use crate::lang::tr;
use std::collections::VecDeque;

pub const KEEP: usize = 30 * 60;

#[derive(Debug, Clone, Default)]
pub struct Series {
    buf: VecDeque<f32>,
}

impl Series {
    pub fn push(&mut self, v: f32) {
        if self.buf.len() == KEEP {
            self.buf.pop_front();
        }
        self.buf.push_back(v);
    }

    #[cfg(test)]
    pub fn last(&self) -> Option<f32> {
        self.buf.back().copied()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// The last `count` buckets of `size` samples each, oldest first, averaged.
    /// Buckets are aligned to the absolute sample number `seq` (count of all
    /// samples ever pushed) so a bucket does not change once it is full.
    /// Returns the values and how many samples the newest bucket holds.
    pub fn buckets(&self, size: usize, count: usize, seq: u64) -> (Vec<f32>, usize) {
        let size = size.max(1);
        let n = self.buf.len();
        if n == 0 || seq == 0 {
            return (Vec::new(), 0);
        }
        let filled = ((seq - 1) % size as u64) as usize + 1;
        let mut out = Vec::with_capacity(count);
        let mut end = n; // exclusive index into buf
        let mut take = filled;
        while out.len() < count && end > 0 {
            let start = end.saturating_sub(take);
            let slice = self.buf.range(start..end);
            let len = end - start;
            out.push(slice.sum::<f32>() / len as f32);
            end = start;
            take = size;
        }
        out.reverse();
        (out, filled)
    }

    pub fn max_last(&self, n: usize) -> f32 {
        self.buf.iter().rev().take(n).copied().fold(0.0, f32::max)
    }
}

/// All the series the charts draw.
#[derive(Debug, Clone, Default)]
pub struct History {
    /// Samples pushed so far.
    pub seq: u64,
    pub cpu: Series,
    /// One series per core group (V-Cache, Frequency) or one for all cores.
    pub groups: Vec<Series>,
    pub mem: Series,
    pub gpu: Series,
    pub rx: Series,
    pub tx: Series,
    /// Disk read and write, bytes per second, all physical disks.
    pub disk_read: Series,
    pub disk_write: Series,
}

impl History {
    pub fn push(&mut self, s: &Snapshot) {
        self.seq += 1;
        self.cpu.push(s.cpu.total);
        self.groups.resize_with(s.cpu.groups.len(), Series::default);
        for (series, g) in self.groups.iter_mut().zip(s.cpu.groups.iter()) {
            series.push(s.cpu.group_avg(g));
        }
        self.mem.push(s.mem.apps as f32);
        self.gpu.push(s.gpu.as_ref().and_then(|g| g.reading.busy).unwrap_or(0.0));
        self.rx.push(s.net.rx_bps as f32);
        self.tx.push(s.net.tx_bps as f32);
        self.disk_read.push(s.disk.read_bps as f32);
        self.disk_write.push(s.disk.write_bps as f32);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Range {
    Min1,
    #[default]
    Min5,
    Min30,
}

impl Range {
    pub const ALL: [Range; 3] = [Range::Min1, Range::Min5, Range::Min30];

    /// (points on the chart, seconds per point)
    pub fn shape(self) -> (usize, usize) {
        match self {
            Range::Min1 => (60, 1),
            Range::Min5 => (100, 3),
            Range::Min30 => (180, 10),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Range::Min1 => tr("1 min"),
            Range::Min5 => tr("5 min"),
            Range::Min30 => tr("30 min"),
        }
    }

    pub fn ago(self) -> &'static str {
        match self {
            Range::Min1 => tr("1 min ago"),
            Range::Min5 => tr("5 min ago"),
            Range::Min30 => tr("30 min ago"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(vals: &[f32]) -> Series {
        let mut s = Series::default();
        for v in vals {
            s.push(*v);
        }
        s
    }

    #[test]
    fn single_sample_buckets_are_the_samples() {
        let s = series(&[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(s.buckets(1, 3, 4), (vec![2.0, 3.0, 4.0], 1));
        assert_eq!(s.buckets(1, 10, 4).0.len(), 4);
    }

    #[test]
    fn buckets_align_to_absolute_sequence() {
        // 7 samples, buckets of 3: [1 2 3] [4 5 6] [7] (newest holds 1)
        let s = series(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        assert_eq!(s.buckets(3, 5, 7), (vec![2.0, 5.0, 7.0], 1));
        // After the ring dropped old samples, alignment follows seq, not buf.
        let s = series(&[5.0, 6.0, 7.0, 8.0]); // samples 5..8 of 8
        assert_eq!(s.buckets(3, 5, 8), (vec![5.5, 7.5], 2), "a bucket cut by the ring averages what is left");
    }

    #[test]
    fn ring_keeps_thirty_minutes() {
        let mut s = Series::default();
        for i in 0..(KEEP + 10) {
            s.push(i as f32);
        }
        assert_eq!(s.len(), KEEP);
        assert_eq!(s.last(), Some((KEEP + 9) as f32));
        assert_eq!(s.max_last(5), (KEEP + 9) as f32);
    }

    #[test]
    fn ranges_cover_their_time() {
        for r in Range::ALL {
            let (n, step) = r.shape();
            let secs = n * step;
            assert_eq!(secs, [60, 300, 1800][r as usize], "{r:?} covers {secs} s");
        }
        assert_eq!(Range::Min5.shape().0 * Range::Min5.shape().1, 300);
    }
}
