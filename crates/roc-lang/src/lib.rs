//! Safe Rust API over `roc-lang-sys`, the embedding API of the pinned Roc
//! compiler.
//!
//! ```no_run
//! use roc_lang::{Host, Session};
//!
//! let session = Session::compile("app.roc")?;
//! assert!(session.diagnostics().is_empty());
//!
//! let mut session = session;
//! session.prepare()?;
//! let mut host = Host::new();
//! host.set_dbg(|message| eprintln!("roc: {message}"));
//!
//! // Calling an entrypoint with raw ABI buffers is unsafe; the caller must
//! // match the Roc entrypoint's argument and return layouts.
//! # Ok::<(), roc_lang::Error>(())
//! ```

use core::ffi::c_void;
use core::fmt;
use core::ptr::{self, NonNull};
use std::ffi::CString;
use std::path::Path;

pub use roc_lang_sys as sys;

/// The ABI version of the linked `roc-lang-sys` C surface.
pub fn abi_version() -> u32 {
    unsafe { sys::roc_lang_abi_version() }
}

/// The pinned Roc compiler's compatibility identity.
pub fn compatibility_id() -> &'static str {
    unsafe {
        let ptr = sys::roc_lang_compatibility_id();
        let len = sys::roc_lang_compatibility_id_len();
        let bytes = core::slice::from_raw_parts(ptr, len);
        core::str::from_utf8(bytes).expect("Roc compatibility id is ASCII hex")
    }
}

/// Errors from compiling, preparing, or running a Roc application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    InvalidArgument,
    InvalidPath,
    NulInPath,
    Compile(CompileFailure),
    NotPrepared,
    EntrypointNotFound,
    RocCrash,
    Runtime,
    OutOfMemory,
    Unsupported,
    Internal,
}

/// User diagnostics produced while compiling a Roc application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileFailure {
    diagnostics: String,
    errors: u32,
    warnings: u32,
}

impl CompileFailure {
    pub fn diagnostics(&self) -> &str {
        &self.diagnostics
    }

    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    pub fn errors(&self) -> u32 {
        self.errors
    }

    pub fn warnings(&self) -> u32 {
        self.warnings
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidArgument => f.write_str("invalid argument"),
            Error::InvalidPath => f.write_str("path is not valid UTF-8"),
            Error::NulInPath => f.write_str("path contains a NUL byte"),
            Error::Compile(failure) => write!(
                f,
                "Roc compilation failed with {} error(s) and {} warning(s): {}",
                failure.errors, failure.warnings, failure.diagnostics
            ),
            Error::NotPrepared => f.write_str("session has not been prepared"),
            Error::EntrypointNotFound => f.write_str("entrypoint not found"),
            Error::RocCrash => f.write_str("the Roc program crashed"),
            Error::Runtime => f.write_str("Roc runtime error"),
            Error::OutOfMemory => f.write_str("out of memory"),
            Error::Unsupported => f.write_str("unsupported Roc operation"),
            Error::Internal => f.write_str("internal Roc compiler error"),
        }
    }
}

impl std::error::Error for Error {}

fn error_from_status(status: sys::RocLangStatus) -> Error {
    match status {
        sys::ROC_LANG_NOT_PREPARED => Error::NotPrepared,
        sys::ROC_LANG_ENTRYPOINT_NOT_FOUND => Error::EntrypointNotFound,
        sys::ROC_LANG_CRASH => Error::RocCrash,
        sys::ROC_LANG_RUNTIME_ERROR => Error::Runtime,
        sys::ROC_LANG_OUT_OF_MEMORY => Error::OutOfMemory,
        sys::ROC_LANG_INVALID_ARGUMENT => Error::InvalidArgument,
        sys::ROC_LANG_UNSUPPORTED => Error::Unsupported,
        _ => Error::Internal,
    }
}

