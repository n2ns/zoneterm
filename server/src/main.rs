//! The ZoneTerm helper inside a WSL distribution, on an SSH host or on a Mac. ZoneTerm installs it in `~/.n2n-server`
//! and talks to it over standard input and output, so ZoneTerm needs no tools from the host. It
//! exits when ZoneTerm closes its input. Launch shells run it for their helper commands.
#[cfg(unix)]
mod process;
#[cfg(unix)]
mod serve;

#[cfg(unix)]
fn main() {
    serve::main();
}

/// Only builds of the workspace reach this.
#[cfg(not(unix))]
fn main() {
    eprintln!("n2n-server runs only on Linux or on a Mac");
    std::process::exit(2);
}
