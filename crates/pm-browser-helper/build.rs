//! Build script: lets `pandemonium-browser` find `libcef.so` at run time on Linux.
//!
//! `hermit-engine` publishes the directory holding the CEF runtime as the build
//! metadata `cef_dir`, which arrives here as `DEP_HERMIT_ENGINE_CEF_DIR`. That
//! directory and `$ORIGIN` are baked into the executable as rpath entries, so
//! the helper needs no `LD_LIBRARY_PATH` when run from the build folder; a
//! packaged helper keeps `libcef.so` and its resources beside it.

/// Emits the rpath link arguments on Linux.
fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=DEP_HERMIT_ENGINE_CEF_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    if let Ok(dir) = std::env::var("DEP_HERMIT_ENGINE_CEF_DIR") {
        println!("cargo::rustc-link-arg=-Wl,-rpath,{dir}");
        println!("cargo::rustc-link-arg=-Wl,-rpath,$ORIGIN");
    }
}
