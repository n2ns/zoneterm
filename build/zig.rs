//! What the build scripts take from Zig.

/// Zig's own library directory.
pub fn zig_library() -> std::path::PathBuf {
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
