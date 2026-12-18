use core::ptr;
use std::path::PathBuf;

use roc_lang::{Host, Session};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../roc-lang-sys/tests/fixtures/basic")
        .join(name)
}

#[test]
fn compiles_prepares_and_runs_scalar_entrypoint() {
    let mut session = Session::compile(fixture("app.roc")).unwrap();
    assert!(session.diagnostics().diagnostics().is_empty());
    assert_eq!(session.diagnostics().errors(), 0);
    assert_eq!(session.diagnostics().warnings(), 0);
    assert!(!session.is_prepared());
    assert_eq!(session.entrypoint_count(), 0);

    session.prepare().unwrap();
    assert!(session.is_prepared());
    assert_eq!(session.entrypoint_count(), 1);
    assert_eq!(session.entrypoint_name(0), Some("roc_main"));
    assert_eq!(session.entrypoint("roc_main"), Some(0));
    assert_eq!(session.entrypoint("missing"), None);
    assert_eq!(session.entrypoint_name(1), None);

    let host = Host::new();
    let mut result: u64 = 0;
    unsafe {
        session
            .run_entrypoint_raw(0, ptr::null_mut(), (&mut result as *mut u64).cast(), &host)
            .unwrap();
    }
    assert_eq!(result, 42);
}

#[test]
fn reports_compile_failure() {
    let err = match Session::compile(fixture("errors.roc")) {
        Ok(_) => panic!("expected compile failure"),
        Err(err) => err,
    };
    match err {
        roc_lang::Error::Compile(failure) => {
            assert!(failure.errors() >= 1);
            assert!(failure.diagnostics().iter().any(|diagnostic| {
                diagnostic.severity == roc_lang::DiagnosticSeverity::Error
                    && !diagnostic.title.is_empty()
            }));
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn rejects_bad_paths() {
    assert!(matches!(
        Session::compile(""),
        Err(roc_lang::Error::InvalidArgument)
    ));
    assert!(matches!(
        Session::compile("no\0such"),
        Err(roc_lang::Error::NulInPath)
    ));
}

#[test]
fn exposes_pinned_compiler_identity() {
    assert_eq!(roc_lang::compatibility_id().len(), 64);
    assert!(
        roc_lang::compatibility_id()
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    );
}
