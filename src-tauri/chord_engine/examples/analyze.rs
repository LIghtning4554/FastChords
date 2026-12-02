//! CLI: `cargo run -p chord_engine --example analyze -- 60 64 67` prints the analysis as JSON.
//! Used for UI fixtures and quick experiments.
use chord_engine::{analyze_notes, SpellOptions};

fn main() {
    let notes: Vec<u8> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    println!("{}", serde_json::to_string(&analyze_notes(&notes, &SpellOptions::default())).unwrap());
}
