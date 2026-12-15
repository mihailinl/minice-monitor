mod config;
mod data;
mod format;
mod history;
mod lang;
mod single;
mod ui;

use std::sync::Arc;
use std::time::Duration;

fn main() {
    #[cfg(feature = "profile")]
    minice_glass::profile::from_env("MINICE_MONITOR_PPROF");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--bench") {
        let secs: u64 = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(30);
        let demand = match args.get(i + 2).map(String::as_str) {
            Some("top") => data::sampler::Demand::Top,
            Some("none") => data::sampler::Demand::None,
            _ => data::sampler::Demand::All,
        };
        bench(secs, demand);
        return;
    }
    let mut tab: Option<ui::Tab> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let value = match a.split_once('=') {
            Some(("--tab", v)) => Some(v.to_string()),
            _ if a == "--tab" => it.next().cloned(),
            _ => None,
        };
        if a == "--help" || a == "-h" {
            println!("minice-monitor [--tab overview|processes|history|services] [--bench SECONDS [all|top|none]]");
            return;
        }
        if let Some(v) = value {
            match ui::Tab::parse(&v) {
                Some(t) => tab = Some(t),
                None => {
                    eprintln!("minice-monitor: unknown tab '{v}' (overview, processes, history, services)");
                    std::process::exit(2);
                }
            }
        }
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let bus = match single::claim(tab.map(|t| t.label()), tx) {
        single::Claim::Forwarded => return,
        single::Claim::Primary(conn) => Some(conn),
        single::Claim::NoBus => None,
    };
    ui::set_show_requests(rx);
    let result = ui::run(tab.unwrap_or_default());
    drop(bus);
    if let Err(e) = result {
        eprintln!("minice-monitor: {e}");
        std::process::exit(1);
    }
}

/// Samples like the app does, without a window, and prints the sampler's own cost.
fn bench(secs: u64, demand: data::sampler::Demand) {
    let index = Arc::new(data::desktop::Index::load(&data::desktop::application_dirs()));
    let mut s = data::sampler::Sampler::new(data::Root::system(), index, None);
    let mut cpu = Vec::new();
    let mut warm = (0.0, std::time::Instant::now());
    for n in 0..secs {
        if n == 3 {
            warm = (process_cpu_s(), std::time::Instant::now());
        }
        let t = std::time::Instant::now();
        let snap = s.sample(demand, false);
        let took = t.elapsed();
        cpu.push(snap.self_cpu);
        let apps = snap.apps.as_ref().map(|a| a.len()).unwrap_or(0);
        eprintln!(
            "tick {:>3}: {:>5.1} ms, self cpu {:>5.2} % of a core, {} processes in {} apps",
            snap.seq,
            took.as_secs_f64() * 1e3,
            snap.self_cpu * 100.0,
            snap.counts.map(|c| c.processes).unwrap_or(0),
            apps
        );
        std::thread::sleep(Duration::from_secs(1).saturating_sub(took));
    }
    let _ = cpu;
    let used = process_cpu_s() - warm.0;
    let wall = warm.1.elapsed().as_secs_f64();
    println!("self cpu after warm-up: {:.2} % of one core ({:.1} ms per second)", used / wall * 100.0, used / wall * 1e3);
}

fn process_cpu_s() -> f64 {
    // SAFETY: clock_gettime writes into the local struct.
    unsafe {
        let mut t: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t);
        t.tv_sec as f64 + t.tv_nsec as f64 * 1e-9
    }
}
