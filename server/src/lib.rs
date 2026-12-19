//! Shared by n2n-server, which runs inside a WSL distribution, and by N2N on macOS, which
//! runs the same checks itself.
pub mod opencode;
pub mod protocol;
pub mod session;

/// Run a helper command from a launch shell, and return the exit status.
pub fn helper(command: &str) -> i32 {
    match command {
        "opencode-config" => match opencode::config(|key| std::env::var(key).ok()) {
            Some(config) => {
                println!("{config}");
                0
            }
            None => 1,
        },
        _ => 2,
    }
}
