//! SEH + Rust panic boundary for hooks, main-thread pumps, and overlay rendering.
//!
//! Uses a tiny MSVC C helper (`seh_guard.c`) compiled by `build.rs` to catch hardware
//! exceptions (access violations, divide-by-zero, etc.) with `__try/__except`, while
//! `catch_unwind` catches Rust panics under `panic = "unwind"`.

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU32, Ordering};

extern "C" {
    fn seh_call(f: unsafe extern "C" fn(*mut c_void), ctx: *mut c_void) -> u32;
}

const MAX_SEH_LOGS: u32 = 32;
static SEH_LOG_COUNT: AtomicU32 = AtomicU32::new(0);

fn log_limited(msg: &str) {
    let n = SEH_LOG_COUNT.fetch_add(1, Ordering::Relaxed);
    if n < MAX_SEH_LOGS {
        crate::tools::log(msg);
    } else if n == MAX_SEH_LOGS {
        crate::tools::log("[seh] further exception logs suppressed");
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic payload".to_string()
    }
}

struct CallCtx<F, R> {
    f: Option<F>,
    out: Option<std::thread::Result<R>>,
}

unsafe extern "C" fn trampoline<F, R>(raw: *mut c_void)
where
    F: FnOnce() -> R,
{
    let ctx = &mut *(raw as *mut CallCtx<F, R>);
    if let Some(f) = ctx.f.take() {
        ctx.out = Some(catch_unwind(AssertUnwindSafe(f)));
    }
}

/// Execute `f` inside both an MSVC SEH `__try/__except` frame and `catch_unwind`.
/// Returns `default` if a hardware exception or Rust panic occurs.
pub fn guard<R, F: FnOnce() -> R>(label: &str, default: R, f: F) -> R {
    let mut ctx = CallCtx {
        f: Some(f),
        out: None,
    };
    let code = unsafe { seh_call(trampoline::<F, R>, &mut ctx as *mut _ as *mut c_void) };
    if code != 0 {
        log_limited(&format!("[seh] caught exception 0x{code:08x} in {label}"));
        return default;
    }
    match ctx.out {
        Some(Ok(v)) => v,
        Some(Err(payload)) => {
            log_limited(&format!(
                "[seh] caught panic in {label}: {}",
                panic_message(payload)
            ));
            default
        }
        None => default,
    }
}

/// Execute `f` inside both SEH and `catch_unwind`. Returns `true` if clean, `false` if faulted.
pub fn guard_void<F: FnOnce()>(label: &str, f: F) -> bool {
    guard(label, false, || {
        f();
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_catches_rust_panic() {
        let got = guard("test::panic", 42, || -> i32 {
            panic!("boom");
        });
        assert_eq!(got, 42);
        let ok = guard_void("test::panic_void", || {
            panic!("boom void");
        });
        assert!(!ok);
    }

    #[test]
    fn guard_catches_null_deref_seh() {
        let got = guard("test::null_deref", 99u32, || unsafe {
            let p: *const u32 = std::ptr::null();
            std::ptr::read_volatile(p)
        });
        assert_eq!(got, 99u32);
    }
}
