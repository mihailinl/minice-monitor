//! Overview (handoff v7 §5): four columns. CPU (three wide) and Memory; GPU, Network, Fans, Top processes.

use super::bars::Bars;
use super::chart::{Chart, Fill, Line};
use super::parts::{self, LABEL, SMALL};
use super::{Monitor, Msg, Tab, glyphs};
use crate::data::cpu::GroupKind;
use crate::format;
use crate::history::Series;
use crate::lang::{tr, trf};
use iced::widget::{Space, button, canvas, column, container, row, text};
use iced::{Alignment, Border, Color, Element, Length, Padding};
use minice_glass::{Tokens, fonts};

const GAP: f32 = 10.0;
const POINTS: usize = 60;

pub fn view(m: &Monitor, width: f32) -> Element<'_, Msg> {
    let t = m.tokens();
    let Some(s) = &m.snap else {
        return Space::new().into();
    };
    let col = ((width - 3.0 * GAP) / 4.0).floor();
    let top = row![
        container(cpu(m, t, s)).width(3.0 * col + 2.0 * GAP).height(Length::Fill),
        container(memory(m, t, s)).width(Length::Fill).height(Length::Fill),
    ]
    .spacing(GAP)
    .height(330);
    let mut bottom = row![].spacing(GAP).height(Length::Fill);
    if let Some(g) = gpu(m, t, s) {
        bottom = bottom.push(container(g).width(col).height(Length::Fill));
    }
    bottom = bottom.push(container(network(m, t, s)).width(Length::Fill).height(Length::Fill));
    bottom = bottom.push(container(super::fans::card(&m.fans, t, &s.fans, m.moving())).width(col).height(Length::Fill));
    bottom = bottom.push(container(top_processes(m, t)).width(col).height(Length::Fill));
    column![top, bottom].spacing(GAP).into()
}

fn pad() -> Padding {
    Padding::new(18.0)
}

/// A gliding chart of the last minute of `series`.
fn spark<'a>(m: &Monitor, t: &Tokens, lines: Vec<(&Series, Color, f32, bool, Fill)>, max: f32, height: f32) -> Element<'a, Msg> {
    let lines = lines
        .into_iter()
        .map(|(s, color, width, dashed, fill)| Line { values: s.buckets(1, POINTS + 2, m.hist.seq).0, color, width, dashed, fill })
        .collect();
    let c = Chart { lines, max, slots: POINTS, glide: m.glide(), grid: vec![0.5, 1.0], grid_color: t.white(0.06) };
    canvas(c).width(Length::Fill).height(height).into()
}

fn cpu<'a>(m: &'a Monitor, t: &Tokens, s: &crate::data::sampler::Snapshot) -> Element<'a, Msg> {
    let c = &s.cpu;
    let mut sub = Vec::new();
    if let Some(ghz) = c.clock_ghz {
        sub.push(trf("{n} GHz", &[("n", &crate::lang::decimal(format!("{ghz:.2}")))]));
    }
    if let Some(temp) = c.temp_c {
        sub.push(format!("{temp:.0} °C"));
    }
    // clock · temperature, and under it the CPU's cooling: radiator fans · pump (air: the CPU fan alone)
    let mut right =
        column![parts::big(t, format::pct(c.total)), text(sub.join(" · ")).size(SMALL).color(t.muted)].spacing(2).align_x(Alignment::End);
    if let Some(cooling) = super::fans::cpu_line(&m.fans, t, &s.fans, m.moving()) {
        right = right.push(cooling);
    }
    let head = row![parts::heading(t, tr("CPU"), c.model.to_string()), right].spacing(12);
    let chart = spark(m, t, vec![(&m.hist.cpu, t.accent, 1.8, false, Fill::Fade(0.34))], 1.0, 112.0);

    let mut groups = row![].spacing(28).align_y(Alignment::End);
    for g in c.groups.iter() {
        let cores: Vec<Vec<f32>> = g
            .cores
            .iter()
            .map(|core| core.threads.iter().map(|&i| m.threads.get(i).map(|tw| m.eased(tw)).unwrap_or(0.0)).collect())
            .collect();
        let bars = Bars { cores, track: t.track, fill: t.accent };
        let size = bars.size();
        let glyph = match g.kind {
            GroupKind::VCache => glyphs::LAYERS,
            GroupKind::Frequency => glyphs::BOLT,
            GroupKind::All => glyphs::CPU,
        };
        let avg = format::pct(c.group_avg(g));
        groups = groups.push(
            column![
                row![parts::icon(glyph, 18.0, 1.6, t.muted), canvas(bars).width(size.width).height(size.height)]
                    .spacing(8)
                    .align_y(Alignment::Center),
                row![
                    Space::new().width(26),
                    text(format!("{} · ", g.kind.label())).size(SMALL).color(t.muted),
                    text(avg).size(SMALL).color(t.ink)
                ],
            ]
            .spacing(8),
        );
    }
    let counts = m.counts.unwrap_or_default();
    let stat = |k: &'static str, v: String| {
        row![text(k).size(SMALL).color(t.muted).width(Length::Fill), text(v).size(SMALL).color(t.ink)].spacing(16)
    };
    let stats = column![
        stat(tr("Processes"), format::count(counts.processes as u64)),
        stat(tr("Threads"), format::count(counts.threads as u64)),
        stat(tr("Load"), format::load(s.load)),
        stat(tr("Uptime"), format::uptime(s.uptime_s)),
    ]
    .spacing(6)
    .width(140);
    let bottom = row![groups, Space::new().width(Length::Fill), stats].align_y(Alignment::End);
    parts::card(t, column![head, Space::new().height(10), chart, Space::new().height(Length::Fill), bottom], pad())
}

