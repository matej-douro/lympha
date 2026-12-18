use core::ffi::c_void;
use core::ptr;
use std::alloc::{Layout, alloc};
use std::ffi::CString;
use std::path::PathBuf;

use roc_lang_sys::*;

fn fixture(name: &str) -> CString {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/basic")
        .join(name);
    CString::new(path.to_str().unwrap()).unwrap()
}

unsafe extern "C" fn dummy_hosted_fn(_: *mut c_void, _: *mut c_void, _: *mut c_void) {}

static DUMMY_HOSTED_FN: RocLangHostedFn = dummy_hosted_fn;

unsafe extern "C" fn test_alloc(
    _ops: *mut RocLangRocOps,
    length: usize,
    alignment: usize,
) -> *mut c_void {
    let layout = Layout::from_size_align(length.max(1), alignment.max(1)).unwrap();
    let ptr = unsafe { alloc(layout) };
    if ptr.is_null() {
        std::process::abort();
    }
    ptr.cast()
}

unsafe extern "C" fn test_dealloc(_ops: *mut RocLangRocOps, _ptr: *mut c_void, _alignment: usize) {
    // The scalar fixture allocates nothing through the host.
}

unsafe extern "C" fn test_realloc(
    ops: *mut RocLangRocOps,
    _ptr: *mut c_void,
    new_length: usize,
    alignment: usize,
) -> *mut c_void {
    unsafe { test_alloc(ops, new_length, alignment) }
}

unsafe extern "C" fn test_dbg(_ops: *mut RocLangRocOps, _bytes: *const u8, _len: usize) {}

unsafe extern "C" fn test_expect_failed(_ops: *mut RocLangRocOps, _bytes: *const u8, _len: usize) {}

unsafe extern "C" fn test_crashed(_ops: *mut RocLangRocOps, _bytes: *const u8, _len: usize) {
    std::process::abort();
}

fn test_ops(env: *mut c_void) -> RocLangRocOps {
    RocLangRocOps {
        env,
        roc_alloc: Some(test_alloc),
        roc_dealloc: Some(test_dealloc),
        roc_realloc: Some(test_realloc),
        roc_dbg: Some(test_dbg),
        roc_expect_failed: Some(test_expect_failed),
        roc_crashed: Some(test_crashed),
        hosted_fns: RocLangHostedFunctions {
            count: 0,
            fns: &DUMMY_HOSTED_FN as *const _ as *mut _,
        },
    }
}

fn entrypoint_name(session: *const RocLangSession, ordinal: u32) -> Option<String> {
    let mut ptr = ptr::null();
    let mut len = 0;
    let status = unsafe { roc_lang_session_entrypoint_name(session, ordinal, &mut ptr, &mut len) };
    if status == RocLangStatus::EntrypointNotFound {
        return None;
    }
    assert_eq!(status, RocLangStatus::Ok);
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    Some(String::from_utf8_lossy(bytes).into_owned())
}

#[test]
fn roc_ops_layout_matches_compiler() {
    assert_eq!(core::mem::size_of::<RocLangRocOps>(), unsafe {
        roc_lang_roc_ops_size()
    });
}

#[test]
fn prepares_and_runs_u64_entrypoint() {
    let path = fixture("app.roc");
    let mut session = ptr::null_mut();
    assert_eq!(
        unsafe { roc_lang_session_new(path.as_ptr(), &mut session) },
        RocLangStatus::Ok
    );
    assert!(!session.is_null());

    assert_eq!(
        unsafe { roc_lang_session_prepare(session) },
        RocLangStatus::Ok
    );
    assert_eq!(unsafe { roc_lang_session_entrypoint_count(session) }, 1);
    assert_eq!(entrypoint_name(session, 0).as_deref(), Some("roc_main"));
    assert_eq!(entrypoint_name(session, 1), None);

    let mut env = 0u8;
    let ops = test_ops((&mut env as *mut u8).cast());
    let mut result: u64 = 0;
    let status = unsafe {
        roc_lang_session_run(
            session,
            0,
            ptr::null_mut(),
            (&mut result as *mut u64).cast(),
            &ops,
        )
    };
    assert_eq!(status, RocLangStatus::Ok);
    assert_eq!(result, 42);

    unsafe { roc_lang_session_free(session) };
}

#[test]
fn rejects_run_before_prepare_and_missing_ops() {
    let path = fixture("app.roc");
    let mut session = ptr::null_mut();
    assert_eq!(
        unsafe { roc_lang_session_new(path.as_ptr(), &mut session) },
        RocLangStatus::Ok
    );
    assert_eq!(
        unsafe { roc_lang_session_run(session, 0, ptr::null_mut(), ptr::null_mut(), ptr::null(),) },
        RocLangStatus::NotPrepared
    );
    assert_eq!(
        unsafe { roc_lang_session_entrypoint_name(session, 0, ptr::null_mut(), ptr::null_mut()) },
        RocLangStatus::InvalidArgument
    );

    assert_eq!(
        unsafe { roc_lang_session_prepare(session) },
        RocLangStatus::Ok
    );
    let mut result: u64 = 0;
    assert_eq!(
        unsafe {
            roc_lang_session_run(
                session,
                0,
                ptr::null_mut(),
                (&mut result as *mut u64).cast(),
                ptr::null(),
            )
        },
        RocLangStatus::InvalidArgument
    );
    unsafe { roc_lang_session_free(session) };
}
