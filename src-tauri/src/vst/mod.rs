//! VST3 instrument hosting.
pub mod module;
pub mod gui;
pub mod host;
pub mod scan;
pub mod stream;

use crate::pipeline::{Emitter, Event};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Rescan in a background thread (no-op if a scan is already running). Emits `Event::Vst` as it goes.
pub fn rescan(em: Emitter, cache_path: PathBuf, extra_dirs: Vec<String>, force: bool, busy: Arc<AtomicBool>) {
    if busy.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::Builder::new()
        .name("vst-scan".into())
        .spawn(move || {
            let exe = std::env::current_exe().unwrap_or_default();
            let mut dirs = scan::default_dirs();
            dirs.extend(extra_dirs.iter().map(PathBuf::from));
            let mut cache = scan::Cache::load(&cache_path);
            let known = cache.instruments();
            em.emit(Event::Vst { scanning: true, progress: None, plugins: known.clone() });
            scan::scan(&exe, &dirs, &mut cache, force, |name| {
                em.emit(Event::Vst { scanning: true, progress: Some(name.to_string()), plugins: known.clone() })
            });
            cache.save(&cache_path);
            crate::dlog!("vst scan done: {} instruments", cache.instruments().len());
            em.emit(event(&cache, false, None));
            busy.store(false, Ordering::SeqCst);
        })
        .expect("spawn vst scan thread");
}

pub fn event(cache: &scan::Cache, scanning: bool, progress: Option<String>) -> Event {
    Event::Vst { scanning, progress, plugins: cache.instruments() }
}

pub fn cached_event(cache_path: &PathBuf) -> Event {
    event(&scan::Cache::load(cache_path), false, None)
}
