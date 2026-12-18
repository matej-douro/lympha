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

/// The pinned Roc compiler's compatibility identity.
pub fn compatibility_id() -> &'static str {
    let bytes = unsafe { &sys::roc_lang_compatibility_id };
    let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    core::str::from_utf8(&bytes[..len]).expect("Roc compatibility id is ASCII hex")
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

/// Severity of a compiler diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

/// One structured compiler diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: DiagnosticSeverity,
    pub title: String,
    pub package: String,
    pub module: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            DiagnosticSeverity::Error => "error",
            DiagnosticSeverity::Warning => "warning",
        };
        write!(
            f,
            "{severity}: {} ({}.{})",
            self.title, self.package, self.module
        )
    }
}

/// User diagnostics produced while compiling a Roc application.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompileFailure {
    diagnostics: Vec<Diagnostic>,
}

impl CompileFailure {
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    pub fn errors(&self) -> u32 {
        self.count(DiagnosticSeverity::Error)
    }

    pub fn warnings(&self) -> u32 {
        self.count(DiagnosticSeverity::Warning)
    }

    fn count(&self, severity: DiagnosticSeverity) -> u32 {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == severity)
            .count() as u32
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidArgument => f.write_str("invalid argument"),
            Error::InvalidPath => f.write_str("path is not valid UTF-8"),
            Error::NulInPath => f.write_str("path contains a NUL byte"),
            Error::Compile(failure) => {
                write!(
                    f,
                    "Roc compilation failed with {} error(s) and {} warning(s)",
                    failure.errors(),
                    failure.warnings()
                )?;
                for diagnostic in failure.diagnostics() {
                    write!(f, "\n{diagnostic}")?;
                }
                Ok(())
            }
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
        sys::RocLangStatus::NotPrepared => Error::NotPrepared,
        sys::RocLangStatus::EntrypointNotFound => Error::EntrypointNotFound,
        sys::RocLangStatus::Crash => Error::RocCrash,
        sys::RocLangStatus::RuntimeError => Error::Runtime,
        sys::RocLangStatus::OutOfMemory => Error::OutOfMemory,
        sys::RocLangStatus::InvalidArgument => Error::InvalidArgument,
        sys::RocLangStatus::Unsupported => Error::Unsupported,
        _ => Error::Internal,
    }
}

fn raw_string(value: &sys::RocLangStr) -> String {
    if value.len == 0 {
        return String::new();
    }
    let bytes = unsafe { core::slice::from_raw_parts(value.ptr, value.len) };
    String::from_utf8_lossy(bytes).into_owned()
}

unsafe extern "C" fn collect_diagnostic(
    ctx: *mut c_void,
    diagnostic: *const sys::RocLangDiagnostic,
) {
    if diagnostic.is_null() {
        return;
    }
    let out = unsafe { &mut *ctx.cast::<Vec<Diagnostic>>() };
    let diagnostic = unsafe { &*diagnostic };
    let severity = match diagnostic.severity {
        sys::RocLangDiagnosticSeverity::Error => DiagnosticSeverity::Error,
        sys::RocLangDiagnosticSeverity::Warning => DiagnosticSeverity::Warning,
    };
    out.push(Diagnostic {
        severity,
        title: raw_string(&diagnostic.title),
        package: raw_string(&diagnostic.package),
        module: raw_string(&diagnostic.module),
    });
}

fn read_diagnostics(raw: *const sys::RocLangSession) -> CompileFailure {
    let mut diagnostics = Vec::new();
    let status = unsafe {
        sys::roc_lang_session_visit_diagnostics(
            raw,
            (&mut diagnostics as *mut Vec<Diagnostic>).cast(),
            Some(collect_diagnostic),
        )
    };
    if status != sys::RocLangStatus::Ok {
        diagnostics.clear();
    }
    CompileFailure { diagnostics }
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

        if status == sys::RocLangStatus::CompileErrors {
            unsafe { sys::roc_lang_session_free(raw.as_ptr()) };
            return Err(Error::Compile(diagnostics));
        }
        if status != sys::RocLangStatus::Ok {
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
        if status != sys::RocLangStatus::Ok {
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
        if status != sys::RocLangStatus::Ok {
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
        if status == sys::RocLangStatus::Ok {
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
mod tests;
