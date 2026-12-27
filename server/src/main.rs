//! The ZoneTerm helper on the host of a shell: inside a WSL distribution, on an SSH host, on this
//! system or on Windows itself. ZoneTerm installs it in `~/.n2n-server`. Launch shells run it for
//! their helper commands. Except on Windows, ZoneTerm also talks to it over standard input and
//! output, so ZoneTerm needs no tools from the host, and it exits when ZoneTerm closes its input.
#[cfg(unix)]
mod drops;
#[cfg(unix)]
mod process;
#[cfg(unix)]
mod serve;

#[cfg(unix)]
fn main() {
    serve::main();
}

#[cfg(windows)]
fn main() {
    std::process::exit(n2n_server::windows::main());
}
