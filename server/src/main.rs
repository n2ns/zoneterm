//! The N2N helper inside a WSL distribution or on a Mac. N2N installs it in `~/.n2n-server`
//! and talks to it over standard input and output, so N2N needs no tools from the host. It
//! exits when N2N closes its input. Launch shells run it for their helper commands.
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
    eprintln!("n2n-server runs only inside a WSL distribution or on a Mac");
    std::process::exit(2);
}
