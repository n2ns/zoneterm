//! The host keys recorded in OpenSSH's known host files.
use crate::app_name;
use hmac::{Hmac, KeyInit, Mac};
use russh::keys::{Algorithm, PublicKey};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(super) enum Trust {
    Known,
    /// No key is recorded for this server.
    Unknown,
    /// Other keys are recorded for this server. This is the one to compare with.
    Changed(Record),
    Revoked(String),
}

#[derive(Clone)]
pub(super) struct Record {
    file: PathBuf,
    line: usize,
    revoked: bool,
    pub key: PublicKey,
}

impl Record {
    /// `file:line`, for messages.
    pub fn position(&self) -> String {
        format!("{}:{}", self.file.display(), self.line)
    }
}

/// Whether both use keys of one type. Every RSA signature type uses the same key.
fn same_type(a: &Algorithm, b: &Algorithm) -> bool {
    let rsa = |a: &Algorithm| matches!(a, Algorithm::Rsa { .. });
    a == b || (rsa(a) && rsa(b))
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
                        file: file.clone(),
                        line: index + 1,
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
            return Trust::Revoked(record.position());
        }
        let mut trusted = self.0.iter().filter(|r| !r.revoked);
        if trusted.clone().any(|record| same(&record)) {
            return Trust::Known;
        }
        let comparable = |record: &&Record| same_type(&record.key.algorithm(), &key.algorithm());
        let record = trusted.clone().find(comparable).or_else(|| trusted.next());
        record.map_or(Trust::Unknown, |record| Trust::Changed(record.clone()))
    }

    /// A trusted key that is recorded in none of `files`.
    pub fn outside(&self, files: &[PathBuf]) -> Option<&Record> {
        let mut trusted = self.0.iter().filter(|r| !r.revoked);
        trusted.find(|record| !files.contains(&record.file))
    }

    /// Move the recorded key types to the front, so that a known server proves itself with a
    /// recorded key.
    pub fn prefer(&self, algorithms: &mut [Algorithm]) {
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

/// The line that records `key` for `name` after `text`, with the name hashed if `hash`.
fn line(text: &[u8], name: &str, key: &PublicKey, hash: bool) -> io::Result<String> {
    let name = if hash { hashed(name) } else { name.to_owned() };
    let mut key = key.clone();
    key.set_comment("");
    let key = key.to_openssh().map_err(io::Error::other)?;
    let unfinished = text.last().is_some_and(|b| *b != b'\n');
    Ok(format!(
        "{}{name} {}\n",
        if unfinished { "\n" } else { "" },
        key.trim_end()
    ))
}

/// Alias locks cannot protect a file shared by several hosts and windows. Keep
/// one stable lock across the entire update, including replacement of the inode.
fn write_lock(_file: &Path) -> io::Result<std::fs::File> {
    #[cfg(not(test))]
    let dir = crate::platform::paths::config_root()
        .ok_or(io::ErrorKind::NotFound)?
        .join(crate::platform::CONFIG_DIR);
    #[cfg(test)]
    let dir = _file.parent().expect("test fixture directory").to_owned();
    std::fs::create_dir_all(&dir)?;
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("known-hosts.lock"))?;
    lock.lock()?;
    Ok(lock)
}

impl Records {
    /// A prompt can outlive a change in another window. Return false if the
    /// decision no longer applies. Line numbers can shift when other hosts change.
    pub(super) fn save(
        &self,
        files: &[PathBuf],
        own: usize,
        record: Option<&Path>,
        name: &str,
        key: &PublicKey,
        hash: bool,
    ) -> io::Result<bool> {
        let Some(file) = record.or_else(|| files.first().map(PathBuf::as_path)) else {
            return Ok(true);
        };
        let _lock = write_lock(file)?;
        let current = Self::read(files, name);
        let unchanged = self.0.len() == current.0.len()
            && self.0.iter().zip(&current.0).all(|(a, b)| {
                a.file == b.file && a.revoked == b.revoked && a.key.key_data() == b.key.key_data()
            });
        if !unchanged {
            return Ok(matches!(current.check(key), Trust::Known));
        }
        match current.check(key) {
            Trust::Known => {}
            Trust::Revoked(_) => return Ok(false),
            Trust::Unknown => {
                if let Some(file) = record {
                    append(file, name, key, hash)?;
                }
            }
            Trust::Changed(_) => replace(&files[..own], record, name, key, hash)?,
        }
        Ok(true)
    }
}

