//! Static AI adapters share the terminal transport, authentication and turn lifecycle.
pub mod activity;
mod adapter;
mod adapters;
pub(crate) mod identity;
pub(crate) mod launch;
mod policy;
pub(crate) mod protocol;
pub mod recovery;
mod registry;
mod session_id;
pub(crate) mod status;

pub use launch::Launch;
pub use policy::LaunchPolicy;
pub use registry::Agent;
pub use session_id::SessionId;
