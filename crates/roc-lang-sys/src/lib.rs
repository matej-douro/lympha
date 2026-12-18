//! Raw FFI bindings to the Roc compiler embedding API.
//!
//! The compiler is pinned by `zig/build.zig.zon` and built into a static
//! library by `build.rs`. Most users should use the safe `roc-lang` crate.

use core::ffi::{c_char, c_void};

/// Opaque compiled Roc application session.
#[repr(C)]
pub struct RocLangSession {
    _private: [u8; 0],
}

/// Status returned by `roc_lang_*` functions.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RocLangStatus {
    Ok = 0,
    CompileErrors = 1,
    NotPrepared = 2,
    EntrypointNotFound = 3,
    Crash = 4,
    RuntimeError = 5,
    OutOfMemory = 6,
    InvalidArgument = 7,
    InternalError = 8,
    Unsupported = 9,
}

/// Severity of a compiler diagnostic.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RocLangDiagnosticSeverity {
    Error = 0,
    Warning = 1,
}

/// Borrowed byte slice passed across the C ABI.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RocLangStr {
    pub ptr: *const u8,
    pub len: usize,
}

/// One structured compiler diagnostic.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RocLangDiagnostic {
    pub severity: RocLangDiagnosticSeverity,
    pub title: RocLangStr,
    pub package: RocLangStr,
    pub module: RocLangStr,
}

pub type RocLangDiagnosticVisitor =
    unsafe extern "C" fn(ctx: *mut c_void, diagnostic: *const RocLangDiagnostic);

/// NUL-terminated Roc compiler compatibility id (64 hex characters).
pub const ROC_LANG_COMPATIBILITY_ID_LEN: usize = 64;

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
    pub static roc_lang_compatibility_id: [u8; ROC_LANG_COMPATIBILITY_ID_LEN + 1];
    pub fn roc_lang_roc_ops_size() -> usize;

    pub fn roc_lang_session_new(
        app_path: *const c_char,
        out_session: *mut *mut RocLangSession,
    ) -> RocLangStatus;
    pub fn roc_lang_session_free(session: *mut RocLangSession);
    pub fn roc_lang_session_visit_diagnostics(
        session: *const RocLangSession,
        ctx: *mut c_void,
        visitor: Option<RocLangDiagnosticVisitor>,
    ) -> RocLangStatus;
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
