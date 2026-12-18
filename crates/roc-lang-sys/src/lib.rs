//! Raw FFI bindings to the Roc compiler embedding API.
//!
//! The compiler is pinned by `zig/build.zig.zon` and built into a static
//! library by `build.rs`. Most users should use the safe `roc-lang` crate.

use core::ffi::{c_char, c_int, c_void};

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

/// Type-erased pointer to a platform hosted function.
///
/// Hosted functions use their natural C ABI; the exact signature is defined by
/// the Roc platform declaration. The parameter list here only fixes the
/// pointer representation.
pub type RocLangHostedFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);

/// Positional table of hosted functions passed to the interpreter.
#[repr(C)]
pub struct RocLangHostedFunctions {
    pub count: u32,
    pub fns: *mut RocLangHostedFn,
}

/// Mirrors `builtins.host_abi.RocOps` from the pinned Roc compiler.
#[repr(C)]
pub struct RocLangRocOps {
    pub env: *mut c_void,
    pub roc_alloc: Option<unsafe extern "C" fn(*mut RocLangRocOps, usize, usize) -> *mut c_void>,
    pub roc_dealloc: Option<unsafe extern "C" fn(*mut RocLangRocOps, *mut c_void, usize)>,
    pub roc_realloc:
        Option<unsafe extern "C" fn(*mut RocLangRocOps, *mut c_void, usize, usize) -> *mut c_void>,
    pub roc_dbg: Option<unsafe extern "C" fn(*mut RocLangRocOps, *const u8, usize)>,
    pub roc_expect_failed: Option<unsafe extern "C" fn(*mut RocLangRocOps, *const u8, usize)>,
    pub roc_crashed: Option<unsafe extern "C" fn(*mut RocLangRocOps, *const u8, usize)>,
    pub hosted_fns: RocLangHostedFunctions,
}

unsafe extern "C" {
    pub fn roc_lang_abi_version() -> u32;
    pub fn roc_lang_compatibility_id() -> *const u8;
    pub fn roc_lang_compatibility_id_len() -> usize;
    pub fn roc_lang_roc_ops_size() -> usize;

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

    pub fn roc_lang_session_prepare(session: *mut RocLangSession) -> RocLangStatus;
    pub fn roc_lang_session_entrypoint_count(session: *const RocLangSession) -> u32;
    pub fn roc_lang_session_entrypoint_name(
        session: *const RocLangSession,
        ordinal: u32,
        out_ptr: *mut *const u8,
        out_len: *mut usize,
    ) -> RocLangStatus;
    pub fn roc_lang_session_run(
        session: *mut RocLangSession,
        ordinal: u32,
        arg_ptr: *mut c_void,
        ret_ptr: *mut c_void,
        ops: *const RocLangRocOps,
    ) -> RocLangStatus;
}