fn memory<'a>(m: &'a Monitor, t: &Tokens, s: &crate::data::sampler::Snapshot) -> Element<'a, Msg> {
    let mem = &s.mem;
    let head = row![
        parts::heading(t, tr("Memory"), s.ram_label.to_string()),
        column![
            parts::big(t, format::pct(mem.used_fraction())),
            text(trf("{used} of {total} GB", &[("used", &format::gb(mem.apps)), ("total", &format::gb(mem.total))]))
                .size(SMALL)
                .color(t.muted)
        ]
        .spacing(2)
        .align_x(Alignment::End)
    ]
    .spacing(12);
    let soft = t.accent_at(0.4);
    let bar = parts::bar(t.track, 12.0, 6.0, &[(m.eased(&m.mem_apps), t.accent), (m.eased(&m.mem_cache), soft)]);
    let legend_row = |c: Color, k: &'static str, v: u64| {
        row![parts::dot(c), text(k).size(LABEL).color(t.muted).width(Length::Fill), text(format::mem(v)).size(LABEL).color(t.ink)]
            .spacing(8)
            .align_y(Alignment::Center)
    };
    let legend = column![
        legend_row(t.accent, tr("Apps"), mem.apps),
        legend_row(soft, tr("Cache"), mem.cache),
        legend_row(t.track, tr("Free"), mem.free)
    ]
    .spacing(6);
    let chart = spark(m, t, vec![(&m.hist.mem, t.accent, 1.8, false, Fill::Fade(0.3))], mem.total as f32, 76.0);
    let foot: Element<'a, Msg> = match (s.zram, mem.swap_total) {
        (Some(z), _) => row![
            text("zram").size(SMALL).color(t.muted).width(Length::Fill),
            text(trf("{used} of {total}", &[("used", &format::mem(z.stored)), ("total", &format::mem(z.size))])).size(SMALL).color(t.ink)
        ]
        .into(),
        (None, total) if total > 0 => row![
            text(tr("Swap")).size(SMALL).color(t.muted).width(Length::Fill),
            text(trf("{used} of {total}", &[("used", &format::mem(mem.swap_used)), ("total", &format::mem(total))]))
                .size(SMALL)
                .color(t.ink)
        ]
        .into(),
        _ => Space::new().into(),
    };
    parts::card(
        t,
        column![
            head,
            Space::new().height(14),
            bar,
            Space::new().height(12),
            legend,
            Space::new().height(14),
            chart,
            Space::new().height(Length::Fill),
            foot
        ],
        pad(),
    )
}

fn gpu<'a>(m: &'a Monitor, t: &Tokens, s: &crate::data::sampler::Snapshot) -> Option<Element<'a, Msg>> {
    let g = s.gpu.as_ref()?;
    let r = &g.reading;
    let head =
        row![parts::heading(t, tr("GPU"), g.name.to_string()), parts::big(t, r.busy.map(format::pct).unwrap_or_default())].spacing(12);
    let chart = spark(m, t, vec![(&m.hist.gpu, t.accent, 1.8, false, Fill::Fade(0.3))], 1.0, 100.0);
    let mut foot = column![].spacing(8);
    if let (Some(used), Some(total)) = (r.vram_used, r.vram_total) {
        foot = foot
            .push(row![
                text(tr("VRAM")).size(LABEL).color(t.muted).width(Length::Fill),
                text(trf("{used} of {total} GB", &[("used", &format::gb(used)), ("total", &format::gb_total(total))]))
                    .size(LABEL)
                    .color(t.ink)
            ])
            .push(parts::bar(t.track, 6.0, 3.0, &[(m.eased(&m.vram), t.accent)]));
    }
    let temp = r.temp_c.map(|c| format!("{c:.0} °C")).unwrap_or_default();
    let power = r.power_w.map(|w| trf("{n} W", &[("n", &format!("{w:.0}"))])).unwrap_or_default();
    // temperature · GPU fan (or "Stopped" with a still fan) · power
    let mut last = row![text(temp).size(SMALL).color(t.muted), Space::new().width(Length::Fill)].align_y(Alignment::Center);
    if let Some(fan) = super::fans::gpu_line(&m.fans, t, &s.fans, g.hwmon.as_deref(), m.moving()) {
        last = last.push(fan).push(Space::new().width(Length::Fill));
    }
    foot = foot.push(last.push(text(power).size(SMALL).color(t.muted)));
    Some(parts::card(t, column![head, Space::new().height(12), chart, Space::new().height(Length::Fill), foot], pad()))
}

