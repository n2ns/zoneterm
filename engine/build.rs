//! Build n2n-server and embed it.
#[path = "../build/zig.rs"]
mod zig;
use zig::zig_library;

const LINUX: &str = "x86_64-unknown-linux-musl";
const LINUX_ARM: &str = "aarch64-unknown-linux-musl";
const MAC: &str = "aarch64-apple-darwin";

fn main() {
    // rustc runs this program to link n2n-server for a Mac.
    if std::env::var_os(MAC_LINKER).is_some() {
        link_for_mac();
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../build/zig.rs");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {
            build_linux_server("N2N_LINUX_SERVER", LINUX);
            build_mac_server();
            build_server(
                "N2N_WINDOWS_SERVER",
                &std::env::var("TARGET").unwrap(),
                &[],
                "",
            );
        }
        Ok("macos") => {
            let target = std::env::var("TARGET").unwrap();
            build_linux_server("N2N_LINUX_SERVER", LINUX);
            build_server("N2N_MAC_SERVER", &target, &[], "");
        }
        Ok("linux") => {
            build_linux_server("N2N_LINUX_SERVER", LINUX);
            match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
                Ok("x86_64") => {}
                Ok("aarch64") => build_linux_server("N2N_LINUX_ARM_SERVER", LINUX_ARM),
                _ => panic!("n2n-server is built for x86-64 and ARM64 Linux only"),
            }
            build_mac_server();
        }
        _ => {}
    }
}

/// Build n2n-server for WSL distributions, SSH hosts and Linux desktops. The static musl build
/// needs no library from them. Zig compiles its C code, SQLite, for Linux, and Rust's own lld
/// links it.
fn build_linux_server(name: &str, target: &str) {
    let arch = target.split('-').next().unwrap();
    let variable = target.replace('-', "_");
    build_server(
        name,
        target,
        &[
            (
                &format!("CARGO_TARGET_{}_LINKER", variable.to_uppercase()),
                "rust-lld",
            ),
            // cc passes Rust's target name, which Zig rejects. Without its defaults, Zig gets
            // its own target name and these flags.
            ("CRATE_CC_NO_DEFAULTS", "1"),
            (
                &format!("CC_{variable}"),
                &format!("zig cc -target {arch}-linux-musl"),
            ),
            (
                &format!("CFLAGS_{variable}"),
                "-O2 -fPIC -ffunction-sections -fdata-sections",
            ),
            (&format!("AR_{variable}"), "zig ar"),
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
    let shared = server_dir(&out);
    let sdk = shared.join("mac-sdk");
    let library = sdk.join("usr/lib");
    std::fs::create_dir_all(&library).unwrap();
    let system = zig_library().join("libc/darwin/libSystem.tbd");
    // Rust names these too. On a Mac they are parts of libSystem, except iconv, which
    // n2n-server does not call.
    for name in ["System", "c", "m", "iconv"] {
        std::fs::copy(&system, library.join(format!("lib{name}.tbd")))
            .expect("failed to copy libSystem.tbd from Zig");
    }
    // Cargo builds everything again when the path of the linker changes.
    let linker = shared
        .join("mac-linker")
        .with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::copy(std::env::current_exe().unwrap(), &linker).expect("failed to copy the linker");
    build_server(
        "N2N_MAC_SERVER",
        MAC,
        &[
            (MAC_LINKER, "1"),
            ("SDKROOT", sdk.to_str().unwrap()),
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

/// The target directory for n2n-server. A separate one keeps this build off the lock of the outer
/// one. Clippy and the tests run this program in directories of their own and share this one, so
/// that n2n-server is built once, and the cache of the check workflow holds its dependencies.
fn server_dir(out: &std::path::Path) -> std::path::PathBuf {
    // OUT_DIR lies under <target>/<profile>/build. Each profile has its own flags.
    let profile = out
        .ancestors()
        .find(|path| path.ends_with("build"))
        .and_then(|path| path.parent())
        .expect("OUT_DIR outside the profile directory");
    let name = profile.file_name().unwrap().to_str().unwrap();
    profile.with_file_name(format!("n2n-server-{name}"))
}

/// Build n2n-server for `target` with the environment `env`, and embed it as `name`. `needs`
/// names what the build needs besides the target.
fn build_server(name: &str, target: &str, env: &[(&str, &str)], needs: &str) {
    // The lockfile and the release profile of the workspace apply to it too.
    println!("cargo:rerun-if-changed=../Cargo.lock");
    println!("cargo:rerun-if-changed=../Cargo.toml");
    println!("cargo:rerun-if-changed=../server/Cargo.toml");
    println!("cargo:rerun-if-changed=../server/src");
    println!("cargo:rerun-if-changed=../protocol/Cargo.toml");
    println!("cargo:rerun-if-changed=../protocol/src");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let target_dir = server_dir(&out);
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
        // Clippy sets it, and n2n-server would be built again for the tests.
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .status()
        .expect("failed to run cargo for n2n-server");
    assert!(
        status.success(),
        "failed to build n2n-server; it needs `rustup target add {target}`{needs}"
    );
    let mut binary = target_dir.join(target).join("release").join("n2n-server");
    if target.contains("windows") {
        binary.set_extension("exe");
    }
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
