//! C interface; `include/stremflix.h` documents it and must match.

use crate::{Engine, request};
use anyhow::{Context, Result};
use serde_json::json;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::sync::Arc;
use tokio::runtime::Runtime;

pub struct SfEngine {
    runtime: Runtime,
    engine: Arc<Engine>,
}

type Callback = extern "C" fn(*mut c_void, *const c_char);

/// Answers one call exactly once: dropped unanswered (a panic, the engine closing), it reports an error.
struct Reply {
    context: *mut c_void,
    callback: Option<Callback>,
}

// The header tells callers the callback runs on another thread.
unsafe impl Send for Reply {}

impl Reply {
    fn send(mut self, r: Result<serde_json::Value>) {
        self.answer(match r {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": format!("{e:#}")}),
        });
    }

    fn answer(&mut self, v: serde_json::Value) {
        if let Some(f) = self.callback.take() {
            // JSON escapes NUL, so this can't fail.
            let s = CString::new(v.to_string()).unwrap_or_default();
            f(self.context, s.as_ptr());
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.answer(json!({"error": "the call was interrupted"}));
    }
}

/// `None` for NULL or invalid UTF-8.
unsafe fn text<'a>(s: *const c_char) -> Option<&'a str> {
    if s.is_null() { None } else { unsafe { CStr::from_ptr(s) }.to_str().ok() }
}

/// # Safety
/// `data_dir` is a NUL-terminated string; `error` is NULL or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_engine_open(data_dir: *const c_char, dht: bool, error: *mut *mut c_char) -> *mut SfEngine {
    let open = || -> Result<SfEngine> {
        let dir = unsafe { text(data_dir) }.context("no data folder")?;
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        Ok(SfEngine { engine: Arc::new(Engine::open(Path::new(dir), dht)?), runtime })
    };
    match open() {
        Ok(e) => Box::into_raw(Box::new(e)),
        Err(e) => {
            if !error.is_null() {
                let s = CString::new(format!("{e:#}").replace('\0', "")).unwrap_or_default();
                unsafe { *error = s.into_raw() };
            }
            std::ptr::null_mut()
        }
    }
}

/// # Safety
/// `engine` comes from `sf_engine_open` and is not closed; the strings are NUL-terminated (`params` may be NULL).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_call(engine: *const SfEngine, method: *const c_char, params: *const c_char, context: *mut c_void, callback: Callback) {
    let reply = Reply { context, callback: Some(callback) };
    let e = unsafe { &*engine };
    // Copied here: the caller's strings may be gone once this returns.
    let r = unsafe { text(method) }.context("no method").and_then(|m| request(m, if params.is_null() { "" } else { unsafe { text(params) }.context("parameters are not UTF-8")? }));
    let engine = e.engine.clone();
    e.runtime.spawn(async move {
        let r = match r {
            Ok(r) => engine.call(r).await,
            Err(e) => Err(e),
        };
        reply.send(r);
    });
}

/// # Safety
/// `engine` is NULL or comes from `sf_engine_open`, and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_engine_close(engine: *mut SfEngine) {
    if !engine.is_null() {
        let e = unsafe { Box::from_raw(engine) };
        e.runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    }
}

/// # Safety
/// `s` is NULL or a string this library returned, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}
