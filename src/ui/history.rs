//! History: CPU, Memory, Network and Disk over the chosen range, ending at "now".

use super::chart::{Chart, Fill, Line};
use super::parts::{self, LABEL};
use super::{Monitor, Msg};
use crate::data::cpu::GroupKind;
use crate::format;
use crate::history::{Range, Series};
use crate::lang::tr;
use iced::widget::{Space, canvas, column, row, text};
use iced::{Alignment, Element, Length, Padding};
use minice_glass::{Tokens, fonts};

pub fn ranges<'a>(t: &Tokens, r: Range) -> Element<'a, Msg> {
    let items: Vec<(Range, &'static str)> = Range::ALL.iter().map(|r| (*r, r.label())).collect();
    parts::segmented(t, &items, r, 13.0, 12.0, Msg::Range)
}

struct Spec<'a> {
    series: &'a Series,
    label: String,
    now: String,
    dashed: bool,
}

pub fn view(m: &Monitor) -> Element<'_, Msg> {
    let t = m.tokens();
    let Some(s) = &m.snap else { return Space::new().into() };
    let mut cpu_specs = Vec::new();
    if s.cpu.groups.len() == 2 {
        for (i, g) in s.cpu.groups.iter().enumerate() {
            cpu_specs.push(Spec {
                series: &m.hist.groups[i.min(m.hist.groups.len() - 1)],
                label: g.kind.label().into(),
                now: format::pct(s.cpu.group_avg(g)),
                dashed: g.kind == GroupKind::Frequency,
            });
        }
    } else {
        cpu_specs.push(Spec { series: &m.hist.cpu, label: tr("Total").into(), now: format::pct(s.cpu.total), dashed: false });
    }
    let cpu = card(m, t, tr("CPU"), String::new(), cpu_specs, 1.0, ["100%".into(), "50%".into()]);

    let total = s.mem.total as f32;
    let gb = |b: f32| format!("{:.0} {}", b / (1u64 << 30) as f32, format::unit(3));
    let mem = card(
        m,
        t,
        tr("Memory"),
        String::new(),
        vec![Spec { series: &m.hist.mem, label: tr("Used").into(), now: format::mem(s.mem.apps), dashed: false }],
        total,
        [gb(total), gb(total / 2.0)],
    );

    let (n, step) = m.range.shape();
    let span = n * step + step;
    let peak = m.hist.rx.max_last(span).max(m.hist.tx.max_last(span)).max(64.0 * 1024.0);
    let max = format::nice_rate_ceil(peak as f64);
    let net = card(
        m,
        t,
        tr("Network"),
        String::new(),
        vec![
            Spec { series: &m.hist.rx, label: tr("Download").into(), now: format::rate_mb(s.net.rx_bps), dashed: false },
            Spec { series: &m.hist.tx, label: tr("Upload").into(), now: format::rate_mb(s.net.tx_bps), dashed: true },
        ],
        max as f32,
        [axis_rate(max), axis_rate(max / 2.0)],
    );
    let peak = m.hist.disk_read.max_last(span).max(m.hist.disk_write.max_last(span)).max(64.0 * 1024.0);
    let max = format::nice_rate_ceil(peak as f64);
    let disk = card(
        m,
        t,
        tr("Disk"),
        per_disk(&s.disk.disks),
        vec![
            Spec { series: &m.hist.disk_read, label: tr("Read").into(), now: format::rate_mb(s.disk.read_bps), dashed: false },
            Spec { series: &m.hist.disk_write, label: tr("Write").into(), now: format::rate_mb(s.disk.write_bps), dashed: true },
        ],
        max as f32,
        [axis_rate(max), axis_rate(max / 2.0)],
    );
    column![cpu, mem, net, disk].spacing(10).into()
}

/// Each disk's current read + write, busiest first: "nvme0n1 12 MB/s · sda 0".
/// One disk needs no breakdown.
pub fn per_disk(disks: &[crate::data::disk::DiskRate]) -> String {
    if disks.len() < 2 {
        return String::new();
    }
    let mut v: Vec<(&str, f64)> = disks.iter().map(|d| (d.name.as_str(), d.read_bps + d.write_bps)).collect();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(b.0)));
    v.iter().map(|(n, r)| format!("{n} {}", format::rate(*r))).collect::<Vec<_>>().join(" · ")
}

