//! Loading a VST3 module (DLL / .so) and reading its plugin factory.
use libloading::Library;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use vst3::Steinberg::{
    kResultOk, IPluginFactory, IPluginFactory2, IPluginFactory2Trait, IPluginFactoryTrait, PClassInfo, PClassInfo2,
};
use vst3::ComPtr;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginInfo {
    pub path: String,
    pub name: String,
    pub vendor: String,
    /// 32 hex chars
    pub cid: String,
    pub sub_categories: String,
}

/// Resolve the loadable binary of a `.vst3` (single file on Windows, or a bundle directory).
pub fn module_binary(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let arch_dirs: &[(&str, &str)] = if cfg!(target_os = "windows") {
        &[("x86_64-win", "vst3"), ("x86_64-win", "dll")]
    } else if cfg!(target_os = "macos") {
        &[("MacOS", "")]
    } else {
        &[("x86_64-linux", "so"), ("aarch64-linux", "so")]
    };
    for (dir, ext) in arch_dirs {
        let name = if ext.is_empty() { stem.clone() } else { format!("{stem}.{ext}") };
        let p = path.join("Contents").join(dir).join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// A loaded module. Dropping it calls the exit function then unloads the library.
pub struct Module {
    lib: Option<Library>,
    exit: Option<unsafe extern "C" fn() -> bool>,
    factory: Option<ComPtr<IPluginFactory>>,
}

type GetFactory = unsafe extern "system" fn() -> *mut IPluginFactory;

unsafe impl Send for Module {}
unsafe impl Sync for Module {}

impl Module {
    pub fn load(path: &Path) -> Result<Module, String> {
        let bin = module_binary(path).ok_or_else(|| format!("no loadable binary in {}", path.display()))?;
        unsafe {
            let lib = Library::new(&bin).map_err(|e| format!("cannot load {}: {e}", bin.display()))?;
            // Entry/exit hooks: ModuleEntry/ModuleExit (Linux), InitDll/ExitDll (Windows, optional), bundleEntry (macOS).
            let (entry_name, exit_name): (&[u8], &[u8]) = if cfg!(target_os = "windows") {
                (b"InitDll\0", b"ExitDll\0")
            } else if cfg!(target_os = "macos") {
                (b"bundleEntry\0", b"bundleExit\0")
            } else {
                (b"ModuleEntry\0", b"ModuleExit\0")
            };
            if let Ok(entry) = lib.get::<unsafe extern "C" fn(*mut std::ffi::c_void) -> bool>(entry_name) {
                if !entry(std::ptr::null_mut()) {
                    return Err("plugin entry point refused to initialise".into());
                }
            }
            let exit = lib.get::<unsafe extern "C" fn() -> bool>(exit_name).ok().map(|s| *s);
            let get: GetFactory = *lib
                .get::<GetFactory>(b"GetPluginFactory\0")
                .map_err(|_| "not a VST3 module (no GetPluginFactory)".to_string())?;
            let raw = get();
            let factory = ComPtr::from_raw(raw).ok_or("plugin returned no factory")?;
            Ok(Module { lib: Some(lib), exit, factory: Some(factory) })
        }
    }

    pub fn factory(&self) -> &ComPtr<IPluginFactory> {
        self.factory.as_ref().expect("factory alive until drop")
    }

    /// All classes in the factory (vendor/subcategories when the factory supports `IPluginFactory2`).
    pub fn classes(&self, path: &Path) -> Vec<PluginInfo> {
        let mut out = Vec::new();
        unsafe {
            let n = self.factory().countClasses();
            let f2 = self.factory().cast::<IPluginFactory2>();
            for i in 0..n {
                let (cid, category, name, sub, vendor);
                if let Some(f2) = &f2 {
                    let mut ci: PClassInfo2 = std::mem::zeroed();
                    if f2.getClassInfo2(i, &mut ci) != kResultOk {
                        continue;
                    }
                    cid = ci.cid;
                    category = cstr(&ci.category);
                    name = cstr(&ci.name);
                    sub = cstr(&ci.subCategories);
                    vendor = cstr(&ci.vendor);
                } else {
                    let mut ci: PClassInfo = std::mem::zeroed();
                    if self.factory().getClassInfo(i, &mut ci) != kResultOk {
                        continue;
                    }
                    cid = ci.cid;
                    category = cstr(&ci.category);
                    name = cstr(&ci.name);
                    sub = String::new();
                    vendor = String::new();
                }
                if category != "Audio Module Class" {
                    continue;
                }
                out.push(PluginInfo {
                    path: path.to_string_lossy().into_owned(),
                    name,
                    vendor,
                    cid: cid.iter().map(|b| format!("{:02X}", *b as u8)).collect(),
                    sub_categories: sub,
                });
            }
        }
        out
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            // Release the factory before the library goes away.
            self.factory.take();
            if let Some(exit) = self.exit {
                exit();
            }
        }
        self.lib.take();
    }
}

fn cstr(a: &[i8]) -> String {
    let bytes: Vec<u8> = a.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn is_instrument(p: &PluginInfo) -> bool {
    p.sub_categories.split('|').any(|c| c.eq_ignore_ascii_case("Instrument"))
}
