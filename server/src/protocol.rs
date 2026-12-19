//! Frames between N2N and n2n-server over the server's standard input and output. The server
//! and N2N both include this file.
//!
//! A frame is a little-endian u32 with the length of the rest, a u32 request ID, a one-byte
//! operation or status, and the payload. Each response carries the ID of its request.
//! The server first sends an empty `DATA` frame with ID 0, so N2N knows that it started.
use std::io::{self, Read, Write};

/// Read one regular file. Payload: the u64 byte limit, then the path.
pub const READ_FILE: u8 = 1;

/// The response payload holds the requested data.
pub const DATA: u8 = 0;
/// The path names a directory, device, FIFO or another file that is not regular.
pub const NOT_FILE: u8 = 1;
pub const TOO_LARGE: u8 = 2;
pub const UNAVAILABLE: u8 = 3;

// Above the largest file N2N reads, so a corrupt length cannot exhaust memory.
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
