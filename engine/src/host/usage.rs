//! The subscription limits of the AI clients on a host, asked through n2n-server.
use super::{Host, Query, server, ssh};
use std::time::Duration;

pub use n2n_protocol::usage::{Client, Report, Window};

/// Whether the host can be asked now. A query must never log in, and nothing on Windows
/// itself answers one.
pub fn available(host: &Host) -> bool {
    match host {
        Host::Windows => false,
        Host::Ssh(alias) => ssh::connected(alias),
        _ => true,
    }
}

/// `max_age` is how old values that the client has kept may be to need no query. `None` when
/// n2n-server does not answer.
pub fn query(host: &Host, client: Client, max_age: Duration) -> Option<Report> {
    if !available(host) {
        return None;
    }
    let max_age = max_age.as_secs().to_string();
    let args = ["usage", client.name(), &max_age];
    let output =
        server::run_helper(&Query::default(), host, &args, Duration::from_secs(105)).ok()??;
    Report::decode(std::str::from_utf8(&output).ok()?)
}
