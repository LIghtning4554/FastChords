//! Finding VST3 instruments. Each module is probed in a **child process** (`chordlive --scan-vst3 <path>`)
//! with a timeout, so a plugin that hangs or crashes while loading can't take the app down.
use super::module::{is_instrument, Module, PluginInfo};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

pub fn default_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if cfg!(target_os = "windows") {
        if let Some(p) = std::env::var_os("COMMONPROGRAMFILES") {
            v.push(PathBuf::from(p).join("VST3"));
        }
        if let Some(p) = std::env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(p).join("Programs").join("Common").join("VST3"));
        }
    } else if cfg!(target_os = "macos") {
        v.push("/Library/Audio/Plug-Ins/VST3".into());
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(h).join("Library/Audio/Plug-Ins/VST3"));
        }
    } else {
        v.push("/usr/lib/vst3".into());
        v.push("/usr/local/lib/vst3".into());
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(h).join(".vst3"));
        }
    }
    v
}

/// `.vst3` files/bundles under `dir` (vendors often use subfolders, so recurse a few levels).
pub fn find_modules(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let is_vst3 = p.extension().map_or(false, |x| x.eq_ignore_ascii_case("vst3"));
        if is_vst3 {
            out.push(p);
        } else if p.is_dir() && depth > 0 {
            find_modules(&p, depth - 1, out);
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Cache {
    entries: HashMap<String, Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    mtime: u64,
    size: u64,
    classes: Vec<PluginInfo>,
    error: Option<String>,
}

impl Cache {
    pub fn load(path: &Path) -> Cache {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self, path: &Path) {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(path, serde_json::to_vec(self).unwrap());
    }
    /// All cached instruments whose file still exists.
    pub fn instruments(&self) -> Vec<PluginInfo> {
        let mut v: Vec<PluginInfo> = self
            .entries
            .iter()
            .filter(|(p, _)| Path::new(p.as_str()).exists())
            .flat_map(|(_, e)| e.classes.iter().cloned())
            .filter(is_instrument)
            .collect();
        v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        v
    }
}

fn stamp(p: &Path) -> (u64, u64) {
    let md = std::fs::metadata(module_file(p)).ok();
    let m = md.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
    (m.map_or(0, |d| d.as_secs()), md.map_or(0, |m| m.len()))
}

fn module_file(p: &Path) -> PathBuf {
    super::module::module_binary(p).unwrap_or_else(|| p.to_path_buf())
}

/// Child-process entry (`--scan-vst3 <path>`): print the module's classes as JSON on stdout.
pub fn scan_main(path: &str) -> i32 {
    let p = Path::new(path);
    match Module::load(p) {
        Ok(m) => {
            println!("{}", serde_json::to_string(&m.classes(p)).unwrap());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            2
        }
    }
}

/// Probe one module in a child process. Err = timed out / crashed / not a VST3.
fn probe(exe: &Path, module: &Path) -> Result<Vec<PluginInfo>, String> {
    let mut child = Command::new(exe)
        .arg("--scan-vst3")
        .arg(module)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start scanner: {e}"))?;
    let t = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if t.elapsed() > PROBE_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("timed out while loading".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { format!("scanner exited with {status}") } else { err });
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("bad scanner output: {e}"))
}

/// Scan every module in `dirs`, reusing cache entries whose file is unchanged.
/// `progress` is called with the module being probed.
pub fn scan(exe: &Path, dirs: &[PathBuf], cache: &mut Cache, force: bool, mut progress: impl FnMut(&str)) {
    let mut modules = Vec::new();
    for d in dirs {
        find_modules(d, 3, &mut modules);
    }
    for m in &modules {
        let key = m.to_string_lossy().into_owned();
        let (mtime, size) = stamp(m);
        if !force && cache.entries.get(&key).map_or(false, |e| e.mtime == mtime && e.size == size) {
            continue;
        }
        progress(m.file_stem().and_then(|s| s.to_str()).unwrap_or(&key));
        let (classes, error) = match probe(exe, m) {
            Ok(c) => (c, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        cache.entries.insert(key, Entry { mtime, size, classes, error });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_probes_a_real_vst3_if_installed() {
        let mut mods = Vec::new();
        for d in default_dirs() {
            find_modules(&d, 3, &mut mods);
        }
        let Some(m) = mods.iter().find(|m| m.to_string_lossy().contains("Kars")) else {
            eprintln!("skipped: no Kars.vst3 installed");
            return;
        };
        let module = Module::load(m).expect("load");
        let classes = module.classes(m);
        assert!(classes.iter().any(|c| is_instrument(c)), "Kars is an instrument: {classes:?}");
        assert!(classes.iter().all(|c| c.cid.len() == 32));
    }
}
