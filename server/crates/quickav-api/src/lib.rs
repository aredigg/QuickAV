//! The native QuickAV API.
//!
//! JSON over HTTP (decision Q-API-1), described in `protocol/openapi.yaml`: server info,
//! the library's codec list and client capability sessions (Q-CAP-3, Q-CAP-4), the five
//! category views, item details with per-track playability, streaming of the files with
//! byte ranges, artwork, profiles with resume/watched/favourite state (Q-STATE-1/2),
//! duplicates, and the Server-Sent Events change feed (Q-API-5). Requests pass the
//! DNS-rebinding and JSON-write guards (threat model R1, R2) first.

pub mod dto;
pub mod events;
pub mod guard;
mod hls;
mod layouts;
mod router;
pub mod session;
pub mod unlock;

pub use events::{Event, EventHub};
pub use guard::HostPolicy;
pub use router::{
    API_VERSION, Api, ApiConfig, ApiError, SESSION_HEADER, UNLOCK_COOKIE, UNLOCK_HEADER,
};
