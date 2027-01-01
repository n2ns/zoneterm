//! The subscription limits of the AI clients on a host, asked through n2n-server.
use super::{Host, Query, server, ssh};
use std::time::Duration;

pub use n2n_protocol::usage::{Answer, Client, CostReport, Costs, Report, Window};

/// Whether the host can be asked now. A query must never log in, and nothing on Windows
/// itself answers one.
pub fn available(host: &Host) -> bool {
    match host {
        Host::Windows => false,
        Host::Ssh(alias) => ssh::connected(alias),
        _ => true,
    }
}

/// `max_age` is how old known values may be to need no query. All windows on a host share them.
/// `None` when n2n-server does not answer.
pub fn query(host: &Host, client: Client, max_age: Duration) -> Option<Answer> {
    let max_age = max_age.as_secs().to_string();
    Answer::decode(&run(host, &["usage", client.name(), &max_age])?)
}

/// What tasks in `directory` are likely to cost.
pub fn costs(host: &Host, directory: &str) -> Option<CostReport> {
    CostReport::decode(&run(host, &["usage-costs", directory])?)
}

fn run(host: &Host, args: &[&str]) -> Option<String> {
    if !available(host) {
        return None;
    }
    let output =
        server::run_helper(&Query::default(), host, args, Duration::from_secs(105)).ok()??;
    String::from_utf8(output).ok()
}
