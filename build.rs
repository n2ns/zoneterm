fn main() {
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {
            println!("cargo:rerun-if-changed=app.rc");
            println!("cargo:rerun-if-changed=assets/n2n-terminal.ico");
            embed_resource::compile("app.rc", embed_resource::NONE)
                .manifest_required()
                .expect("failed to embed the Windows application icon");
            copy_conpty();
            build_linux_server("N2N_SERVER");
        }
        // The Mac runs the server built for N2N's own target, and SSH hosts run the Linux one.
        Ok("macos") => {
            build_server("N2N_SERVER", &std::env::var("TARGET").unwrap(), &[], "");
            build_linux_server("N2N_LINUX_SERVER");
        }
        _ => {}
    }
}

/// Build n2n-server for WSL distributions and SSH hosts. The static musl build needs no library
/// from them. Zig compiles its C code, SQLite, for Linux, and Rust's own lld links it.
fn build_linux_server(name: &str) {
    build_server(
        name,
        "x86_64-unknown-linux-musl",
        &[
            ("CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER", "rust-lld"),
            // cc passes Rust's target name, which Zig rejects. Without its defaults, Zig gets
            // its own target name and these flags.
            ("CRATE_CC_NO_DEFAULTS", "1"),
            (
                "CC_x86_64_unknown_linux_musl",
                "zig cc -target x86_64-linux-musl",
            ),
            (
                "CFLAGS_x86_64_unknown_linux_musl",
                "-O2 -fPIC -ffunction-sections -fdata-sections",
            ),
            ("AR_x86_64_unknown_linux_musl", "zig ar"),
        ],
        " and Zig",
    );
}

/// Build n2n-server for `target` with the environment `env`, and embed it as `name`. `needs`
/// names what the build needs besides the target.
fn build_server(name: &str, target: &str, env: &[(&str, &str)], needs: &str) {
    println!("cargo:rerun-if-changed=server/Cargo.toml");
    println!("cargo:rerun-if-changed=server/src");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // A separate target directory keeps this build off the lock of the outer one.
    let target_dir = out.join("server");
    let status = std::process::Command::new(std::env::var("CARGO").unwrap())
        .args([
            "build",
            "--locked",
            "--release",
            "--package",
            "n2n-server",
            "--target",
            target,
        ])
        .arg("--target-dir")
        .arg(&target_dir)
        .envs(env.iter().copied())
        .env("CARGO_PROFILE_RELEASE_STRIP", "symbols")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .status()
        .expect("failed to run cargo for n2n-server");
    assert!(
        status.success(),
        "failed to build n2n-server; it needs `rustup target add {target}`{needs}"
    );
    let binary = target_dir.join(target).join("release").join("n2n-server");
    let bytes = std::fs::read(&binary).expect("n2n-server binary missing");
    // The install directory is named after the content, so each build gets its own copy.
    let id = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    // Compressed, it is less than half as long to send to an SSH host.
    let compressed = out.join(format!("{name}.gz"));
    let mut file = flate2::write::GzEncoder::new(
        std::fs::File::create(&compressed).unwrap(),
        flate2::Compression::best(),
    );
    std::io::Write::write_all(&mut file, &bytes).unwrap();
    file.finish().unwrap();
    println!("cargo:rustc-env={name}={}", compressed.display());
    println!("cargo:rustc-env={name}_ID={id:016x}");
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
