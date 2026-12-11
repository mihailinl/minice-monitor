mod data;

use std::sync::Arc;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--bench") {
        let secs: u64 = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(30);
        bench(secs);
        return;
    }
}

/// Samples like the app does, without a window, and prints the sampler's own cost.
fn bench(secs: u64) {
    let index = Arc::new(data::desktop::Index::load(&data::desktop::application_dirs()));
    let mut s = data::sampler::Sampler::new(data::Root::system(), index, None);
    let mut cpu = Vec::new();
    for _ in 0..secs {
        let t = std::time::Instant::now();
        let snap = s.sample(true);
        let took = t.elapsed();
        cpu.push(snap.self_cpu);
        let apps = snap.apps.as_ref().map(|a| a.len()).unwrap_or(0);
        eprintln!(
            "tick {:>3}: {:>5.1} ms, self cpu {:>5.2} % of a core, {} processes in {} apps",
            snap.seq,
            took.as_secs_f64() * 1e3,
            snap.self_cpu * 100.0,
            snap.counts.processes,
            apps
        );
        std::thread::sleep(Duration::from_secs(1).saturating_sub(took));
    }
    let steady: Vec<f32> = cpu.iter().skip(2).copied().collect();
    let avg = steady.iter().sum::<f32>() / steady.len().max(1) as f32;
    println!("average self cpu after warm-up: {:.2} % of one core", avg * 100.0);
}
