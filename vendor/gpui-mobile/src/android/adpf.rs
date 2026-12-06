//! Android Dynamic Performance Framework (ADPF) hint session resolved at runtime.
//!
//! All symbols are looked up via `dlsym` on API 33+ so the binary continues to load
//! on API 29–32 devices.

#![allow(unsafe_code)]

use std::{
    cell::RefCell,
    ffi::c_void,
    sync::OnceLock,
    time::{Duration, Instant},
};

const TARGET_DURATION_NS: i64 = 12_000_000;
const INPUT_BOOST_DURATION_NS: i64 = 18_000_000;
const IDLE_BOOST_THRESHOLD: Duration = Duration::from_millis(100);

type GetManagerFn = unsafe extern "C" fn() -> *mut c_void;
type CreateSessionFn = unsafe extern "C" fn(*mut c_void, *const i32, usize, i64) -> *mut c_void;
type ReportActualWorkDurationFn = unsafe extern "C" fn(*mut c_void, i64) -> i32;
type CloseSessionFn = unsafe extern "C" fn(*mut c_void);

struct Api {
    get_manager: GetManagerFn,
    create_session: CreateSessionFn,
    report_duration: ReportActualWorkDurationFn,
    close_session: CloseSessionFn,
}

fn adpf_allowed() -> bool {
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    *ALLOWED.get_or_init(|| {
        unsafe extern "C" {
            fn __system_property_get(
                name: *const std::ffi::c_char,
                value: *mut std::ffi::c_char,
            ) -> i32;
        }
        let mut value = [0u8; 92];
        let len = unsafe {
            __system_property_get(c"debug.screenroom.adpf".as_ptr(), value.as_mut_ptr().cast())
        };
        len != 1 || value[0] != b'0'
    })
}

fn load_symbol(name: &[u8]) -> *mut c_void {
    debug_assert_eq!(name.last().copied(), Some(0));
    unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr().cast()) }
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        if !adpf_allowed() {
            log::info!("ADPF disabled by debug.screenroom.adpf=0");
            return None;
        }
        let level = unsafe { ndk_sys::android_get_device_api_level() };
        if level < 33 {
            log::debug!("Skipping ADPF on API {level}");
            return None;
        }
        let get_manager = load_symbol(b"APerformanceHint_getManager\0");
        let create_session = load_symbol(b"APerformanceHint_createSession\0");
        let report_duration = load_symbol(b"APerformanceHint_reportActualWorkDuration\0");
        let close_session = load_symbol(b"APerformanceHint_closeSession\0");
        if get_manager.is_null()
            || create_session.is_null()
            || report_duration.is_null()
            || close_session.is_null()
        {
            log::debug!("ADPF symbols unavailable on API {level}");
            return None;
        }
        Some(Api {
            get_manager: unsafe { std::mem::transmute::<*mut c_void, GetManagerFn>(get_manager) },
            create_session: unsafe {
                std::mem::transmute::<*mut c_void, CreateSessionFn>(create_session)
            },
            report_duration: unsafe {
                std::mem::transmute::<*mut c_void, ReportActualWorkDurationFn>(report_duration)
            },
            close_session: unsafe {
                std::mem::transmute::<*mut c_void, CloseSessionFn>(close_session)
            },
        })
    })
    .as_ref()
}

struct HintSession {
    api: &'static Api,
    session: *mut c_void,
    last_report: Option<Instant>,
}

impl Drop for HintSession {
    fn drop(&mut self) {
        if !self.session.is_null() {
            unsafe { (self.api.close_session)(self.session) };
        }
    }
}

impl HintSession {
    fn try_create() -> Option<Self> {
        let api = api()?;
        let manager = unsafe { (api.get_manager)() };
        if manager.is_null() {
            log::debug!("APerformanceHint_getManager returned null");
            return None;
        }
        let tid = unsafe { libc::syscall(libc::SYS_gettid) } as i32;
        if tid <= 0 {
            return None;
        }
        let session = unsafe { (api.create_session)(manager, &tid, 1, TARGET_DURATION_NS) };
        if session.is_null() {
            log::debug!("APerformanceHint_createSession returned null");
            return None;
        }
        log::info!("ADPF hint session created for tid={tid} target=12ms");
        Some(Self {
            api,
            session,
            last_report: None,
        })
    }

    fn report(&mut self, duration_ns: i64, now: Instant) {
        self.last_report = Some(now);
        unsafe { (self.api.report_duration)(self.session, duration_ns) };
    }
}

enum SessionState {
    Uninit,
    Active(HintSession),
    Unavailable,
}

thread_local! {
    static SESSION: RefCell<SessionState> = const { RefCell::new(SessionState::Uninit) };
}

fn with_session(f: impl FnOnce(&mut HintSession)) {
    SESSION.with(|slot| {
        let mut state = slot.borrow_mut();
        if matches!(*state, SessionState::Uninit) {
            *state = match HintSession::try_create() {
                Some(session) => SessionState::Active(session),
                None => SessionState::Unavailable,
            };
        }
        if let SessionState::Active(session) = &mut *state {
            f(session);
        }
    });
}

/// Hints a workload ramp when D-pad input arrives after an idle pause so PowerHAL
/// can begin raising clocks before GPUI preparation and Vulkan submission.
pub(crate) fn on_input() {
    with_session(|session| {
        let now = Instant::now();
        let idle = session
            .last_report
            .is_none_or(|last| now.duration_since(last) >= IDLE_BOOST_THRESHOLD);
        if idle {
            session.report(INPUT_BOOST_DURATION_NS, now);
        }
    });
}

/// Reports the measured GPUI frame callback duration to ADPF.
pub(crate) fn report_frame(duration: Duration) {
    with_session(|session| {
        let nanos = duration.as_nanos().clamp(1_000_000, 100_000_000) as i64;
        session.report(nanos, Instant::now());
    });
}
