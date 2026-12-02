#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "--scan-vst3" {
        std::process::exit(chordlive_lib::scan_vst3_main(&args[2]));
    }
    chordlive_lib::run()
}