fn network<'a>(m: &'a Monitor, t: &Tokens, s: &crate::data::sampler::Snapshot) -> Element<'a, Msg> {
    let n = &s.net;
    let kind = n.kind.map(|k| k.label()).unwrap_or(tr("Not connected"));
    let head = row![parts::heading(t, tr("Network"), kind.to_string()), parts::big(t, format::rate_mb(n.rx_bps))].spacing(12);
    let max = format::nice_rate_ceil(m.hist.rx.max_last(POINTS + 1).max(m.hist.tx.max_last(POINTS + 1)).max(64.0 * 1024.0) as f64) as f32;
    let chart = spark(m, t, vec![(&m.hist.tx, t.muted, 1.5, true, Fill::None), (&m.hist.rx, t.accent, 1.8, false, Fill::None)], max, 100.0);
    let legend_row = |sw: Element<'a, Msg>, k: &'static str, v: f64| {
        row![sw, text(k).size(LABEL).color(t.muted).width(Length::Fill), text(format::rate_mb(v)).size(LABEL).color(t.ink)]
            .spacing(8)
            .align_y(Alignment::Center)
    };
    let foot = column![
        legend_row(parts::swatch(t.accent, false), tr("Download"), n.rx_bps),
        legend_row(parts::swatch(t.muted, true), tr("Upload"), n.tx_bps),
        row![
            text(tr("Today")).size(SMALL).color(t.muted).width(Length::Fill),
            text(format!("{} ↓ · {} ↑", format::total(n.today.rx), format::total(n.today.tx))).size(SMALL).color(t.muted)
        ],
    ]
    .spacing(6);
    parts::card(t, column![head, Space::new().height(12), chart, Space::new().height(Length::Fill), foot], pad())
}

fn top_processes<'a>(m: &'a Monitor, t: &Tokens) -> Element<'a, Msg> {
    let ink = t.ink;
    let white8 = t.white(0.08);
    let all = button(
        row![text(tr("All")).size(LABEL).font(fonts::MEDIUM), parts::icon(glyphs::CHEVRON_RIGHT, 14.0, 1.7, t.ink)]
            .spacing(2)
            .align_y(Alignment::Center),
    )
    .height(28)
    .padding(Padding { top: 0.0, right: 6.0, bottom: 0.0, left: 10.0 })
    .on_press(Msg::Tab(Tab::Processes))
    .style(move |_, st| button::Style {
        background: matches!(st, button::Status::Hovered | button::Status::Pressed).then(|| white8.into()),
        text_color: ink,
        border: Border { radius: 999.0.into(), ..Default::default() },
        ..Default::default()
    });
    let head = row![text(tr("Top processes")).size(LABEL).color(t.muted).width(Length::Fill), all]
        .align_y(Alignment::Center)
        .padding(Padding { right: 4.0, ..Padding::ZERO });
    let th = |s: &'static str, p: u16, right: bool| {
        let tx = text(s).size(SMALL).font(fonts::MEDIUM).color(t.muted);
        let c = container(tx).width(Length::FillPortion(p)).height(26).center_y(26);
        if right {
            c.align_x(iced::alignment::Horizontal::Right).padding([0, 8])
        } else {
            c.padding(Padding { right: 8.0, ..Padding::ZERO })
        }
    };
    let mut table = column![row![th(tr("Name"), 58, false), th(tr("CPU"), 20, true), th(tr("Memory"), 22, true)]];
    let mut apps: Vec<&crate::data::apps::App> = m.apps.iter().collect();
    apps.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.mem.cmp(&a.mem)));
    for a in apps.into_iter().take(6) {
        let fallback = super::processes::fallback_glyph(a);
        let name = row![
            parts::app_tile(t, a.icon_path.as_deref(), fallback, 24.0),
            text(a.name.clone()).size(LABEL).color(t.ink).wrapping(text::Wrapping::None)
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let cell = |e: Element<'a, Msg>, p: u16| container(e).width(Length::FillPortion(p)).height(34).center_y(34);
        let line = row![
            cell(name.into(), 58).padding(Padding { right: 8.0, ..Padding::ZERO }).clip(true),
            // numbers on one line: a four-column Overview leaves this card a quarter of the window
            cell(text(format::pct_fine(a.cpu)).size(LABEL).color(t.ink).wrapping(text::Wrapping::None).into(), 20)
                .align_x(iced::alignment::Horizontal::Right)
                .padding([0, 8]),
            cell(text(format::mem(a.mem)).size(LABEL).color(t.muted).wrapping(text::Wrapping::None).into(), 22)
                .align_x(iced::alignment::Horizontal::Right)
                .padding(Padding { left: 4.0, right: 8.0, ..Padding::ZERO }),
        ];
        // The same menu as a row of the Processes table.
        table = table.push(iced::widget::mouse_area(line).on_right_press(Msg::RowMenu(super::Pick::App(a.key.clone()))));
    }
    parts::card(t, column![head, Space::new().height(6), table], Padding { top: 14.0, right: 10.0, bottom: 10.0, left: 18.0 })
}
