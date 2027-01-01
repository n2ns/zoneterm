use std::path::Path;

fn check(path: &Path, found: &mut Vec<String>) {
    if path.is_dir() {
        if !path.ends_with("target") {
            for entry in std::fs::read_dir(path).unwrap() {
                check(&entry.unwrap().path(), found);
            }
        }
    } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("src/name.rs") {
        for (line, text) in std::fs::read_to_string(path).unwrap().lines().enumerate() {
            let comment = text.trim_start().starts_with("//");
            if !comment && text.to_lowercase().contains(n2n_protocol::APP_ID) {
                found.push(format!("{}:{}", path.display(), line + 1));
            }
        }
    }
}

/// Rust code takes the name from this file, so that a rename changes one place.
#[test]
fn code_does_not_spell_out_the_name() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for part in [
        "build", "build.rs", "engine", "protocol", "server", "src", "xtask",
    ] {
        check(&root.join(part), &mut found);
    }
    assert!(found.is_empty(), "use app_name!() or app_id!(): {found:#?}");
}
