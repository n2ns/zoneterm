//! Shared by the n2n-server binary, which ZoneTerm installs inside each WSL distribution and on
//! the Mac, and by its tests.
#[cfg(unix)]
pub mod agy;
#[cfg(unix)]
pub mod event;
pub mod ignored;
#[cfg(unix)]
pub mod monitor;
pub mod opencode;
#[cfg(unix)]
pub mod proc;
pub mod protocol;
pub mod session;
#[cfg(unix)]
pub mod tools;

/// Run a helper command from a launch shell, and return the exit status.
#[cfg(unix)]
pub fn helper(args: &[String]) -> i32 {
    let print = |output: Option<String>| match output {
        Some(output) => {
            print!("{output}");
            0
        }
        None => 1,
    };
    match args {
        [command] if command == "opencode-config" => {
            print(opencode::config(|key| std::env::var(key).ok()).map(|c| c + "\n"))
        }
        [command, osc, body] if command == "report" => match osc.parse() {
            Ok(osc) => {
                let key = std::env::var("N2N_PTY_TOKEN").unwrap_or_default();
                monitor::report(osc, body, &key);
                0
            }
            Err(_) => 2,
        },
        [command, rest @ ..] if command == "monitor" => match monitor::Monitor::parse(rest) {
            Some(monitor) => {
                monitor.run();
                0
            }
            None => 2,
        },
        [command, rest @ ..] if command == "event" => event::run(rest),
        [command, path] if command == "agy-settings" => print(agy::settings(path, &agy::stdin())),
        [command] if command == "agy-auto" => i32::from(!agy::auto(&agy::stdin())),
        [command, seconds, rest @ ..] if command == "time-limit" => {
            tools::time_limit(seconds, rest)
        }
        [command, directory, files] if command == "list-directory" => {
            tools::list_directory(directory, files == "1", &mut std::io::stdout().lock())
        }
        _ => 2,
    }
}
