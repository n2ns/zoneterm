//! The host keys recorded in OpenSSH's known host files.
use hmac::{Hmac, KeyInit, Mac};
use russh::keys::{Algorithm, PublicKey};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(super) enum Trust {
    Known,
    /// No key is recorded for this server.
    Unknown,
    /// Other keys are recorded for this server. The position names one of them.
    Changed(String),
    Revoked(String),
}

struct Record {
    /// `file:line`, for messages.
    position: String,
    revoked: bool,
    key: PublicKey,
}

/// The keys recorded for one server.
pub(super) struct Records(Vec<Record>);

impl Records {
    pub fn read(files: &[PathBuf], name: &str) -> Self {
        let mut records = Vec::new();
        for file in files {
            let Ok(text) = std::fs::read(file) else {
                continue;
            };
            for (index, line) in String::from_utf8_lossy(&text).lines().enumerate() {
                if let Some((revoked, key)) = parse(line, name) {
                    records.push(Record {
                        position: format!("{}:{}", file.display(), index + 1),
                        revoked,
                        key,
                    });
                }
            }
        }
        Self(records)
    }

    pub fn check(&self, key: &PublicKey) -> Trust {
        let same = |record: &&Record| record.key.key_data() == key.key_data();
        if let Some(record) = self.0.iter().find(|r| r.revoked && same(r)) {
            return Trust::Revoked(record.position.clone());
        }
        let mut trusted = self.0.iter().filter(|r| !r.revoked);
        let Some(first) = trusted.clone().next() else {
            return Trust::Unknown;
        };
        if trusted.any(|record| same(&record)) {
            Trust::Known
        } else {
            Trust::Changed(first.position.clone())
        }
    }

    /// Move the recorded key types to the front, so that a known server proves itself with a
    /// recorded key.
    pub fn prefer(&self, algorithms: &mut [Algorithm]) {
        // Every RSA signature type uses the same key.
        let rsa = |a: &Algorithm| matches!(a, Algorithm::Rsa { .. });
        let same_type = |a: &Algorithm, b: &Algorithm| a == b || (rsa(a) && rsa(b));
        algorithms.sort_by_key(|algorithm| {
            !self
                .0
                .iter()
                .any(|r| !r.revoked && same_type(&r.key.algorithm(), algorithm))
        });
    }
}

/// The key on `line` if it applies to `name`, and whether it is revoked. Certificate
/// authorities are not used, so their lines are skipped.
fn parse(line: &str, name: &str) -> Option<(bool, PublicKey)> {
    let mut fields = line.split_ascii_whitespace();
    let mut names = fields.next()?;
    let revoked = names == "@revoked";
    if revoked {
        names = fields.next()?;
    }
    if names.starts_with(['#', '@']) || !applies(names, name) {
        return None;
    }
    let key = format!("{} {}", fields.next()?, fields.next()?);
    Some((revoked, PublicKey::from_openssh(&key).ok()?))
}

fn applies(names: &str, name: &str) -> bool {
    let mut found = false;
    for pattern in names.split(',') {
        if let Some(hashed) = pattern.strip_prefix("|1|") {
            found |= hash_matches(hashed, name).unwrap_or(false);
        } else if let Some(excluded) = pattern.strip_prefix('!') {
            if super::config::matches_pattern(excluded, name) {
                return false;
            }
        } else {
            found |= super::config::matches_pattern(pattern, name);
        }
    }
    found
}

fn hash_matches(hashed: &str, name: &str) -> Option<bool> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let (salt, hash) = hashed.split_once('|')?;
    let mac = Hmac::<sha1::Sha1>::new_from_slice(&STANDARD.decode(salt).ok()?).ok()?;
    let hash = STANDARD.decode(hash).ok()?;
    Some(mac.chain_update(name).verify_slice(&hash).is_ok())
}

/// `name` as OpenSSH writes it with `HashKnownHosts`.
fn hashed(name: &str) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use russh::keys::ssh_key::rand_core::Rng;
    let mut salt = [0; 20];
    russh::keys::key::safe_rng().fill_bytes(&mut salt);
    let mac = Hmac::<sha1::Sha1>::new_from_slice(&salt).expect("HMAC takes a key of any length");
    let hash = mac.chain_update(name).finalize().into_bytes();
    format!("|1|{}|{}", STANDARD.encode(salt), STANDARD.encode(hash))
}

