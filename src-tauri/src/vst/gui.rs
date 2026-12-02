//! Plugin editor windows. Windows: the plugin's `IPlugView` is attached to the HWND of a plain Tauri window.
//! Other platforms: not supported yet (the instrument itself still works).
use crate::audio::SharedHandle;
use tauri::AppHandle;

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Mutex};
    use std::time::Duration;
    use tauri::{PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
    use vst3::Steinberg::Vst::*;
    use vst3::Steinberg::*;
    use vst3::{Class, ComPtr, ComRef, ComWrapper};

    static IN_RESIZE: AtomicBool = AtomicBool::new(false);

    struct Frame {
        window: WebviewWindow,
    }
    impl Class for Frame {
        type Interfaces = (IPlugFrame,);
    }
    impl IPlugFrameTrait for Frame {
        unsafe fn resizeView(&self, view: *mut IPlugView, new_size: *mut ViewRect) -> tresult {
            let r = *new_size;
            let (w, h) = ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32);
            IN_RESIZE.store(true, Ordering::SeqCst);
            let _ = self.window.set_size(PhysicalSize::new(w, h));
            IN_RESIZE.store(false, Ordering::SeqCst);
            if let Some(v) = ComRef::from_raw(view) {
                let mut rr = r;
                v.onSize(&mut rr);
            }
            kResultOk
        }
    }

    struct Session {
        view: ComPtr<IPlugView>,
        _frame: ComWrapper<Frame>,
        window: WebviewWindow,
        can_resize: bool,
        _controller: ComPtr<IEditController>,
    }
    unsafe impl Send for Session {}

    static SESSION: Mutex<Option<Session>> = Mutex::new(None);

    fn close_session(destroy: bool) {
        let s = SESSION.lock().unwrap().take();
        if let Some(s) = s {
            unsafe {
                s.view.removed();
                s.view.setFrame(std::ptr::null_mut());
            }
            if destroy {
                let _ = s.window.destroy();
            }
        }
    }

    fn open_main(app: &AppHandle, plugin: &SharedHandle) -> Result<(), String> {
        if let Some(s) = SESSION.lock().unwrap().as_ref() {
            let _ = s.window.show();
            let _ = s.window.set_focus();
            return Ok(());
        }
        let (controller, name) = {
            let g = plugin.lock().unwrap();
            let h = g.as_ref().ok_or("No instrument loaded")?;
            (h.controller.clone().ok_or("This plugin has no editor window")?, h.name.clone())
        };
        unsafe {
            let view = ComPtr::from_raw(controller.createView(ViewType::kEditor)).ok_or("This plugin has no editor window")?;
            if view.isPlatformTypeSupported(kPlatformTypeHWND) != kResultTrue {
                return Err("This plugin's editor is not supported on Windows (no HWND view)".into());
            }
            let mut rect: ViewRect = std::mem::zeroed();
            view.getSize(&mut rect);
            let (w, h) = ((rect.right - rect.left).max(100) as u32, (rect.bottom - rect.top).max(60) as u32);
            let can_resize = view.canResize() == kResultTrue;

            let window = WebviewWindowBuilder::new(app, "vst-gui", WebviewUrl::External("about:blank".parse().unwrap()))
                .title(format!("{name} - ChordLive"))
                .visible(false)
                .build()
                .map_err(|e| format!("cannot create window: {e}"))?;
            let _ = window.set_size(PhysicalSize::new(w, h));
            let _ = window.set_resizable(can_resize);

            let frame = ComWrapper::new(Frame { window: window.clone() });
            view.setFrame(frame.as_com_ref::<IPlugFrame>().ok_or("frame interface")?.as_ptr());
            let hwnd = window.hwnd().map_err(|e| format!("no window handle: {e}"))?;
            if view.attached(hwnd.0 as *mut c_void, kPlatformTypeHWND) != kResultOk {
                view.setFrame(std::ptr::null_mut());
                let _ = window.destroy();
                return Err("The plugin refused to open its editor".into());
            }
            window.on_window_event(move |e| match e {
                WindowEvent::CloseRequested { .. } => close_session(false),
                WindowEvent::Resized(size) if !IN_RESIZE.load(Ordering::SeqCst) => {
                    if let Some(s) = SESSION.lock().unwrap().as_ref() {
                        if s.can_resize {
                            let mut r = ViewRect { left: 0, top: 0, right: size.width as i32, bottom: size.height as i32 };
                            s.view.checkSizeConstraint(&mut r);
                            s.view.onSize(&mut r);
                        }
                    }
                }
                _ => {}
            });
            let _ = window.show();
            *SESSION.lock().unwrap() = Some(Session { view, _frame: frame, window, can_resize, _controller: controller });
        }
        Ok(())
    }

    fn on_main<T: Send + 'static>(app: &AppHandle, f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
        let (tx, rx) = mpsc::channel();
        app.run_on_main_thread(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(15)).map_err(|_| "timed out waiting for the UI thread".to_string())
    }

    pub fn open(app: &AppHandle, plugin: &SharedHandle) -> Result<(), String> {
        let (a, p) = (app.clone(), plugin.clone());
        on_main(app, move || open_main(&a, &p))?
    }

    pub fn close(app: &AppHandle) {
        let _ = on_main(app, || close_session(true));
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn open(_app: &AppHandle, _plugin: &SharedHandle) -> Result<(), String> {
        Err("Plugin windows are currently only supported on Windows".into())
    }
    pub fn close(_app: &AppHandle) {}
}

/// Open (or focus) the plugin's editor window. Call from a non-UI thread.
pub fn open(app: &AppHandle, plugin: &SharedHandle) -> Result<(), String> {
    imp::open(app, plugin)
}

/// Close the editor window if open. Blocks until the UI thread has done it.
pub fn close(app: &AppHandle) {
    imp::close(app)
}
