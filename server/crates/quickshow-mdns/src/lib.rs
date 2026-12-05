//! A small mDNS / DNS-SD responder (RFC 6762, RFC 6763) announcing the QuickShow service
//! as `_quickshow._tcp` (decision Q-API-6), so the apps find servers without
//! configuration.
//!
//! It shares UDP port 5353 with any system responder (Avahi, mDNSResponder) through
//! address and port reuse, announces itself twice at start, answers browse, resolve and
//! address queries (multicast and legacy unicast), and sends goodbyes when stopped. The
//! host is announced under its own unique label, so it never conflicts with the machine's
//! own host name.

pub mod message;
mod responder;

pub use responder::{
    MDNS_GROUP, MDNS_PORT, Responder, ResponderOptions, SERVICE_TYPE, ServiceInfo,
};