/// Record `key` for `name` at the end of `file`, with the name hashed if `hash`.
pub(super) fn add(file: &Path, name: &str, key: &PublicKey, hash: bool) -> io::Result<()> {
    let name = if hash { hashed(name) } else { name.to_owned() };
    let mut key = key.clone();
    key.set_comment("");
    let key = key.to_openssh().map_err(io::Error::other)?;
    if let Some(directory) = file.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let unfinished = std::fs::read(file).is_ok_and(|text| text.last().is_some_and(|b| *b != b'\n'));
    let line = format!(
        "{}{name} {}\n",
        if unfinished { "\n" } else { "" },
        key.trim_end()
    );
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::keys::{HashAlg, PrivateKey, key::safe_rng};

    fn key(algorithm: Algorithm) -> PublicKey {
        PrivateKey::random(&mut safe_rng(), algorithm)
            .unwrap()
            .public_key()
            .clone()
    }

    fn records(text: &str, name: &str) -> Records {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("known_hosts");
        std::fs::write(&file, text).unwrap();
        Records::read(&[directory.path().join("missing"), file], name)
    }

    fn state(text: &str, name: &str, key: &PublicKey) -> &'static str {
        match records(text, name).check(key) {
            Trust::Known => "known",
            Trust::Unknown => "unknown",
            Trust::Changed(_) => "changed",
            Trust::Revoked(_) => "revoked",
        }
    }

    #[test]
    fn checks_a_key_against_every_line_for_the_server() {
        let (key, other) = (key(Algorithm::Ed25519), key(Algorithm::Ed25519));
        let (good, bad) = (key.to_openssh().unwrap(), other.to_openssh().unwrap());
        for (text, name, expected) in [
            (format!("h {good}\r\n"), "h", "known"),
            (format!("h {good} me@laptop\n"), "H", "known"),
            (format!("a,h,192.0.2.1 {good}\n"), "192.0.2.1", "known"),
            (format!("h {bad}\nh {good}\n"), "h", "known"),
            (format!("h {bad}\n"), "h", "changed"),
            (format!("other {bad}\n"), "h", "unknown"),
            (format!("# h {good}\n\nh\nh broken\n"), "h", "unknown"),
            (format!("[h]:2200 {good}\n"), "[h]:2200", "known"),
            (format!("[h]:2200 {good}\n"), "h", "unknown"),
            (format!("*.lab,!x.lab {good}\n"), "a.lab", "known"),
            (format!("*.lab,!x.lab {good}\n"), "x.lab", "unknown"),
            (format!("@revoked * {good}\nh {good}\n"), "h", "revoked"),
            (format!("@revoked * {bad}\nh {good}\n"), "h", "known"),
            (format!("@revoked * {bad}\n"), "h", "unknown"),
            (format!("@cert-authority h {good}\n"), "h", "unknown"),
        ] {
            assert_eq!(state(&text, name, &key), expected, "{text}");
        }
    }

    #[test]
    fn a_key_of_an_unrecorded_type_counts_as_changed() {
        use russh::keys::EcdsaCurve::NistP256;
        let recorded = key(Algorithm::Ecdsa { curve: NistP256 });
        let text = format!("h {}\n", recorded.to_openssh().unwrap());
        assert_eq!(state(&text, "h", &key(Algorithm::Ed25519)), "changed");
        // The recorded type comes first, so an honest server never gets there.
        let mut algorithms = vec![
            Algorithm::Ed25519,
            Algorithm::Ecdsa { curve: NistP256 },
            Algorithm::Rsa {
                hash: Some(HashAlg::Sha512),
            },
        ];
        records(&text, "h").prefer(&mut algorithms);
        assert_eq!(algorithms[0], Algorithm::Ecdsa { curve: NistP256 });
        assert_eq!(algorithms[1], Algorithm::Ed25519);
    }

    #[test]
    fn finds_hashed_names() {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let key = key(Algorithm::Ed25519);
        let salt = [7; 20];
        let mac = Hmac::<sha1::Sha1>::new_from_slice(&salt).unwrap();
        let hash = mac.chain_update("[h]:2200").finalize().into_bytes();
        let text = format!(
            "|1|{}|{} {}\n",
            STANDARD.encode(salt),
            STANDARD.encode(hash),
            key.to_openssh().unwrap()
        );
        assert_eq!(state(&text, "[h]:2200", &key), "known");
        assert_eq!(state(&text, "h", &key), "unknown");
    }

    #[test]
    fn added_keys_are_known_and_keep_existing_lines() {
        let directory = tempfile::tempdir().unwrap();
        // The directory of the file may not exist yet.
        let file = directory.path().join(".ssh/known_hosts");
        let (first, second) = (key(Algorithm::Ed25519), key(Algorithm::Ed25519));
        add(&file, "a", &first, false).unwrap();
        // The last line of an edited file may have no line end.
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.trim_end()).unwrap();
        add(&file, "[b]:2200", &second, true).unwrap();
        let files = [file.clone()];
        assert!(matches!(
            Records::read(&files, "a").check(&first),
            Trust::Known
        ));
        assert!(matches!(
            Records::read(&files, "[b]:2200").check(&second),
            Trust::Known
        ));
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.starts_with("a ") && !text.contains("2200"), "{text}");
        // The system's own tool finds the hashed name.
        let found = std::process::Command::new("ssh-keygen")
            .args(["-F", "[b]:2200", "-f"])
            .arg(&file)
            .output()
            .unwrap();
        assert!(found.status.success(), "{found:?}");
    }
}
