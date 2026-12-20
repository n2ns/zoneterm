//! The N2N helper inside a WSL distribution. N2N installs it in `~/.n2n-server` and talks to
//! it over standard input and output, so reading the distribution's files needs no tools from
//! the distribution. It exits when N2N closes its input.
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
    eprintln!("n2n-server runs only inside a WSL distribution");
    std::process::exit(2);
}
