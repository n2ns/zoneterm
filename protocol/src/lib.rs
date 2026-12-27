//! What ZoneTerm and n2n-server share. n2n-server is built for Linux musl and macOS, and ZoneTerm
//! for Windows too, so keep this portable and its dependencies few.
pub mod files;
pub mod frames;
pub mod ignored;
pub mod reports;
