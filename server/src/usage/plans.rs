//! What the plans are worth. The vendors publish only ratios between their own plans, so these
//! are measurements of full weeks at API prices, as of 2026-12-28: wokey.ai for Claude and Codex,
//! techstackups.com for Google AI Pro. Ratios of the vendors fill the gaps.
use n2n_protocol::usage::Client;

pub(super) struct Plan {
    /// The name to show.
    pub name: String,
    /// The worth of a week in USD.
    pub week_usd: f64,
    /// Whether the plan could also be another one.
    pub guessed: bool,
}

/// The plan that a client reports. An unknown one counts as the smallest of the client.
pub(super) fn plan(client: Client, reported: &str) -> Plan {
    let lower = reported.to_ascii_lowercase();
    let (name, week_usd, guessed) = match client {
        Client::Claude if lower.contains("ultra") || lower.contains("max_20x") => {
            ("Ultra", 2500., false)
        }
        Client::Claude if lower.contains("max") => ("Max", 1250., false),
        Client::Claude if lower == "pro" || lower == "claude_pro" => ("Pro", 251., false),
        Client::Claude => (reported, 251., true),
        Client::Codex => match lower.as_str() {
            "plus" => ("Plus", 97., false),
            "prolite" => ("Pro 100", 927., false),
            // Codex does not tell Pro 200 from Pro 500.
            "pro" => ("Pro", 1838., true),
            _ => (reported, 97., true),
        },
        // The two Ultra plans have the same name. This is the smaller one.
        Client::Agy if lower.contains("ultra") => ("AI Ultra", 600., true),
        Client::Agy if lower.ends_with("pro") => ("AI Pro", 121., false),
        Client::Agy => (reported, 121., true),
    };
    Plan {
        name: name.into(),
        week_usd,
        guessed,
    }
}

/// USD per million tokens: input, cached input, cache writes for 5 minutes and for an hour,
/// output. Prices of the vendors as of 2027-01-01, for short contexts.
pub(super) fn price(model: &str) -> Option<[f64; 5]> {
    const PRICES: [(&str, [f64; 5]); 10] = [
        ("claude-fable", [8., 0.2, 10., 16., 40.]),
        ("claude-opus-4", [5., 0.5, 6.25, 10., 25.]),
        ("claude-opus", [4., 0.2, 5., 8., 20.]),
        ("claude-sonnet", [2., 0.1, 2.5, 4., 10.]),
        ("claude-haiku", [0.1, 0.01, 0.125, 0.2, 0.5]),
        ("gpt-6.3-astra", [8., 0.4, 10., 20., 40.]),
        ("gpt-6.2-astra", [8., 0.4, 10., 20., 40.]),
        ("gpt-6.2-sol", [2., 0.1, 2.5, 5., 10.]),
        ("gpt-6.1-terra", [1., 0.05, 1.25, 2.5, 5.]),
        ("gpt-6-luna", [0.1, 0.01, 0.125, 0.25, 0.5]),
    ];
    PRICES
        .iter()
        .find(|(name, _)| model.starts_with(name))
        .map(|(_, price)| *price)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_what_the_clients_report() {
        let name = |client, reported| plan(client, reported).name;
        assert_eq!(name(Client::Claude, "default_claude_max_20x"), "Ultra");
        assert_eq!(name(Client::Claude, "default_claude_max_5x"), "Max");
        assert_eq!(name(Client::Codex, "prolite"), "Pro 100");
        assert_eq!(name(Client::Agy, "Google AI Pro"), "AI Pro");
        let unknown = plan(Client::Codex, "edu");
        assert_eq!((unknown.name.as_str(), unknown.guessed), ("edu", true));
    }
}