fn read_diagnostics(raw: *const sys::RocLangSession) -> CompileFailure {
    let mut ptr = ptr::null();
    let mut len = 0;
    let status = unsafe { sys::roc_lang_session_diagnostics(raw, &mut ptr, &mut len) };
    let diagnostics = if status == sys::ROC_LANG_OK && len > 0 {
        let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        String::new()
    };
    CompileFailure {
        diagnostics,
        errors: unsafe { sys::roc_lang_session_error_count(raw) },
        warnings: unsafe { sys::roc_lang_session_warning_count(raw) },
    }
}

/// A compiled Roc application session.
pub struct Session {
    raw: NonNull<sys::RocLangSession>,
    diagnostics: CompileFailure,
    prepared: bool,
}

// The C session is single-owner and the safe API exposes no concurrent
// operations; keeping it on one thread is all the pinned embedding API
// promises.
impl Session {
    /// Compile and check a Roc application from its root `.roc` path.
    pub fn compile(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        let path = path.to_str().ok_or(Error::InvalidPath)?;
        let path = CString::new(path).map_err(|_| Error::NulInPath)?;

        let mut raw: *mut sys::RocLangSession = ptr::null_mut();
        let status = unsafe { sys::roc_lang_session_new(path.as_ptr(), &mut raw) };
        let raw = NonNull::new(raw).ok_or_else(|| error_from_status(status))?;
        let diagnostics = read_diagnostics(raw.as_ptr());

        if status == sys::ROC_LANG_COMPILE_ERRORS {
            unsafe { sys::roc_lang_session_free(raw.as_ptr()) };
            return Err(Error::Compile(diagnostics));
        }
        if status != sys::ROC_LANG_OK {
            unsafe { sys::roc_lang_session_free(raw.as_ptr()) };
            return Err(error_from_status(status));
        }

        Ok(Self {
            raw,
            diagnostics,
            prepared: false,
        })
    }

    /// Diagnostics from the last compile or prepare step.
    pub fn diagnostics(&self) -> &CompileFailure {
        &self.diagnostics
    }

    /// Whether the session has lowered its checked program for execution.
    pub fn is_prepared(&self) -> bool {
        self.prepared
    }

    /// Finalize, lower, and prepare the application for entrypoint calls.
    pub fn prepare(&mut self) -> Result<(), Error> {
        let status = unsafe { sys::roc_lang_session_prepare(self.raw.as_ptr()) };
        if status != sys::ROC_LANG_OK {
            return Err(error_from_status(status));
        }
        self.diagnostics = read_diagnostics(self.raw.as_ptr());
        self.prepared = true;
        Ok(())
    }

    /// Number of platform-provided entrypoints. Zero until prepared.
    pub fn entrypoint_count(&self) -> usize {
        if !self.prepared {
            return 0;
        }
        unsafe { sys::roc_lang_session_entrypoint_count(self.raw.as_ptr()) as usize }
    }

    /// Name of the entrypoint at `ordinal`.
    pub fn entrypoint_name(&self, ordinal: usize) -> Option<&str> {
        if !self.prepared {
            return None;
        }
        let ordinal = u32::try_from(ordinal).ok()?;
        let mut ptr = ptr::null();
        let mut len = 0;
        let status = unsafe {
            sys::roc_lang_session_entrypoint_name(self.raw.as_ptr(), ordinal, &mut ptr, &mut len)
        };
        if status != sys::ROC_LANG_OK {
            return None;
        }
        let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
        core::str::from_utf8(bytes).ok()
    }

    /// Find an entrypoint ordinal by its platform-provided symbol name.
    pub fn entrypoint(&self, name: &str) -> Option<u32> {
        (0..self.entrypoint_count()).find_map(|ordinal| {
            (self.entrypoint_name(ordinal) == Some(name)).then_some(ordinal as u32)
        })
    }

