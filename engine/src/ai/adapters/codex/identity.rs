//! Codex reports must match the foreground owner of this specific terminal.
use crate::Agent;
use crate::ai::identity::{argument, verified};
use crate::ai::status::Owned;
use n2n_protocol::reports::osc;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub(crate) struct Owner {
    pid: u32,
    reports: Reports,
}

impl Owner {
    pub(crate) fn decode(&mut self, payload: &[u8], token: &[u8]) -> Option<Owned> {
        if let Some(body) = osc::body(payload, osc::CODEX_THREAD) {
            let (pid, id) = verified(body, token, ":")?.split_once(':')?;
            let pid = pid.parse::<u32>().ok()?;
            if !id.is_empty() && (pid == 0 || !Agent::Codex.accepts_session_id(id)) {
                return None;
            }
            let changed = pid != self.pid;
            if changed {
                self.pid = pid;
                self.reports = Reports::default();
            }
            return Some(Owned {
                replaced: changed && pid != 0,
                id: id.to_owned(),
            });
        }
        let body = osc::body(payload, osc::RESUME)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let (_, id) = self.reports.decode_at(body, token, self.pid, now)?;
        Some(Owned {
            replaced: false,
            id: id.unwrap_or_default(),
        })
    }
}

// Parse the OSC 7577 subset from Codex 0.178's terminal_resume.rs.
// Extract only the thread ID and never execute argv.
#[derive(Default)]
struct Reports(Option<(u32, u64)>);

impl Reports {
    fn decode_at(
        &mut self,
        body: &[u8],
        token: &[u8],
        pid: u32,
        now: u64,
    ) -> Option<(u32, Option<String>)> {
        if pid == 0
            || body.len() > 2048 - b"\x1b]7577;\x1b\\".len()
            || !(22..=64).contains(&token.len())
            || !token
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return None;
        }
        let signed = verified(body, token, ":mac=")?;
        let mut fields = signed.split(':');
        if fields.next()?.strip_prefix("pid=")? != pid.to_string() {
            return None;
        }
        let time = fields.next()?.strip_prefix("time=")?;
        let stamp = time.parse::<u64>().ok()?;
        if stamp == 0
            || stamp.to_string() != time
            || stamp.abs_diff(now) > 60
            || self
                .0
                .is_some_and(|(owner, last)| owner == pid && stamp < last)
        {
            return None;
        }
        let id = match fields.next()? {
            "clear=1" => None,
            argv => {
                let id = thread_id(argv.strip_prefix("argv=")?)?;
                if let Some(cwd) = fields.next()
                    && !absolute(&argument(cwd.strip_prefix("cwd=")?)?)
                {
                    return None;
                }
                Some(id)
            }
        };
        if fields.next().is_some() {
            return None;
        }
        self.0 = Some((pid, stamp));
        Some((pid, id))
    }
}

/// A path of Linux or macOS, or one on a Windows drive.
fn absolute(path: &str) -> bool {
    path.starts_with('/') || crate::host::windows::from_native(path).is_some()
}

fn thread_id(argv: &str) -> Option<String> {
    let mut args = argv.split(',');
    let executable = argument(args.next()?)?;
    let name = executable.rsplit(['/', '\\']).next()?;
    let name = name.strip_suffix(".exe").unwrap_or(name);
    if !absolute(&executable)
        || !(name == "codex" || name.starts_with("codex-"))
        || argument(args.next()?)? != "resume"
    {
        return None;
    }
    let id = argument(args.next()?)?;
    if !Agent::Codex.accepts_session_id(&id) {
        return None;
    }
    if let Some(flag) = args.next()
        && (argument(flag)? != "--no-daemon" || args.next().is_some())
    {
        return None;
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use n2n_protocol::reports::signature;

    const TOKEN: &[u8] = b"dummy-token-replace-me";
    const NOW: u64 = 1795543200;
    const ID: &str = "019ffb42-21af-7463-822b-91a9c57d4bee";

    fn report(time: u64, fields: &str) -> Vec<u8> {
        let signed = format!("pid=74877:time={time}:{fields}");
        format!("{signed}:mac={}", signature(&signed, TOKEN)).into_bytes()
    }

    #[test]
    fn owner_is_local_to_one_pty_and_expires_on_exit() {
        let body = format!("74877:{ID}");
        let packet = format!("7503;{body}:{}", signature(&body, TOKEN));
        let mut first = Owner::default();
        assert!(
            first
                .decode(packet.as_bytes(), b"different-terminal-key")
                .is_none()
        );
        assert_eq!(
            first.decode(packet.as_bytes(), TOKEN),
            Some(Owned {
                replaced: true,
                id: ID.into()
            })
        );
        let exit = format!("7503;0::{}", signature("0:", TOKEN));
        assert_eq!(
            first.decode(exit.as_bytes(), TOKEN),
            Some(Owned {
                replaced: false,
                id: String::new()
            })
        );
        assert_eq!(first.pid, 0);
        assert!(first.decode(b"7502;codex;id;untrusted", TOKEN).is_none());
    }

    #[test]
    fn authenticated_codex_thread_and_clear() {
        let mut reports = Reports::default();
        let argv = format!("argv=L2Jpbi9jb2RleA==,cmVzdW1l,{}", STANDARD.encode(ID));
        for suffix in ["", ",LS1uby1kYWVtb24=:cwd=L3RtcA=="] {
            assert_eq!(
                reports.decode_at(&report(NOW, &(argv.clone() + suffix)), TOKEN, 74877, NOW),
                Some((74877, Some(ID.to_owned())))
            );
        }
        let clear = b"pid=74877:time=1795543200:clear=1:mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93";
        assert_eq!(
            reports.decode_at(clear, TOKEN, 74877, NOW),
            Some((74877, None))
        );
        assert_eq!(
            reports.decode_at(&report(NOW - 1, &argv), TOKEN, 74877, NOW),
            None
        );
    }

    #[test]
    fn ignores_wrong_terminal_pid_timestamp_and_malformed_commands() {
        let mut reports = Reports::default();
        let clear = report(NOW, "clear=1");
        assert_eq!(
            reports.decode_at(&clear, b"another-token-replace-me", 74877, NOW),
            None
        );
        assert_eq!(reports.decode_at(&clear, TOKEN, 74878, NOW), None);
        for now in [NOW - 61, NOW + 61] {
            assert_eq!(reports.decode_at(&clear, TOKEN, 74877, now), None);
        }
        let id = STANDARD.encode(ID);
        for bad in [
            "clear=1:clear=1".to_string(),
            "argv=L2Jpbi9jb2RleA==,cmVzdW1l,YWJj".to_string(),
            format!("argv=L2Jpbi9zaA==,cmVzdW1l,{id}"),
            format!("argv=L2Jpbi9jb2RleA==,Zm9yaw==,{id}"),
            format!("argv=L2Jpbi9jb2RleA==,cmVzdW1l,{id},LS1ldmls"),
            format!("argv=L2Jpbi9jb2RleA==,cmVzdW1l,{id}:cwd=!!"),
        ] {
            assert_eq!(
                reports.decode_at(&report(NOW, &bad), TOKEN, 74877, NOW),
                None
            );
        }
        assert!(reports.0.is_none());
    }
}
