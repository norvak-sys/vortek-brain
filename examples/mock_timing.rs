//! Dispatch overhead only. No parsing, telemetry, transport or model.
use ferrum_jarvis::{
    conversation::Intent,
    providers::{Mock, Provider},
};
use std::{hint::black_box, time::Instant};
fn main() {
    let mock = Mock;
    let provider = black_box(&mock as &dyn Provider);
    let mut samples = [0f64; 101];
    for ns in &mut samples {
        let t = Instant::now();
        for _ in 0..100_000 {
            let result = provider.respond(black_box(Intent::Gpu));
            assert_eq!(black_box(result), Ok(Intent::Gpu));
        }
        *ns = t.elapsed().as_secs_f64() * 1e9 / 100_000.;
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "Mock only, 101 batches x 100000 calls, batch means in ns/call: median {:.3}, p95 {:.3}",
        samples[50], samples[95]
    );
}
