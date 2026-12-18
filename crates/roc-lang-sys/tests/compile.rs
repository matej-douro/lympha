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

fn diagnostics(session: *const RocLangSession) -> String {
    let mut ptr = ptr::null();
    let mut len = 0;
    let status = unsafe { roc_lang_session_diagnostics(session, &mut ptr, &mut len) };
    assert_eq!(status, ROC_LANG_OK);
    if len == 0 {
        return String::new();
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn abi_version_and_compatibility_id() {
    assert_eq!(unsafe { roc_lang_abi_version() }, ROC_LANG_ABI_VERSION);
    let ptr = unsafe { roc_lang_compatibility_id() };
    let len = unsafe { roc_lang_compatibility_id_len() };
    let id = unsafe { core::slice::from_raw_parts(ptr, len) };
    assert_eq!(id.len(), 64);
    let id = core::str::from_utf8(id).unwrap();
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
}

#[test]
fn compiles_valid_app_without_diagnostics() {
    let path = fixture("app.roc");
    let mut session = ptr::null_mut();
    let status = unsafe { roc_lang_session_new(path.as_ptr(), &mut session) };
    assert_eq!(status, ROC_LANG_OK);
    assert!(!session.is_null());
    assert_eq!(unsafe { roc_lang_session_error_count(session) }, 0);
    assert_eq!(unsafe { roc_lang_session_warning_count(session) }, 0);
    assert!(diagnostics(session).is_empty());
    unsafe { roc_lang_session_free(session) };
}

#[test]
fn reports_compile_errors() {
    let path = fixture("errors.roc");
    let mut session = ptr::null_mut();
    let status = unsafe { roc_lang_session_new(path.as_ptr(), &mut session) };
    assert_eq!(status, ROC_LANG_COMPILE_ERRORS);
    assert!(!session.is_null());
    assert!(unsafe { roc_lang_session_error_count(session) } >= 1);
    let text = diagnostics(session);
    assert!(text.contains("error:"), "unexpected diagnostics: {text:?}");
    unsafe { roc_lang_session_free(session) };
}

#[test]
fn rejects_missing_arguments_and_paths() {
    let mut session = ptr::null_mut();
    assert_eq!(
        unsafe { roc_lang_session_new(ptr::null(), &mut session) },
        ROC_LANG_INVALID_ARGUMENT
    );
    assert!(session.is_null());

    let path = CString::new("").unwrap();
    assert_eq!(
        unsafe { roc_lang_session_new(path.as_ptr(), ptr::null_mut()) },
        ROC_LANG_INVALID_ARGUMENT
    );

    assert_eq!(
        unsafe { roc_lang_session_diagnostics(ptr::null(), ptr::null_mut(), ptr::null_mut()) },
        ROC_LANG_INVALID_ARGUMENT
    );
    assert_eq!(unsafe { roc_lang_session_error_count(ptr::null()) }, 0);
    assert_eq!(unsafe { roc_lang_session_warning_count(ptr::null()) }, 0);
    unsafe { roc_lang_session_free(ptr::null_mut()) };
}