    /// Call a prepared entrypoint with raw ABI argument and result buffers.
    ///
    /// # Safety
    ///
    /// `arg_ptr` and `ret_ptr` must point to buffers whose layout matches the
    /// Roc entrypoint's argument and return types. Passing mismatched buffers
    /// can read or write out of bounds.
    pub unsafe fn run_entrypoint_raw(
        &self,
        ordinal: u32,
        arg_ptr: *mut c_void,
        ret_ptr: *mut c_void,
        host: &Host,
    ) -> Result<(), Error> {
        if !self.prepared {
            return Err(Error::NotPrepared);
        }
        let status = unsafe {
            sys::roc_lang_session_run(self.raw.as_ptr(), ordinal, arg_ptr, ret_ptr, host.raw_ops())
        };
        if status == sys::ROC_LANG_OK {
            Ok(())
        } else {
            Err(error_from_status(status))
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { sys::roc_lang_session_free(self.raw.as_ptr()) };
    }
}

/// Host callbacks and allocator supplied to Roc code.
pub struct Host {
    state: Box<HostState>,
    ops: sys::RocLangRocOps,
}

type Callback = Box<dyn Fn(&str)>;

struct HostState {
    dbg: Option<Callback>,
    expect_failed: Option<Callback>,
}

impl Default for Host {
    fn default() -> Self {
        Self::new()
    }
}

impl Host {
    /// Create a host with a process-wide allocator and no callbacks.
    pub fn new() -> Self {
        let mut state = Box::new(HostState {
            dbg: None,
            expect_failed: None,
        });
        let env = (&mut *state as *mut HostState).cast::<c_void>();
        let ops = sys::RocLangRocOps {
            env,
            roc_alloc: Some(host_alloc),
            roc_dealloc: Some(host_dealloc),
            roc_realloc: Some(host_realloc),
            roc_dbg: Some(host_dbg),
            roc_expect_failed: Some(host_expect_failed),
            roc_crashed: Some(host_crashed),
            hosted_fns: sys::RocLangHostedFunctions {
                count: 0,
                fns: &DUMMY_HOSTED_FN as *const _ as *mut _,
            },
        };
        Self { state, ops }
    }

    /// Set the callback invoked by Roc `dbg` statements.
    pub fn set_dbg(&mut self, callback: impl Fn(&str) + 'static) -> &mut Self {
        self.state.dbg = Some(Box::new(callback));
        self
    }

    /// Set the callback invoked when a Roc `expect` fails.
    pub fn set_expect_failed(&mut self, callback: impl Fn(&str) + 'static) -> &mut Self {
        self.state.expect_failed = Some(Box::new(callback));
        self
    }

