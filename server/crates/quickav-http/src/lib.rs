//! QuickAV's own HTTP/1.1 server (decision Q-HTTP-1).
//!
//! An incremental request parser ([`parse_head`]), header lists that keep the exact case
//! and order ([`Headers`]) because some DLNA renderers depend on them, single byte ranges
//! ([`range`]), keep-alive, file bodies streamed from disk, bounded streaming bodies for
//! Server-Sent Events, and a server ([`start`]) that tracks every connection and releases
//! everything on [`RunningServer::stop`]. Structured after ApusDLNA's `Server` /
//! `Request` / `Response`.

pub mod date;
mod headers;
pub mod range;
mod request;
mod response;
mod server;

pub use headers::Headers;
pub use request::{
    Method, ParseError, Request, RequestHead, Version, parse_head, percent_decode, split_target,
};
pub use response::{Body, Response, Source, Status};
pub use server::{Handler, PeerFilter, RunningServer, ServerConfig, start};
