//! Best-effort UPnP/DLNA MediaServer support (decision: DLNA is not a primary goal).
//!
//! A port of ApusDLNA's behaviour without transcoding: SSDP discovery ([`Ssdp`]), the
//! device and service descriptions, ContentDirectory browsing over the same five
//! categories as the apps ([`cds`]), ConnectionManager, GENA eventing with callbacks
//! restricted to the subscriber's own address (threat R3), and DLNA streaming headers.
//! Everything uses the restricted access level: DLNA renderers cannot enter a PIN.

pub mod cds;
pub mod description;
pub mod didl;
pub mod gena;
mod handler;
pub mod ids;
pub mod ssdp;
pub mod xml;

pub use handler::{Dlna, DlnaConfig, uuid_from_hex};
pub use ssdp::{Ssdp, SsdpConfig};
