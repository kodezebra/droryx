//! Local-first replication between clinic PCs.
//!
//! Every PC serves its own change feed over the LAN and pulls from the peers it
//! has been told about. There is no hub, no cloud and no internet dependency;
//! the app is fully functional with no peers at all.

pub mod client;
pub mod config;
pub mod protocol;
pub mod service;

pub use config::{PeerDraft, SyncConfig};
pub use service::{Event as SyncEvent, Service, Status};
