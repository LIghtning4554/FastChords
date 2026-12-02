//! `cargo run --release -p chord_engine --example bench` — engine cost per analysis.
use chord_engine::{analyze_notes, SpellOptions};
use std::time::Instant;

fn main() {
    let chords: [&[u8]; 6] = [&[48, 52, 55], &[45, 48, 52, 55], &[43, 47, 50, 53], &[41, 57, 60, 64], &[50, 53, 57, 60, 64], &[46, 53, 58, 62, 65, 69]];
    let o = SpellOptions::default();
    let n = 200_000;
    let mut worst = 0u128;
    let t = Instant::now();
    let mut sink = 0usize;
    for i in 0..n {
        let s = Instant::now();
        sink += analyze_notes(chords[i % chords.len()], &o).alternatives.len();
        worst = worst.max(s.elapsed().as_nanos());
    }
    let el = t.elapsed();
    println!("{n} analyses: mean {:.2} µs, worst {:.1} µs (sink {sink})", el.as_secs_f64() * 1e6 / n as f64, worst as f64 / 1000.0);
}
