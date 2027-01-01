//! Collect the licenses of everything a release contains besides the files in `assets` and
//! `vendor`, for the packages.
#[path = "../protocol/src/name.rs"]
#[allow(dead_code, unused_macros)]
mod name;

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Write the licenses to `directory`. `programs` names each package that is built, and for which
/// target.
pub fn write(directory: &Path, programs: &[(&str, &str)]) {
    // Each text with the packages it covers.
    let mut texts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (program, target) in programs {
        for package in dependencies(program, target) {
            let field = |name: &str| package[name].as_str().unwrap_or_default();
            let title = format!(
                "{} {} ({})",
                field("name"),
                field("version"),
                field("license")
            );
            let mut files = Vec::new();
            let folder = Path::new(field("manifest_path")).parent().unwrap();
            license_files(folder, false, &mut files);
            let mut found: Vec<_> = files
                .iter()
                .map(|file| {
                    let text = std::fs::read(file).unwrap();
                    String::from_utf8_lossy(&text).replace('\r', "")
                })
                .collect();
            if found.is_empty() {
                found.push(standard_text(&package));
            }
            for text in found {
                texts
                    .entry(text.trim_matches('\n').trim_end().to_owned())
                    .or_default()
                    .insert(title.clone());
            }
        }
    }
    let mut out = format!(
        "{} contains the following Rust packages. Each list is followed by the license \
         text that applies to it.\n",
        name::APP_NAME
    );
    for (text, packages) in texts {
        out += &format!("\n{}\n\n", "=".repeat(80));
        for package in packages {
            out += &format!("- {package}\n");
        }
        out += &format!("\n{text}\n");
    }
    std::fs::create_dir_all(directory).unwrap();
    std::fs::write(directory.join("rust-packages.txt"), out).unwrap();
    // The file preview embeds syntax definitions, which come with licenses of their own.
    let syntaxes = two_face::acknowledgement::listing().to_md();
    std::fs::write(directory.join("syntaxes.md"), syntaxes).unwrap();
    // Rust's own list for its standard library.
    let output = Command::new(std::env::var("RUSTC").unwrap())
        .args(["--print", "sysroot"])
        .output()
        .unwrap();
    let sysroot = String::from_utf8(output.stdout).unwrap();
    let library = Path::new(sysroot.trim()).join("share/doc/rust/COPYRIGHT-library.html");
    std::fs::copy(&library, directory.join("rust-library.html"))
        .unwrap_or_else(|e| panic!("failed to copy {}: {e}", library.display()));
}

/// The packages from a registry that end up in `program`.
fn dependencies(program: &str, target: &str) -> Vec<Value> {
    let cargo = |args: &[&str]| {
        let output = Command::new(std::env::var("CARGO").unwrap())
            .args(args)
            .arg("--locked")
            // The flags of the outer build are for its target, not for each `target` here.
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env_remove("RUSTFLAGS")
            .output()
            .expect("failed to run cargo");
        assert!(output.status.success(), "cargo {} failed", args[0]);
        output.stdout
    };
    // Unlike the metadata, the tree leaves out what only tests and build scripts need.
    let tree = cargo(&[
        "tree",
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
        "--package",
        program,
        "--target",
        target,
    ]);
    let tree = String::from_utf8(tree).unwrap();
    let used: BTreeSet<_> = tree
        .lines()
        .filter_map(|line| {
            let mut words = line.split(' ');
            Some((words.next()?, words.next()?.strip_prefix('v')?))
        })
        .collect();
    let metadata = cargo(&[
        "metadata",
        "--format-version",
        "1",
        "--filter-platform",
        target,
    ]);
    let metadata: Value = serde_json::from_slice(&metadata).unwrap();
    let mut packages = metadata["packages"].as_array().unwrap().clone();
    // The others are this workspace and `vendor`, whose licenses come with them.
    packages.retain(|package| {
        let name = package["name"].as_str().unwrap();
        let version = package["version"].as_str().unwrap();
        used.contains(&(name, version)) && !package["source"].is_null()
    });
    packages
}

/// The files with licenses in `directory`. Code taken from others has its own in a subfolder.
/// `all` takes every file, in a folder for them.
fn license_files(directory: &Path, all: bool, files: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
        let named = [
            "license",
            "licence",
            "copying",
            "copyright",
            "notice",
            "unlicense",
        ]
        .iter()
        .any(|start| name.starts_with(start));
        if path.is_dir() {
            if name != "tests" {
                license_files(&path, named, files);
            }
        } else if (all || named) && path.extension().is_none_or(|end| end != "rs") {
            files.push(path);
        }
    }
}

/// The text of the license that a package without a file for it names.
fn standard_text(package: &Value) -> String {
    let license = package["license"].as_str().unwrap_or_default();
    if license.contains("Apache-2.0") {
        return std::fs::read_to_string("vendor/vte/LICENSE-APACHE")
            .unwrap()
            .replace('\r', "");
    }
    assert_eq!(license, "MIT", "no license text for {}", package["name"]);
    let authors: Vec<_> = package["authors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        // Without the mail addresses.
        .map(|author| author.split(" <").next().unwrap())
        .collect();
    let owner = if authors.is_empty() {
        format!("the authors of {}", package["name"].as_str().unwrap())
    } else {
        authors.join(", ")
    };
    let text = std::fs::read_to_string("assets/LICENSE-pi").unwrap();
    let (_, terms) = text.split_once("Permission is").unwrap();
    format!("MIT License\n\nCopyright (c) {owner}\n\nPermission is{terms}")
}
