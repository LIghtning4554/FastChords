//! In-memory `IBStream` for plugin state (also used to sync processor state → controller).
use std::cell::{Cell, UnsafeCell};
use std::ffi::c_void;
use vst3::Steinberg::*;
use vst3::{Class, ComWrapper};

pub struct MemStream {
    data: UnsafeCell<Vec<u8>>,
    pos: Cell<usize>,
}

unsafe impl Send for MemStream {}
unsafe impl Sync for MemStream {}

impl MemStream {
    pub fn new(data: Vec<u8>) -> ComWrapper<MemStream> {
        ComWrapper::new(MemStream { data: UnsafeCell::new(data), pos: Cell::new(0) })
    }
    #[allow(dead_code)] // used for plugin state save (next milestone)
    pub fn bytes(&self) -> Vec<u8> {
        unsafe { (*self.data.get()).clone() }
    }
    pub fn rewind(&self) {
        self.pos.set(0);
    }
}

impl Class for MemStream {
    type Interfaces = (IBStream,);
}

impl IBStreamTrait for MemStream {
    unsafe fn read(&self, buffer: *mut c_void, num_bytes: int32, num_read: *mut int32) -> tresult {
        let d = &*self.data.get();
        let pos = self.pos.get();
        let n = (num_bytes.max(0) as usize).min(d.len().saturating_sub(pos));
        std::ptr::copy_nonoverlapping(d.as_ptr().add(pos), buffer as *mut u8, n);
        self.pos.set(pos + n);
        if !num_read.is_null() {
            *num_read = n as int32;
        }
        kResultOk
    }

    unsafe fn write(&self, buffer: *mut c_void, num_bytes: int32, num_written: *mut int32) -> tresult {
        let d = &mut *self.data.get();
        let pos = self.pos.get();
        let n = num_bytes.max(0) as usize;
        if d.len() < pos + n {
            d.resize(pos + n, 0);
        }
        std::ptr::copy_nonoverlapping(buffer as *const u8, d.as_mut_ptr().add(pos), n);
        self.pos.set(pos + n);
        if !num_written.is_null() {
            *num_written = n as int32;
        }
        kResultOk
    }

    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let len = (*self.data.get()).len() as i64;
        let target = match mode {
            0 => pos,                        // kIBSeekSet
            1 => self.pos.get() as i64 + pos, // kIBSeekCur
            2 => len + pos,                  // kIBSeekEnd
            _ => return kInvalidArgument,
        };
        if target < 0 {
            return kInvalidArgument;
        }
        self.pos.set(target as usize);
        if !result.is_null() {
            *result = target;
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        if !pos.is_null() {
            *pos = self.pos.get() as int64;
        }
        kResultOk
    }
}
