//! The CLI config overlay for OpenCode launches inside N2N.
use serde_json::{Value, json};
use std::path::PathBuf;

/// OpenCode's CLI config overlay with N2N's plugin added. Overlays replace arrays, so carry
/// forward any user plugin entries from `cli.json`. `env` reads the launch environment.
pub fn config(env: impl Fn(&str) -> Option<String>) -> Option<String> {
    let overlay = env("OPENCODE_CLI_CONFIG_CONTENT").filter(|c| !c.is_empty());
    let mut config: Value = serde_json::from_str(overlay.as_deref().unwrap_or("{}")).ok()?;
    let root = match env("XDG_CONFIG_HOME").filter(|r| !r.is_empty()) {
        Some(root) => PathBuf::from(root),
        None => PathBuf::from(env("HOME")?).join(".config"),
    };
    let path = root.join("opencode/cli.json");
    let disk: Value = if path.exists() {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?
    } else {
        json!({})
    };
    let (config_map, disk) = (config.as_object_mut()?, disk.as_object()?);
    if !config_map.contains_key("plugins") {
        let plugins = disk.get("plugins").cloned().unwrap_or(json!([]));
        config_map.insert("plugins".into(), plugins);
    }
    // The default shared tab strip shows unrelated sessions from the same directory.
    if !disk.contains_key("tabs") && !config_map.contains_key("tabs") {
        config_map.insert("tabs".into(), json!({"mode": "off"}));
    }
    let plugin = format!("{}/opencode", env("N2N_DIR")?);
    config_map
        .get_mut("plugins")?
        .as_array_mut()?
        .push(plugin.into());
    Some(config.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn run(vars: &[(&str, &str)]) -> Option<Value> {
        let vars: HashMap<_, _> = vars.iter().copied().collect();
        config(|key| vars.get(key).map(|v| v.to_string()))
            .map(|c| serde_json::from_str(&c).unwrap())
    }

    #[test]
    fn adds_the_plugin_and_keeps_user_settings() {
        let root = std::env::temp_dir().join(format!("n2n-opencode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let xdg = root.to_str().unwrap();
        let base = [("XDG_CONFIG_HOME", xdg), ("N2N_DIR", "/tmp/n2n-ai.x")];
        assert_eq!(
            run(&base),
            Some(json!({"plugins": ["/tmp/n2n-ai.x/opencode"], "tabs": {"mode": "off"}}))
        );
        std::fs::create_dir_all(root.join("opencode")).unwrap();
        std::fs::write(
            root.join("opencode/cli.json"),
            r#"{"plugins": ["user"], "tabs": {}}"#,
        )
        .unwrap();
        assert_eq!(
            run(&base),
            Some(json!({"plugins": ["user", "/tmp/n2n-ai.x/opencode"]}))
        );
        let overlay = [
            base[0],
            base[1],
            (
                "OPENCODE_CLI_CONFIG_CONTENT",
                r#"{"plugins": ["mine"], "x": 1}"#,
            ),
        ];
        assert_eq!(
            run(&overlay),
            Some(json!({"plugins": ["mine", "/tmp/n2n-ai.x/opencode"], "x": 1}))
        );
        // Invalid configs and a missing N2N directory leave the launch without an overlay.
        assert_eq!(run(&[base[0]]), None);
        assert_eq!(
            run(&[base[0], base[1], ("OPENCODE_CLI_CONFIG_CONTENT", "[")]),
            None
        );
        assert_eq!(
            run(&[
                base[0],
                base[1],
                ("OPENCODE_CLI_CONFIG_CONTENT", r#"{"plugins": 1}"#)
            ]),
            None
        );
        std::fs::write(root.join("opencode/cli.json"), "{").unwrap();
        assert_eq!(run(&base), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
