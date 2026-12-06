//! Opt-in Android ATrace spans for individual frame phases.
//!
//! The Android host already brackets a whole GPUI frame and the renderer's
//! draw call. Splitting the draw into acquire, encode, submit, and present
//! shows which of those phases owns the time that misses a refresh.
//!
//! A span costs one `ATrace_isEnabled` call when no trace is running, so the
//! instrumentation stays enabled in normal builds. Off Android the scope is a
//! no-op that the compiler removes.

use std::ffi::CStr;

#[cfg(target_os = "android")]
pub struct FrameTrace(());

#[cfg(target_os = "android")]
impl FrameTrace {
    pub fn enabled() -> bool {
        unsafe { ndk_sys::ATrace_isEnabled() }
    }

    pub fn counter(name: &CStr, value: i64) {
        unsafe { ndk_sys::ATrace_setCounter(name.as_ptr(), value) }
    }

    /// Begin a named section, or return `None` when tracing is off.
    #[inline]
    pub fn begin(name: &CStr) -> Option<Self> {
        // SAFETY: the name is a NUL-terminated literal that outlives the call.
        unsafe {
            if ndk_sys::ATrace_isEnabled() {
                ndk_sys::ATrace_beginSection(name.as_ptr());
                return Some(Self(()));
            }
        }
        None
    }
}

#[cfg(target_os = "android")]
impl Drop for FrameTrace {
    fn drop(&mut self) {
        // SAFETY: sections are strictly nested on the calling thread.
        unsafe { ndk_sys::ATrace_endSection() }
    }
}

#[cfg(not(target_os = "android"))]
pub struct FrameTrace(core::marker::PhantomData<()>);

#[cfg(not(target_os = "android"))]
impl FrameTrace {
    #[inline]
    pub fn begin(_name: &CStr) -> Option<Self> {
        None
    }
}