    fn raw_ops(&self) -> &sys::RocLangRocOps {
        &self.ops
    }
}

unsafe extern "C" fn dummy_hosted_fn(_: *mut c_void, _: *mut c_void, _: *mut c_void) {}

static DUMMY_HOSTED_FN: sys::RocLangHostedFn = dummy_hosted_fn;

#[repr(C)]
struct AllocationHeader {
    base: *mut u8,
    layout: std::alloc::Layout,
    len: usize,
}

fn alloc_rust(length: usize, alignment: usize) -> *mut u8 {
    let requested = std::alloc::Layout::from_size_align(length, alignment)
        .expect("Roc requested an invalid allocation layout");
    let align = requested
        .align()
        .max(core::mem::align_of::<AllocationHeader>());
    let header_size = core::mem::size_of::<AllocationHeader>().next_multiple_of(requested.align());
    let total = header_size
        .checked_add(length)
        .expect("Roc allocation size overflow");
    let layout =
        std::alloc::Layout::from_size_align(total, align).expect("Roc allocation layout overflow");
    let base = unsafe { std::alloc::alloc(layout) };
    if base.is_null() {
        std::process::abort();
    }
    let payload = unsafe { base.add(header_size) };
    let header = unsafe { payload.sub(core::mem::size_of::<AllocationHeader>()) };
    unsafe {
        header.cast::<AllocationHeader>().write(AllocationHeader {
            base,
            layout,
            len: length,
        });
    }
    payload
}

unsafe fn free_rust(ptr: *mut c_void) {
    if ptr.is_null() {
        return;
    }
    let ptr = ptr.cast::<u8>();
    let header = unsafe { ptr.sub(core::mem::size_of::<AllocationHeader>()) };
    let header = unsafe { header.cast::<AllocationHeader>().read() };
    unsafe { std::alloc::dealloc(header.base, header.layout) };
}

unsafe extern "C" fn host_alloc(
    _ops: *mut sys::RocLangRocOps,
    length: usize,
    alignment: usize,
) -> *mut c_void {
    alloc_rust(length, alignment.max(1)).cast()
}

unsafe extern "C" fn host_dealloc(
    _ops: *mut sys::RocLangRocOps,
    ptr: *mut c_void,
    _alignment: usize,
) {
    unsafe { free_rust(ptr) };
}

unsafe extern "C" fn host_realloc(
    _ops: *mut sys::RocLangRocOps,
    ptr: *mut c_void,
    new_length: usize,
    alignment: usize,
) -> *mut c_void {
    if ptr.is_null() {
        return alloc_rust(new_length, alignment.max(1)).cast();
    }
    let old_ptr = ptr.cast::<u8>();
    let header_ptr = unsafe { old_ptr.sub(core::mem::size_of::<AllocationHeader>()) };
    let header = unsafe { header_ptr.cast::<AllocationHeader>().read() };
    let new_ptr = alloc_rust(new_length, alignment.max(1));
    let copy_len = header.len.min(new_length);
    if copy_len > 0 {
        unsafe { ptr::copy_nonoverlapping(old_ptr, new_ptr, copy_len) };
    }
    unsafe { free_rust(ptr) };
    new_ptr.cast()
}

unsafe fn message_from_raw<'a>(bytes: *const u8, len: usize) -> Option<&'a str> {
    if len == 0 {
        return Some("");
    }
    if bytes.is_null() {
        return None;
    }
    let bytes = unsafe { core::slice::from_raw_parts(bytes, len) };
    core::str::from_utf8(bytes).ok()
}

unsafe extern "C" fn host_dbg(ops: *mut sys::RocLangRocOps, bytes: *const u8, len: usize) {
    let state = unsafe { &(*(*ops).env.cast::<HostState>()) };
    if let Some(callback) = &state.dbg
        && let Some(message) = unsafe { message_from_raw(bytes, len) }
    {
        callback(message);
    }
}

unsafe extern "C" fn host_expect_failed(
    ops: *mut sys::RocLangRocOps,
    bytes: *const u8,
    len: usize,
) {
    let state = unsafe { &(*(*ops).env.cast::<HostState>()) };
    if let Some(callback) = &state.expect_failed
        && let Some(message) = unsafe { message_from_raw(bytes, len) }
    {
        callback(message);
    }
}

unsafe extern "C" fn host_crashed(_ops: *mut sys::RocLangRocOps, _bytes: *const u8, _len: usize) {
    std::process::abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_allocator_round_trips() {
        let host = Host::new();
        let ops = host.raw_ops();
        let alloc = ops.roc_alloc.unwrap();
        let realloc = ops.roc_realloc.unwrap();
        let dealloc = ops.roc_dealloc.unwrap();

        unsafe {
            let ptr = alloc(host.raw_ops() as *const _ as *mut _, 16, 16);
            assert_eq!(ptr as usize % 16, 0);
            ptr.cast::<u8>().write_bytes(0x5a, 16);
            let ptr = realloc(host.raw_ops() as *const _ as *mut _, ptr, 32, 16);
            assert_eq!(ptr as usize % 16, 0);
            let bytes = core::slice::from_raw_parts(ptr.cast::<u8>(), 16);
            assert!(bytes.iter().all(|b| *b == 0x5a));
            dealloc(host.raw_ops() as *const _ as *mut _, ptr, 16);
        }
    }

    #[test]
    fn host_allocator_handles_misaligned_request() {
        let host = Host::new();
        let ops = host.raw_ops();
        let alloc = ops.roc_alloc.unwrap();
        let dealloc = ops.roc_dealloc.unwrap();
        unsafe {
            let ptr = alloc(host.raw_ops() as *const _ as *mut _, 7, 1);
            assert!(!ptr.is_null());
            dealloc(host.raw_ops() as *const _ as *mut _, ptr, 1);
        }
    }
}
