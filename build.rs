#[path = "build/licenses.rs"]
mod licenses;

const LINUX: &str = "x86_64-unknown-linux-musl";
const MAC: &str = "aarch64-apple-darwin";

fn main() {
    // rustc runs this program to link n2n-server for a Mac.
    if std::env::var_os(MAC_LINKER).is_some() {
        link_for_mac();
    }
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {
            println!("cargo:rerun-if-changed=app.rc");
            println!("cargo:rerun-if-changed=assets/n2n-terminal.ico");
            let version = std::env::var("CARGO_PKG_VERSION").unwrap();
            let macros = [
                format!("VERSION_NUMBERS={},0", version.replace('.', ",")),
                format!("VERSION_TEXT=\"{version}\""),
            ];
            embed_resource::compile("app.rc", macros)
                .manifest_required()
                .expect("failed to embed the Windows icon and version");
            copy_conpty();
            build_linux_server();
            build_mac_server();
            write_licenses(MAC);
        }
        Ok("macos") => {
            let target = std::env::var("TARGET").unwrap();
            build_linux_server();
            build_server("N2N_MAC_SERVER", &target, &[], "");
            write_licenses(&target);
        }
        Ok("linux") => {
            assert_eq!(
                std::env::var("CARGO_CFG_TARGET_ARCH").as_deref(),
                Ok("x86_64"),
                "n2n-server is built for x86-64 Linux only"
            );
            build_linux_server();
            build_mac_server();
            write_licenses(MAC);
        }
        _ => {}
    }
}

/// Put the licenses of a release next to the executable, for the packages of both systems.
fn write_licenses(mac_server: &str) {
    println!("cargo:rerun-if-changed=build");
    if std::env::var("PROFILE").as_deref() != Ok("release") {
        return;
    }
    let target = std::env::var("TARGET").unwrap();
    let programs = [
        ("n2n-terminal", target.as_str()),
        ("n2n-server", LINUX),
        ("n2n-server", mac_server),
    ];
    let directory = profile_directory().join("licenses");
    licenses::write(&directory, &programs);
    // The static Linux build contains the C library that Rust brings for this target.
    let musl = zig_library().join("libc/musl/COPYRIGHT");
    std::fs::copy(&musl, directory.join("musl.txt"))
        .unwrap_or_else(|e| panic!("failed to copy {}: {e}", musl.display()));
}

/// Build n2n-server for WSL distributions and SSH hosts. The static musl build needs no library
/// from them. Zig compiles its C code, SQLite, for Linux, and Rust's own lld links it.
fn build_linux_server() {
    build_server(
        "N2N_LINUX_SERVER",
        LINUX,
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

/// Set while rustc uses this program as the linker for a Mac.
const MAC_LINKER: &str = "N2N_MAC_LINKER";

/// Build n2n-server on Windows and Linux for SSH hosts that are Macs. Zig brings the description of the
/// only library it needs, libSystem, and Rust's own lld links and signs it.
fn build_mac_server() {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let library = out.join("mac-sdk/usr/lib");
    std::fs::create_dir_all(&library).unwrap();
    let system = zig_library().join("libc/darwin/libSystem.tbd");
    // Rust names these too. On a Mac they are parts of libSystem, except iconv, which
    // n2n-server does not call.
    for name in ["System", "c", "m", "iconv"] {
        std::fs::copy(&system, library.join(format!("lib{name}.tbd")))
            .expect("failed to copy libSystem.tbd from Zig");
    }
    let linker = std::env::current_exe().unwrap();
    build_server(
        "N2N_MAC_SERVER",
        MAC,
        &[
            (MAC_LINKER, "1"),
            ("SDKROOT", out.join("mac-sdk").to_str().unwrap()),
            (
                "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER",
                linker.to_str().unwrap(),
            ),
            (
                "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS",
                "-Clinker-flavor=ld64.lld",
            ),
            ("CRATE_CC_NO_DEFAULTS", "1"),
            ("CC_aarch64_apple_darwin", "zig cc -target aarch64-macos"),
            (
                "CFLAGS_aarch64_apple_darwin",
                "-O2 -fPIC -ffunction-sections -fdata-sections",
            ),
            ("AR_aarch64_apple_darwin", "zig ar"),
        ],
        " and Zig",
    );
}

/// Zig's own library directory.
fn zig_library() -> std::path::PathBuf {
    let output = std::process::Command::new("zig")
        .arg("env")
        .output()
        .expect("failed to run Zig");
    let text = String::from_utf8(output.stdout).unwrap();
    text.lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix(".lib_dir = \"")?
                .strip_suffix("\",")
        })
        .expect("no library directory in `zig env`")
        .replace(r"\\", "/")
        .into()
}

/// Run lld as rustc asks. On Windows, rustc writes the file with the arguments for a Windows
/// linker, but the one for a Mac reads a backslash as an escape.
fn link_for_mac() -> ! {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Some(file) = args.last().and_then(|arg| arg.strip_prefix('@')) {
        let text = std::fs::read_to_string(file).unwrap();
        std::fs::write(file, text.replace('\\', "/")).unwrap();
    }
    let status = std::process::Command::new("rust-lld").args(&args).status();
    std::process::exit(status.unwrap().code().unwrap_or(1))
}

/// Build n2n-server for `target` with the environment `env`, and embed it as `name`. `needs`
/// names what the build needs besides the target.
fn build_server(name: &str, target: &str, env: &[(&str, &str)], needs: &str) {
    // The lockfile and the release profile of the workspace apply to it too.
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=server/Cargo.toml");
    println!("cargo:rerun-if-changed=server/src");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // A separate target directory keeps this build off the lock of the outer one.
    let target_dir = out.join("server");
    // Of the flags of the outer build, only those that hide local paths apply here. Cargo joins
    // them with the flags of the target in `env`.
    let flags = std::env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    let remap: Vec<_> = flags
        .split('\x1f')
        .filter(|flag| flag.starts_with("--remap-path-prefix="))
        .collect();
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
        .arg("--config")
        .arg(format!("target.'cfg(all())'.rustflags={remap:?}"))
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
