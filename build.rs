#[path = "build/licenses.rs"]
mod licenses;
#[path = "build/zig.rs"]
mod zig;

const LINUX: &str = "x86_64-unknown-linux-musl";
const LINUX_ARM: &str = "aarch64-unknown-linux-musl";
const MAC: &str = "aarch64-apple-darwin";

fn main() {
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {
            println!("cargo:rerun-if-changed=app.rc");
            println!("cargo:rerun-if-changed=assets/app.ico");
            let version = std::env::var("CARGO_PKG_VERSION").unwrap();
            let macros = [
                format!("VERSION_NUMBERS={},0", version.replace('.', ",")),
                format!("VERSION_TEXT=\"{version}\""),
            ];
            embed_resource::compile("app.rc", macros)
                .manifest_required()
                .expect("failed to embed the Windows icon and version");
            copy_conpty();
            write_licenses(MAC);
        }
        Ok("macos") => {
            let target = std::env::var("TARGET").unwrap();
            write_licenses(&target);
        }
        Ok("linux") => {
            write_licenses(MAC);
        }
        _ => {}
    }
}

/// Put the licenses of a release next to the executable, for the packages.
fn write_licenses(mac_server: &str) {
    println!("cargo:rerun-if-changed=build");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=Cargo.toml");
    if std::env::var("PROFILE").as_deref() != Ok("release") {
        return;
    }
    let target = std::env::var("TARGET").unwrap();
    let mut programs = vec![
        (env!("CARGO_PKG_NAME"), target.as_str()),
        ("n2n-server", LINUX),
        ("n2n-server", mac_server),
        // On Windows it also runs on this system, and adds nothing elsewhere.
        ("n2n-server", target.as_str()),
    ];
    if target.starts_with("aarch64-unknown-linux") {
        programs.push(("n2n-server", LINUX_ARM));
    }
    let directory = profile_directory().join("licenses");
    licenses::write(&directory, &programs);
    // The static Linux build contains the C library that Rust brings for this target.
    let musl = zig::zig_library().join("libc/musl/COPYRIGHT");
    std::fs::copy(&musl, directory.join("musl.txt"))
        .unwrap_or_else(|e| panic!("failed to copy {}: {e}", musl.display()));
}

/// Place the bundled ConPTY next to the executable. See vendor/conpty/N2N.md.
fn copy_conpty() {
    assert_eq!(
        std::env::var("CARGO_CFG_TARGET_ARCH").as_deref(),
        Ok("x86_64"),
        "vendor/conpty holds x64 files only"
    );
    let profile = profile_directory();
    for file in ["conpty.dll", "OpenConsole.exe"] {
        let source = std::path::Path::new("vendor/conpty").join(file);
        println!("cargo:rerun-if-changed={}", source.display());
        std::fs::copy(&source, profile.join(file))
            .unwrap_or_else(|e| panic!("failed to copy {}: {e}", source.display()));
    }
}

/// Where Cargo puts the executable.
fn profile_directory() -> std::path::PathBuf {
    // OUT_DIR lies under <profile>/build, and the executable goes in <profile>.
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    out.ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(std::path::Path::parent)
        .expect("OUT_DIR outside the profile directory")
        .to_owned()
}
