fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=app.rc");
        println!("cargo:rerun-if-changed=assets/n2n-terminal.ico");
        embed_resource::compile("app.rc", embed_resource::NONE)
            .manifest_required()
            .expect("failed to embed the Windows application icon");
        copy_conpty();
    }
}

/// Place the bundled ConPTY next to the executable. See vendor/conpty/N2N.md.
fn copy_conpty() {
    assert_eq!(
        std::env::var("CARGO_CFG_TARGET_ARCH").as_deref(),
        Ok("x86_64"),
        "vendor/conpty holds x64 files only"
    );
    // OUT_DIR lies under <profile>/build, and the executable goes in <profile>.
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let profile = out
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(std::path::Path::parent)
        .expect("OUT_DIR outside the profile directory");
    for file in ["conpty.dll", "OpenConsole.exe"] {
        let source = std::path::Path::new("vendor/conpty").join(file);
        println!("cargo:rerun-if-changed={}", source.display());
        std::fs::copy(&source, profile.join(file))
            .unwrap_or_else(|e| panic!("failed to copy {}: {e}", source.display()));
    }
}
