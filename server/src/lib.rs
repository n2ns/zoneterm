//! Shared by the n2n-server binary, which ZoneTerm installs on each host, and by its tests.
pub mod agy;
#[cfg(any(windows, test))]
mod client;
pub mod event;
#[cfg(unix)]
pub mod monitor;
pub mod opencode;
#[cfg(unix)]
pub mod proc;
pub mod session;
#[cfg(unix)]
pub mod tools;
#[cfg(unix)]
pub mod usage;
#[cfg(windows)]
pub mod windows;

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
        [command, client, max_age] if command == "usage" => {
            let client = n2n_protocol::usage::Client::from_name(client);
            match client.zip(max_age.parse().ok()) {
                Some((client, max_age)) => print(usage::query(client, max_age).map(|a| a.encode())),
                None => 2,
            }
        }
        [command, directory] if command == "usage-costs" => {
            print(usage::costs(directory).map(|costs| costs.encode()))
        }
        [command] if command == "usage-backtest" => print(usage::backtest()),
        _ => 2,
    }
}