fn append(file: &Path, name: &str, key: &PublicKey, hash: bool) -> io::Result<()> {
    if let Some(directory) = file.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let line = line(&std::fs::read(file).unwrap_or_default(), name, key, hash)?;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(line.as_bytes())
}

/// Record `key` for `name` in `record` instead of every key that `files` trust for it. What they
/// say about other servers stays.
fn replace(
    files: &[PathBuf],
    record: Option<&Path>,
    name: &str,
    key: &PublicKey,
    hash: bool,
) -> io::Result<()> {
    let mut missing = record;
    for file in files {
        let text = match std::fs::read(file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            text => text?,
        };
        let mut kept = without(&text, name);
        if missing == Some(file) {
            let line = line(&kept, name, key, hash)?;
            kept.extend_from_slice(line.as_bytes());
            missing = None;
        }
        if kept != text {
            write(file, &kept)?;
        }
    }
    missing.map_or(Ok(()), |file| append(file, name, key, hash))
}

/// `text` without the trusted keys of `name`.
fn without(text: &[u8], name: &str) -> Vec<u8> {
    let mut kept = Vec::with_capacity(text.len());
    for line in text.split_inclusive(|b| *b == b'\n') {
        if !matches!(
            parse(&String::from_utf8_lossy(line), name),
            Some((false, _))
        ) {
            kept.extend_from_slice(line);
            continue;
        }
        // The names are the first field. The rest of the line stays as it is.
        let start = line.iter().take_while(|b| b.is_ascii_whitespace()).count();
        let end = line[start..].iter().position(u8::is_ascii_whitespace);
        let (names, rest) = line[start..].split_at(end.unwrap_or(line.len() - start));
        if let Some(names) = without_name(&String::from_utf8_lossy(names), name) {
            kept.extend_from_slice(names.as_bytes());
            kept.extend_from_slice(rest);
        }
    }
    kept
}

/// The name list `names` without `name`, or `None` if no other name is left.
fn without_name(names: &str, name: &str) -> Option<String> {
    let mut wildcard = false;
    let mut left: Vec<_> = names
        .split(',')
        .filter(|pattern| {
            if pattern.starts_with('!') || !applies(pattern, name) {
                return true;
            }
            // It also stands for other servers.
            let wide = pattern.contains(['*', '?']);
            wildcard |= wide;
            wide
        })
        .map(str::to_owned)
        .collect();
    if left.iter().all(|pattern| pattern.starts_with('!')) {
        return None;
    }
    if wildcard {
        left.push(format!("!{name}"));
    }
    Some(left.join(","))
}

/// Replace the content of `file` at once, so that no failure leaves half of it.
fn write(file: &Path, text: &[u8]) -> io::Result<()> {
    // The file itself can be a link.
    let file = file.canonicalize()?;
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(format!(
        ".n2n-{:016x}",
        getrandom::u64().map_err(io::Error::other)?
    ));
    let new = file.with_file_name(name);
    let mut output = std::fs::File::create_new(&new)?;
    #[cfg(unix)]
    let permissions = file
        .metadata()
        .and_then(|m| output.set_permissions(m.permissions()));
    #[cfg(windows)]
    let permissions = Ok(());
    let written = permissions
        .and_then(|()| output.write_all(text))
        .and_then(|()| output.sync_all());
    drop(output);
    let replaced = written.and_then(|()| put(&new, &file));
    // After some failures of Windows, the new file is the only one.
    if replaced.is_err() && file.exists() {
        let _ = std::fs::remove_file(&new);
    }
    replaced
}

#[cfg(unix)]
use std::fs::rename as put;

