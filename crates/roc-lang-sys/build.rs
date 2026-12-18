use std::env;
use std::path::PathBuf;
use std::process::Command;

fn zig_target() -> Option<String> {
    let target = env::var("ROC_LANG_ZIG_TARGET").ok();
    if target.is_some() {
        return target;
    }
    let target = env::var("TARGET").ok()?;
    let host = env::var("HOST").ok()?;
    if target == host {
        return None;
    }
    Some(match target.as_str() {
        "x86_64-unknown-linux-gnu" => "x86_64-linux-gnu".into(),
        "aarch64-unknown-linux-gnu" => "aarch64-linux-gnu".into(),
        "x86_64-unknown-linux-musl" => "x86_64-linux-musl".into(),
        "aarch64-unknown-linux-musl" => "aarch64-linux-musl".into(),
        "x86_64-apple-darwin" => "x86_64-macos".into(),
        "aarch64-apple-darwin" => "aarch64-macos".into(),
        other => other.into(),
    })
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=zig/build.zig");
    println!("cargo:rerun-if-changed=zig/build.zig.zon");
    println!("cargo:rerun-if-changed=zig/src");
    println!("cargo:rerun-if-env-changed=ZIG");
    println!("cargo:rerun-if-env-changed=ROC_LANG_ZIG_OPTIMIZE");
    println!("cargo:rerun-if-env-changed=ROC_LANG_ZIG_JOBS");
    println!("cargo:rerun-if-env-changed=ROC_LANG_ZIG_TARGET");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let zig = env::var("ZIG").unwrap_or_else(|_| "zig".into());
    let optimize = env::var("ROC_LANG_ZIG_OPTIMIZE").unwrap_or_else(|_| {
        if env::var("PROFILE").as_deref() == Ok("release") {
            "ReleaseSafe".into()
        } else {
            "Debug".into()
        }
    });

    let prefix = out_dir.join("zig-out");
    let cache_dir = out_dir.join("zig-cache");

    let mut cmd = Command::new(&zig);
    cmd.current_dir(manifest_dir.join("zig"));
    cmd.arg("build");
    cmd.arg(format!("-Doptimize={optimize}"));
    if let Ok(jobs) = env::var("ROC_LANG_ZIG_JOBS") {
        cmd.arg(format!("-j{jobs}"));
    }
    if let Some(target) = zig_target() {
        cmd.arg(format!("-Dtarget={target}"));
    }
    cmd.arg("--prefix").arg(&prefix);
    cmd.arg("--cache-dir").arg(&cache_dir);

    let status = cmd.status().unwrap_or_else(|err| {
        panic!(
            "failed to run `{zig} build`: {err}\n\
             Install Zig 0.17.1 and put it on PATH, or set the ZIG environment variable."
        )
    });
    assert!(status.success(), "`{zig} build` failed with {status}");

    let lib_dir = prefix.join("lib");
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=roc_lang");
}
