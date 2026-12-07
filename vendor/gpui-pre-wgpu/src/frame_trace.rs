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

    /// Correlate BOOTTIME ATrace stamps with MONOTONIC SurfaceFlinger history.
    pub fn record_clock_offset() {
        fn nanos(clock: u32) -> Option<i64> {
            let mut stamp = std::mem::MaybeUninit::uninit();
            // SAFETY: clock_gettime initializes stamp on success.
            if unsafe { ndk_sys::clock_gettime(clock as _, stamp.as_mut_ptr()) } != 0 {
                return None;
            }
            let stamp = unsafe { stamp.assume_init() };
            Some(stamp.tv_sec as i64 * 1_000_000_000 + stamp.tv_nsec as i64)
        }
        if Self::enabled()
            && let Some(before) = nanos(ndk_sys::CLOCK_BOOTTIME)
            && let Some(monotonic) = nanos(ndk_sys::CLOCK_MONOTONIC)
            && let Some(after) = nanos(ndk_sys::CLOCK_BOOTTIME)
            && after - before <= 50_000
        {
            Self::counter(
                c"GPU BOOTTIME minus MONOTONIC ns",
                before + (after - before) / 2 - monotonic,
            );
        }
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
