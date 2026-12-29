//! Frames between ZoneTerm and n2n-server over the server's standard input and output.
//!
//! A frame is a little-endian u32 with the length of the rest, a u32 request ID, a one-byte
//! operation or status, and the payload. Each response carries the ID of its request.
//! The server first sends an empty `DATA` frame with ID 0, so ZoneTerm knows that it started.
use std::io::{self, Read, Write};

/// Read one regular file. Payload: the u64 byte limit, then the path.
pub const READ_FILE: u8 = 1;

/// Check that a client can resume a session. Payload: see [`SessionCheck`]. The reply
/// holds one byte, 1 when the session can be resumed. It is `UNAVAILABLE` when the records could
/// not be read now.
pub const CHECK_SESSION: u8 = 2;

/// Run one of the server's helper commands. Payload: its NUL-separated arguments. The reply
/// holds its output if it succeeds.
pub const RUN_HELPER: u8 = 3;

/// Save one regular file. Payload: see [`FileWrite`]. The reply is empty.
pub const WRITE_FILE: u8 = 4;

/// Store the start of a file that was dropped on a terminal. Payload: its name, a NUL and the
/// first bytes. The reply holds the path of the new file.
pub const START_DROP: u8 = 5;

/// Add to a file that `START_DROP` made. Payload: its path, a NUL and the next bytes. The reply
/// is empty.
pub const APPEND_DROP: u8 = 6;

/// The response payload holds the requested data.
pub const DATA: u8 = 0;
/// The path names a directory, device, FIFO or another file that is not regular.
pub const NOT_FILE: u8 = 1;
pub const TOO_LARGE: u8 = 2;
pub const UNAVAILABLE: u8 = 3;
/// The file is not the one that the write expects to replace.
pub const CHANGED: u8 = 4;
/// The user may not write the file.
pub const DENIED: u8 = 5;

// Above the largest file ZoneTerm reads, so a corrupt length cannot exhaust memory.
const MAX_FRAME: usize = 64 << 20;

pub fn write_frame(out: &mut impl Write, id: u32, kind: u8, payload: &[u8]) -> io::Result<()> {
    let length = u32::try_from(payload.len() + 5).map_err(io::Error::other)?;
    out.write_all(&length.to_le_bytes())?;
    out.write_all(&id.to_le_bytes())?;
    out.write_all(&[kind])?;
    out.write_all(payload)?;
    out.flush()
}

/// The next frame, or `None` at the end of the input.
pub fn read_frame(input: &mut impl Read) -> io::Result<Option<(u32, u8, Vec<u8>)>> {
    let mut length = [0; 4];
    match input.read_exact(&mut length) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = u32::from_le_bytes(length) as usize;
    if !(5..=MAX_FRAME).contains(&length) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut frame = vec![0; length];
    input.read_exact(&mut frame)?;
    let id = u32::from_le_bytes(frame[..4].try_into().unwrap());
    let kind = frame[4];
    frame.drain(..5);
    Ok(Some((id, kind, frame)))
}

/// A resume check: `client` is the client's command, `store_env` the space-separated names
/// of variables that move its store, and `launcher` the PID of the ZoneTerm launcher whose
/// foreground process must be the idle client, for hibernation.
#[derive(Debug, PartialEq)]
pub struct SessionCheck<'a> {
    pub client: &'a str,
    pub id: &'a str,
    pub cwd: &'a str,
    pub store_env: &'a str,
    pub launcher: Option<u32>,
}

impl<'a> SessionCheck<'a> {
    /// The launcher as a u32, 0 for none, then the NUL-separated strings.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let fields = [self.client, self.id, self.cwd, self.store_env];
        if fields.iter().any(|f| f.contains('\0')) {
            return None;
        }
        let mut payload = self.launcher.unwrap_or(0).to_le_bytes().to_vec();
        payload.extend_from_slice(fields.join("\0").as_bytes());
        Some(payload)
    }

    pub fn decode(payload: &'a [u8]) -> Option<Self> {
        let launcher = u32::from_le_bytes(payload.get(..4)?.try_into().ok()?);
        let text = std::str::from_utf8(&payload[4..]).ok()?;
        let mut fields = text.split('\0');
        let check = Self {
            client: fields.next()?,
            id: fields.next()?,
            cwd: fields.next()?,
            store_env: fields.next()?,
            launcher: (launcher != 0).then_some(launcher),
        };
        fields.next().is_none().then_some(check)
    }
}

/// A write of a whole file. With `expected`, the file must still have the content with this
/// digest (see [`crate::files::digest`]). Without it, any content is replaced and a missing
/// file is created.
#[derive(Debug, PartialEq)]
pub struct FileWrite<'a> {
    pub path: &'a [u8],
    pub expected: Option<[u8; 32]>,
    pub data: &'a [u8],
}

impl<'a> FileWrite<'a> {
    /// One byte that tells whether a digest follows, the digest, the path length as a u32, the
    /// path and the data.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let length = u32::try_from(self.path.len()).ok()?;
        let mut payload = Vec::with_capacity(37 + self.path.len() + self.data.len());
        payload.push(u8::from(self.expected.is_some()));
        payload.extend(self.expected.iter().flatten());
        payload.extend(length.to_le_bytes());
        payload.extend(self.path);
        payload.extend(self.data);
        // The frame also holds the request ID and the operation.
        (payload.len() + 5 <= MAX_FRAME).then_some(payload)
    }

    pub fn decode(payload: &'a [u8]) -> Option<Self> {
        let (expected, rest) = match payload.split_first()? {
            (0, rest) => (None, rest),
            (1, rest) => {
                let (digest, rest) = rest.split_first_chunk()?;
                (Some(*digest), rest)
            }
            _ => return None,
        };
        let (length, rest) = rest.split_first_chunk()?;
        let (path, data) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        Some(Self {
            path,
            expected,
            data,
        })
    }
}

#[test]
fn file_writes_keep_the_path_apart_from_the_data() {
    for expected in [None, Some([7; 32])] {
        let write = FileWrite {
            path: "/home/demo/示例.txt".as_bytes(),
            expected,
            data: b"/a\0b\r\n",
        };
        let payload = write.encode().unwrap();
        assert_eq!(FileWrite::decode(&payload), Some(write));
        assert_eq!(FileWrite::decode(&payload[..20]), None);
    }
}

#[test]
fn session_checks_keep_argument_boundaries() {
    let check = SessionCheck {
        client: "codex",
        id: "00000000-0000-0000-0000-000000000005",
        cwd: "/home/demo/my project",
        store_env: "CODEX_HOME CODEX_SQLITE_HOME",
        launcher: Some(123),
    };
    let payload = check.encode().unwrap();
    assert_eq!(SessionCheck::decode(&payload), Some(check));
    let none = SessionCheck {
        launcher: None,
        store_env: "",
        ..SessionCheck::decode(&payload).unwrap()
    };
    assert_eq!(SessionCheck::decode(&none.encode().unwrap()), Some(none));
    assert!(
        SessionCheck {
            cwd: "/a\0b",
            ..SessionCheck::decode(&payload).unwrap()
        }
        .encode()
        .is_none()
    );
}