/// Axis labels for rates: "10 MB/s", "5 MB/s", "500 KB/s".
fn axis_rate(v: f64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if v >= MB { format!("{} {}", trim(v / MB), format::per_second(2)) } else { format!("{} {}", trim(v / 1024.0), format::per_second(1)) }
}

fn trim(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 { format!("{:.0}", v.round()) } else { crate::lang::decimal(format!("{v:.1}")) }
}

/// A chart card: title (and a muted `note` beside it), legend with the
/// current values, the chart with its axis.
fn card<'a>(
    m: &'a Monitor,
    t: &Tokens,
    title: &'static str,
    note: String,
    specs: Vec<Spec<'a>>,
    max: f32,
    ylabels: [String; 2],
) -> Element<'a, Msg> {
    let (points, step) = m.range.shape();
    let title =
        row![text(title).size(LABEL).font(fonts::MEDIUM).color(t.ink), text(note).size(11).color(t.muted).wrapping(text::Wrapping::None)]
            .spacing(12)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .clip(true);
    let mut head = row![title].spacing(18).align_y(Alignment::Center);
    let mut lines = Vec::new();
    for (i, s) in specs.iter().enumerate() {
        let color = if s.dashed { t.muted } else { t.accent };
        head = head.push(
            row![
                parts::swatch(color, s.dashed),
                text(s.label.clone()).size(LABEL).color(t.muted),
                text(s.now.clone()).size(LABEL).color(t.ink)
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        let (values, filled) = s.series.buckets(step, points + 1, m.hist.seq);
        let _ = filled;
        lines.push(Line {
            values,
            color,
            width: if s.dashed { 1.5 } else { 1.8 },
            dashed: s.dashed,
            fill: if i == 0 && !s.dashed { Fill::Solid(t.accent_at(0.14)) } else { Fill::None },
        });
    }
    // Dashed series under the solid one, as the mockup draws them.
    lines.sort_by_key(|l| !l.dashed);
    let (_, filled) = specs[0].series.buckets(step, 1, m.hist.seq);
    let glide = if !m.moving() { 1.0 } else { ((filled as f32 - 1.0) + m.glide()) / step as f32 };
    let chart = Chart { lines, max, slots: points, glide: glide.clamp(0.0, 1.0), grid: vec![0.5, 1.0], grid_color: t.white(0.07) };
    let small = |s: String| text(s).size(11).color(t.muted).wrapping(text::Wrapping::None);
    let yaxis = column![
        small(ylabels[0].clone()),
        Space::new().height(Length::Fill),
        small(ylabels[1].clone()),
        Space::new().height(Length::Fill),
        small("0".into())
    ]
    .align_x(Alignment::End)
    .width(52)
    .height(Length::Fill);
    let plot = column![
        canvas(chart).width(Length::Fill).height(Length::Fill),
        row![small(m.range.ago().into()), Space::new().width(Length::Fill), small(tr("now").into())]
    ]
    .spacing(4)
    .width(Length::Fill)
    .height(Length::Fill);
    let body = row![yaxis, plot].spacing(10).height(Length::Fill);
    parts::card(t, column![head, Space::new().height(10), body], Padding { top: 14.0, right: 18.0, bottom: 12.0, left: 18.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_disk_note() {
        use crate::data::disk::DiskRate;
        let d = |n: &str, r: f64| DiskRate { name: n.into(), read_bps: r, write_bps: 0.0 };
        assert_eq!(per_disk(&[d("nvme0n1", 1e6)]), "", "one disk: the chart says it all");
        assert_eq!(per_disk(&[d("sda", 0.0), d("nvme0n1", 435.0 * 1024.0)]), "nvme0n1 435 KB/s · sda 0", "busiest first");
    }

    #[test]
    fn axis_labels() {
        assert_eq!(axis_rate(10.0 * 1024.0 * 1024.0), "10 MB/s");
        assert_eq!(axis_rate(5.0 * 1024.0 * 1024.0), "5 MB/s");
        assert_eq!(axis_rate(512.0 * 1024.0), "512 KB/s");
        assert_eq!(axis_rate(2.5 * 1024.0 * 1024.0), "2.5 MB/s");
    }
}