/// Move `new` to the place of `file`, which passes its access rights on.
#[cfg(windows)]
fn put(new_file: &Path, old_file: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::ERROR_UNABLE_TO_MOVE_REPLACEMENT;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    let (new, file) = (wide(new_file), wide(old_file));
    let (none, unused) = (std::ptr::null(), std::ptr::null());
    // SAFETY: both paths end with a zero and outlive the call. The other arguments are optional.
    let replaced = unsafe { ReplaceFileW(file.as_ptr(), new.as_ptr(), none, 0, unused, unused) };
    if replaced != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // Then the old file is gone, while the new one still has its own name.
    if error.raw_os_error() == Some(ERROR_UNABLE_TO_MOVE_REPLACEMENT as i32) {
        return std::fs::rename(new_file, old_file);
    }
    Err(error)
}

/// Whether `key` is in `file`, the user's list of revoked keys. As in OpenSSH, one that cannot
/// be read lets no server through.
pub(super) fn revoked(file: &Path, key: &PublicKey) -> io::Result<bool> {
    let text = std::fs::read(file)?;
    // The binary form that `ssh-keygen -k` writes.
    if text.starts_with(b"SSHKRL\n\0") {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            tr!(
                concat!(app_name!(), " 不支持二进制格式的吊销列表"),
                concat!(
                    app_name!(),
                    " does not support the binary format of revocation lists"
                )
            ),
        ));
    }
    for (index, line) in String::from_utf8_lossy(&text).lines().enumerate() {
        let mut fields = line.split_ascii_whitespace();
        let Some(kind) = fields.next().filter(|kind| !kind.starts_with('#')) else {
            continue;
        };
        // No server logs in with a certificate here.
        if kind.ends_with("-cert-v01@openssh.com") {
            continue;
        }
        let revoked = format!("{kind} {}", fields.next().unwrap_or_default());
        let revoked = PublicKey::from_openssh(&revoked).map_err(|_| {
            let line = index + 1;
            io::Error::new(
                io::ErrorKind::InvalidData,
                tr_fmt!("第 {line} 行不是公钥", "line {line} is not a public key"),
            )
        })?;
        if revoked.key_data() == key.key_data() {
            return Ok(true);
        }
    }
    Ok(false)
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

    fn save(files: &[PathBuf], file: &Path, host: &str, key: &PublicKey, hash: bool) {
        assert!(
            Records::read(files, host)
                .save(files, files.len(), Some(file), host, key, hash)
                .unwrap()
        );
    }

    #[test]
    fn stale_confirmation_cannot_overwrite_a_new_key() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("known_hosts");
        let files = std::slice::from_ref(&file);
        let old = key(Algorithm::Ed25519);
        let first = key(Algorithm::Ed25519);
        let second = key(Algorithm::Ed25519);
        let empty = Records::read(files, "h");
        save(files, &file, "h", &old, false);
        assert!(empty.save(files, 1, Some(&file), "h", &old, false).unwrap());
        assert!(
            !empty
                .save(files, 1, Some(&file), "h", &second, false)
                .unwrap()
        );
        assert_eq!(Records::read(files, "h").0.len(), 1);
        let before = Records::read(files, "h");
        assert!(matches!(before.check(&second), Trust::Changed(_)));
        save(files, &file, "h", &first, false);
        assert!(
            !before
                .save(files, 1, Some(&file), "h", &second, false)
                .unwrap()
        );
        assert!(matches!(
            Records::read(files, "h").check(&first),
            Trust::Known
        ));
    }

    #[test]
    fn simultaneous_logins_keep_appended_and_replaced_keys() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("known_hosts");
        let old = key(Algorithm::Ed25519);
        let new = key(Algorithm::Ed25519);
        let hosts = ["first", "second", "third", "fourth"];
        for host in &hosts[..2] {
            save(std::slice::from_ref(&file), &file, host, &old, false);
        }
        let ready = std::sync::Barrier::new(hosts.len());
        std::thread::scope(|scope| {
            for host in &hosts {
                let (ready, file, new) = (&ready, &file, &new);
                let files = std::slice::from_ref(file);
                let before = Records::read(files, host);
                scope.spawn(move || {
                    ready.wait();
                    assert!(before.save(files, 1, Some(file), host, new, false).unwrap());
                });
            }
        });
        for host in hosts {
            let records = Records::read(std::slice::from_ref(&file), host);
            assert!(matches!(records.check(&new), Trust::Known), "{host}");
            assert!(matches!(records.check(&old), Trust::Changed(_)), "{host}");
        }
    }

    #[test]
    fn a_replaced_key_keeps_what_the_files_say_about_other_servers() {
        let (old, new) = (key(Algorithm::Ed25519), key(Algorithm::Ed25519));
        let (o, n) = (old.to_openssh().unwrap(), new.to_openssh().unwrap());
        let hashed_name = hashed("h");
        let text = format!(
            "# h {o}\r\nh {o} old\r\n  a,h,192.0.2.1\t{o} two  words\r\n{hashed_name} {o}\n\
             other {o}\n*.lab,h {o}\nh*,!hx {o}\n@revoked h {o}\n@cert-authority h {o}\n[h]:2200 {o}"
        );
        let directory = tempfile::tempdir().unwrap();
        let files = ["missing", "one", "two"].map(|name| directory.path().join(name));
        std::fs::write(&files[1], &text).unwrap();
        std::fs::write(&files[2], format!("H {o}\n\u{e4} {o}\n")).unwrap();
        save(&files, &files[1], "h", &new, false);
        let read = |file: &Path| std::fs::read_to_string(file).unwrap();
        assert_eq!(
            read(&files[1]),
            format!(
                "# h {o}\r\na,192.0.2.1\t{o} two  words\r\nother {o}\n*.lab {o}\nh*,!hx,!h {o}\n\
                 @revoked h {o}\n@cert-authority h {o}\n[h]:2200 {o}\nh {n}\n"
            )
        );
        assert_eq!(read(&files[2]), format!("\u{e4} {o}\n"));
        assert!(!files[0].exists());
        // Only the files and the fixture's lock remain.
        assert!(directory.path().join("known-hosts.lock").exists());
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 3);
        let trust = |name, key| Records::read(&files, name).check(key);
        assert!(matches!(trust("h", &new), Trust::Known));
        assert!(matches!(trust("h", &old), Trust::Revoked(_)));
        assert!(matches!(trust("hy", &old), Trust::Known));
        // The first file of the user may not exist yet.
        save(&files, &files[0], "other", &new, true);
        let records = Records::read(&files, "other");
        assert!(matches!(records.check(&new), Trust::Known));
        assert!(matches!(records.check(&old), Trust::Changed(_)));
        assert!(records.outside(&files).is_none());
        assert!(records.outside(&files[1..]).is_some());
    }

    #[cfg(windows)]
    #[test]
    fn a_replaced_key_keeps_the_access_rights_of_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("known_hosts");
        let old = key(Algorithm::Ed25519);
        std::fs::write(&file, format!("h {}\n", old.to_openssh().unwrap())).unwrap();
        let rights = |args: &[&str]| {
            let mut icacls = std::process::Command::new("icacls");
            let output = icacls.arg(&file).args(args).output().unwrap();
            assert!(output.status.success(), "{output:?}");
            output.stdout
        };
        // Only the owner and everyone's right to read, instead of what the folder passes on.
        rights(&["/inheritance:r", "/grant:r", "*S-1-3-4:F", "*S-1-1-0:R"]);
        let before = rights(&[]);
        let files = [file.clone()];
        save(&files, &file, "h", &key(Algorithm::Ed25519), true);
        assert!(!std::fs::read_to_string(&file).unwrap().starts_with("h "));
        let text = String::from_utf8_lossy;
        assert_eq!(text(&rights(&[])), text(&before));
        assert!(directory.path().join("known-hosts.lock").exists());
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 2);
    }

    #[test]
    fn added_keys_are_known_and_keep_existing_lines() {
        let directory = tempfile::tempdir().unwrap();
        // The directory of the file may not exist yet.
        let file = directory.path().join(".ssh/known_hosts");
        let (first, second) = (key(Algorithm::Ed25519), key(Algorithm::Ed25519));
        save(std::slice::from_ref(&file), &file, "a", &first, false);
        // The last line of an edited file may have no line end.
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.trim_end()).unwrap();
        save(
            std::slice::from_ref(&file),
            &file,
            "[b]:2200",
            &second,
            true,
        );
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
