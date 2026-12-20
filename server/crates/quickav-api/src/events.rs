//! The change feed: Server-Sent Events for clients (decisions Q-API-2, Q-API-5).

use std::fmt::Write as _;

use tokio::sync::broadcast;

/// Something clients should know about right away.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Event {
    /// The library changed; changes up to this update ID are in the change log.
    Library(u64),
    /// The set of codec strings in the library changed; clients re-check capabilities.
    Codecs,
    /// Profiles were created, renamed or deleted.
    Profiles,
    /// A profile's state for an item changed (resume, watched, favourite).
    ItemState {
        /// The profile.
        profile: i64,
        /// The item.
        item: i64,
    },
    /// A profile's state for several items changed at once (marking many watched); sent
    /// as a `state` event without an item.
    ItemStates {
        /// The profile.
        profile: i64,
    },
}

/// Distributes events to every connected event stream.
///
/// Library events only carry the newest update ID; each stream then reads the change log
/// itself, so a stream that falls behind (or reconnects with `Last-Event-ID`) never
/// misses a change.
#[derive(Debug)]
pub struct EventHub {
    /// The broadcast channel; each stream holds a receiver.
    sender: broadcast::Sender<Event>,
}

impl Default for EventHub {
    /// A hub with room for 256 queued events per stream.
    fn default() -> Self {
        Self {
            sender: broadcast::channel(256).0,
        }
    }
}

impl EventHub {
    /// Publishes an event to all current streams (nothing happens without streams).
    pub fn publish(&self, event: Event) {
        let _ = self.sender.send(event);
    }

    /// Subscribes a new stream.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.sender.subscribe()
    }
}

/// Formats one Server-Sent Event: optional `id`, `event` name and single-line JSON data.
#[must_use]
pub fn sse_message(id: Option<u64>, event: &str, data: &str) -> Vec<u8> {
    let mut message = String::new();
    if let Some(id) = id {
        let _ = writeln!(message, "id: {id}");
    }
    let _ = writeln!(message, "event: {event}");
    for line in data.lines() {
        let _ = writeln!(message, "data: {line}");
    }
    message.push('\n');
    message.into_bytes()
}

/// Unit tests for the event wire format.
#[cfg(test)]
mod tests {
    use super::sse_message;

    /// Messages follow the SSE syntax; multi-line data is split.
    #[test]
    fn sse_format() {
        assert_eq!(
            sse_message(Some(7), "item", "{\"a\":1}"),
            b"id: 7\nevent: item\ndata: {\"a\":1}\n\n"
        );
        assert_eq!(
            sse_message(None, "codecs", "a\nb"),
            b"event: codecs\ndata: a\ndata: b\n\n"
        );
    }
}
