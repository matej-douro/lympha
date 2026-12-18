//! Raw FFI bindings to the Roc compiler embedding API.
//!
//! The compiler is pinned by `zig/build.zig.zon` and built into a static
//! library by `build.rs`. Most users should use the safe `roc-lang` crate.

use core::ffi::{c_char, c_int};

/// Opaque compiled Roc application session.
#[repr(C)]
pub struct RocLangSession {
    _private: [u8; 0],
}

/// Status returned by `roc_lang_*` functions.
pub type RocLangStatus = c_int;

pub const ROC_LANG_OK: RocLangStatus = 0;
pub const ROC_LANG_COMPILE_ERRORS: RocLangStatus = 1;
pub const ROC_LANG_NOT_PREPARED: RocLangStatus = 2;
pub const ROC_LANG_ENTRYPOINT_NOT_FOUND: RocLangStatus = 3;
pub const ROC_LANG_CRASH: RocLangStatus = 4;
pub const ROC_LANG_RUNTIME_ERROR: RocLangStatus = 5;
pub const ROC_LANG_OUT_OF_MEMORY: RocLangStatus = 6;
pub const ROC_LANG_INVALID_ARGUMENT: RocLangStatus = 7;
pub const ROC_LANG_INTERNAL_ERROR: RocLangStatus = 8;
pub const ROC_LANG_UNSUPPORTED: RocLangStatus = 9;

pub const ROC_LANG_ABI_VERSION: u32 = 1;

unsafe extern "C" {
    pub fn roc_lang_abi_version() -> u32;
    pub fn roc_lang_compatibility_id() -> *const u8;
    pub fn roc_lang_compatibility_id_len() -> usize;

    pub fn roc_lang_session_new(
        app_path: *const c_char,
        out_session: *mut *mut RocLangSession,
    ) -> RocLangStatus;
    pub fn roc_lang_session_free(session: *mut RocLangSession);
    pub fn roc_lang_session_diagnostics(
        session: *const RocLangSession,
        out_ptr: *mut *const u8,
        out_len: *mut usize,
    ) -> RocLangStatus;
    pub fn roc_lang_session_error_count(session: *const RocLangSession) -> u32;
    pub fn roc_lang_session_warning_count(session: *const RocLangSession) -> u32;
}
