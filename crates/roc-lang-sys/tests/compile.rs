use core::ffi::c_void;
use core::ptr;
use std::ffi::CString;
use std::path::PathBuf;

use roc_lang_sys::*;

fn fixture(name: &str) -> CString {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/basic")
        .join(name);
    CString::new(path.to_str().unwrap()).unwrap()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Diagnostic {
    severity: RocLangDiagnosticSeverity,
    title: String,
    package: String,
    module: String,
}

fn raw_string(value: &RocLangStr) -> String {
    if value.len == 0 {
        return String::new();
    }
    let bytes = unsafe { core::slice::from_raw_parts(value.ptr, value.len) };
    String::from_utf8_lossy(bytes).into_owned()
}

unsafe extern "C" fn collect_diagnostic(ctx: *mut c_void, diagnostic: *const RocLangDiagnostic) {
    if diagnostic.is_null() {
        return;
    }
    let out = unsafe { &mut *ctx.cast::<Vec<Diagnostic>>() };
    let diagnostic = unsafe { &*diagnostic };
    out.push(Diagnostic {
        severity: diagnostic.severity,
        title: raw_string(&diagnostic.title),
        package: raw_string(&diagnostic.package),
        module: raw_string(&diagnostic.module),
    });
}

fn diagnostics(session: *const RocLangSession) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let status = unsafe {
        roc_lang_session_visit_diagnostics(
            session,
            (&mut out as *mut Vec<Diagnostic>).cast(),
            Some(collect_diagnostic),
        )
    };
    assert_eq!(status, RocLangStatus::Ok);
    out
}

#[test]
fn compatibility_id_is_hex_sha256() {
    let raw = unsafe { &roc_lang_compatibility_id };
    assert_eq!(raw[ROC_LANG_COMPATIBILITY_ID_LEN], 0);
    let id = core::str::from_utf8(&raw[..ROC_LANG_COMPATIBILITY_ID_LEN]).unwrap();
    assert_eq!(id.len(), 64);
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
}

#[test]
fn compiles_valid_app_without_diagnostics() {
    let path = fixture("app.roc");
    let mut session = ptr::null_mut();
    let status = unsafe { roc_lang_session_new(path.as_ptr(), &mut session) };
    assert_eq!(status, RocLangStatus::Ok);
    assert!(!session.is_null());
    assert!(diagnostics(session).is_empty());
    assert_eq!(
        unsafe { roc_lang_session_visit_diagnostics(session, ptr::null_mut(), None) },
        RocLangStatus::InvalidArgument
    );
    unsafe { roc_lang_session_free(session) };
}

#[test]
fn reports_compile_errors() {
    let path = fixture("errors.roc");
    let mut session = ptr::null_mut();
    let status = unsafe { roc_lang_session_new(path.as_ptr(), &mut session) };
    assert_eq!(status, RocLangStatus::CompileErrors);
    assert!(!session.is_null());
    let diagnostics = diagnostics(session);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.severity == RocLangDiagnosticSeverity::Error
            && !diagnostic.title.is_empty()
            && !diagnostic.package.is_empty()
            && !diagnostic.module.is_empty()
    }));
    unsafe { roc_lang_session_free(session) };
}

#[test]
fn rejects_missing_arguments_and_paths() {
    let mut session = ptr::null_mut();
    assert_eq!(
        unsafe { roc_lang_session_new(ptr::null(), &mut session) },
        RocLangStatus::InvalidArgument
    );
    assert!(session.is_null());

    let path = CString::new("").unwrap();
    assert_eq!(
        unsafe { roc_lang_session_new(path.as_ptr(), ptr::null_mut()) },
        RocLangStatus::InvalidArgument
    );

    assert_eq!(
        unsafe {
            roc_lang_session_visit_diagnostics(
                ptr::null(),
                ptr::null_mut(),
                Some(collect_diagnostic),
            )
        },
        RocLangStatus::InvalidArgument
    );
    unsafe { roc_lang_session_free(ptr::null_mut()) };
}
