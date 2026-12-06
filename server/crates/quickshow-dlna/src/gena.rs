//! GENA eventing: subscriptions to the ContentDirectory and ConnectionManager services, and
//! the NOTIFY messages sent to subscribers.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::xml::escape;

/// Shortest subscription the server grants, in seconds.
const MIN_TIMEOUT: u64 = 60;
/// Longest subscription the server grants, in seconds.
const MAX_TIMEOUT: u64 = 86_400;
/// Subscription length when the subscriber does not ask for one.
const DEFAULT_TIMEOUT: u64 = 1800;
/// Most subscriptions kept (threat R6).
const MAX_SUBSCRIPTIONS: usize = 64;
/// Time allowed for delivering one NOTIFY.
const NOTIFY_TIMEOUT: Duration = Duration::from_secs(10);

/// The evented services.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Service {
    /// ContentDirectory: `SystemUpdateID`, `ContainerUpdateIDs`.
    ContentDirectory,
    /// ConnectionManager: protocol info and connection IDs.
    ConnectionManager,
}

/// Parses a `TIMEOUT` header (`Second-N` or `infinite`), clamped to 60–86400 seconds;
/// missing, malformed or infinite values get the default of 1800 (as in ApusDLNA).
#[must_use]
pub fn parse_timeout(header: Option<&str>) -> u64 {
    header
        .and_then(|value| {
            let value = value.trim();
            let digits = value
                .get(..7)
                .filter(|prefix| prefix.eq_ignore_ascii_case("second-"))
                .map(|_| &value[7..])?;
            digits.parse::<u64>().ok()
        })
        .map_or(DEFAULT_TIMEOUT, |seconds| {
            seconds.clamp(MIN_TIMEOUT, MAX_TIMEOUT)
        })
}

/// A callback URL split for delivery.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Callback {
    /// Where to connect.
    pub address: SocketAddr,
    /// The `Host` header value.
    pub host: String,
    /// The request path.
    pub path: String,
}

/// Parses the first `<http://host:port/path>` of a `CALLBACK` header. Only numeric IPv4
/// hosts are accepted, and only when the host is the subscriber's own address (threat
/// R3: the server must not be made to send requests to arbitrary hosts).
#[must_use]
pub fn parse_callback(header: &str, subscriber: IpAddr) -> Option<Callback> {
    let url = header.trim().strip_prefix('<')?.split('>').next()?;
    let rest = url.strip_prefix("http://")?;
    let (host, path) = rest
        .split_once('/')
        .map_or((rest, "/".to_owned()), |(host, path)| {
            (host, format!("/{path}"))
        });
    let address: SocketAddr = if host.contains(':') {
        host.parse().ok()?
    } else {
        SocketAddr::new(host.parse().ok()?, 80)
    };
    let subscriber = match subscriber {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 @ IpAddr::V4(_) => v4,
    };
    (address.ip() == subscriber).then(|| Callback {
        address,
        host: host.to_owned(),
        path,
    })
}

/// One subscription.
#[derive(Clone, Debug)]
struct Subscription {
    /// The evented service.
    service: Service,
    /// Where events go.
    callback: Callback,
    /// When it lapses.
    expires: Instant,
    /// The next event sequence number.
    sequence: u32,
}

/// The subscription table.
#[derive(Debug, Default)]
pub struct Subscriptions {
    /// Subscriptions by SID.
    table: Mutex<HashMap<String, Subscription>>,
}

/// What a SUBSCRIBE or renewal produced.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Granted {
    /// The subscription ID (`uuid:…`).
    pub sid: String,
    /// The granted length in seconds.
    pub timeout: u64,
}

impl Subscriptions {
    /// Locks the table, recovering from poisoning (the data stays valid).
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Subscription>> {
        self.table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Adds a subscription with a new `sid`.
    pub fn subscribe(
        &self,
        sid: String,
        service: Service,
        callback: Callback,
        timeout: u64,
    ) -> Granted {
        let now = Instant::now();
        let mut table = self.lock();
        table.retain(|_, subscription| subscription.expires > now);
        while table.len() >= MAX_SUBSCRIPTIONS {
            let oldest = table
                .iter()
                .min_by_key(|(_, s)| s.expires)
                .map(|(sid, _)| sid.clone());
            match oldest {
                Some(oldest) => table.remove(&oldest),
                None => break,
            };
        }
        table.insert(
            sid.clone(),
            Subscription {
                service,
                callback,
                expires: now + Duration::from_secs(timeout),
                sequence: 0,
            },
        );
        Granted { sid, timeout }
    }

    /// Renews a subscription; `None` when the SID is unknown or lapsed (answer 412).
    pub fn renew(&self, sid: &str, timeout: u64) -> Option<Granted> {
        let now = Instant::now();
        let mut table = self.lock();
        let subscription = table.get_mut(sid).filter(|s| s.expires > now)?;
        subscription.expires = now + Duration::from_secs(timeout);
        Some(Granted {
            sid: sid.to_owned(),
            timeout,
        })
    }

    /// Ends a subscription; returns whether it existed.
    pub fn unsubscribe(&self, sid: &str) -> bool {
        self.lock().remove(sid).is_some()
    }

    /// Takes the next event of every live subscription to a service: callback, SID and
    /// sequence number (incremented, wrapping to 1 as GENA requires).
    pub fn next_events(&self, service: Service) -> Vec<(Callback, String, u32)> {
        let now = Instant::now();
        let mut table = self.lock();
        table.retain(|_, subscription| subscription.expires > now);
        table
            .iter_mut()
            .filter(|(_, subscription)| subscription.service == service)
            .map(|(sid, subscription)| {
                let sequence = subscription.sequence;
                subscription.sequence = subscription.sequence.checked_add(1).unwrap_or(1);
                (subscription.callback.clone(), sid.clone(), sequence)
            })
            .collect()
    }

    /// Takes the initial (sequence 0) event of one new subscription.
    pub fn initial_event(&self, sid: &str) -> Option<(Callback, u32)> {
        let mut table = self.lock();
        let subscription = table.get_mut(sid)?;
        let sequence = subscription.sequence;
        subscription.sequence = subscription.sequence.checked_add(1).unwrap_or(1);
        Some((subscription.callback.clone(), sequence))
    }

    /// Returns the number of live subscriptions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Returns whether there are no subscriptions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Builds the property set body of an event.
#[must_use]
pub fn property_set(properties: &[(&str, String)]) -> String {
    let mut body = String::from(
        r#"<?xml version="1.0" encoding="utf-8"?><e:propertyset xmlns:e="urn:schemas-upnp-org:event-1-0">"#,
    );
    for (name, value) in properties {
        let _ = write!(
            body,
            "<e:property><{name}>{}</{name}></e:property>",
            escape(value)
        );
    }
    body.push_str("</e:propertyset>");
    body
}

/// Sends one NOTIFY and waits for the status line. Failures are ignored by the caller
/// (eventing is best effort; the subscriber renews or lapses).
///
/// # Errors
///
/// Fails on connection errors, timeouts or a non-2xx status.
pub async fn notify(
    callback: &Callback,
    sid: &str,
    sequence: u32,
    body: &str,
) -> std::io::Result<()> {
    let delivery = async {
        let mut stream = TcpStream::connect(callback.address).await?;
        let request = format!(
            "NOTIFY {} HTTP/1.1\r\nHOST: {}\r\nCONTENT-TYPE: text/xml; charset=\"utf-8\"\r\nNT: upnp:event\r\nNTS: upnp:propchange\r\nSID: {sid}\r\nSEQ: {sequence}\r\nCONTENT-LENGTH: {}\r\nCONNECTION: close\r\n\r\n{body}",
            callback.path,
            callback.host,
            body.len()
        );
        stream.write_all(request.as_bytes()).await?;
        let mut status = [0_u8; 12];
        stream.read_exact(&mut status).await?;
        if status.starts_with(b"HTTP/1.") && status[9] == b'2' {
            Ok(())
        } else {
            Err(std::io::Error::other("subscriber refused the event"))
        }
    };
    tokio::time::timeout(NOTIFY_TIMEOUT, delivery)
        .await
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))?
}

/// Unit tests for timeouts, callbacks and the subscription table.
#[cfg(test)]
mod tests {
    use super::{Service, Subscriptions, parse_callback, parse_timeout, property_set};
    use std::net::IpAddr;

    /// Table-driven `TIMEOUT` parsing (ported from ApusDLNA).
    #[test]
    fn timeouts() {
        assert_eq!(parse_timeout(None), 1800);
        assert_eq!(parse_timeout(Some("Second-3600")), 3600);
        assert_eq!(parse_timeout(Some("second-90")), 90);
        assert_eq!(parse_timeout(Some("Second-10")), 60);
        assert_eq!(parse_timeout(Some("Second-999999")), 86_400);
        assert_eq!(parse_timeout(Some("Second-abc")), 1800);
        assert_eq!(parse_timeout(Some("infinite")), 1800);
    }

    /// Callbacks must point back at the subscriber.
    #[test]
    fn callbacks() {
        let subscriber: IpAddr = "192.168.1.50".parse().unwrap();
        let callback =
            parse_callback("<http://192.168.1.50:49152/events/cds>", subscriber).unwrap();
        assert_eq!(callback.address.port(), 49152);
        assert_eq!(callback.path, "/events/cds");
        assert_eq!(
            parse_callback("<http://192.168.1.50>", subscriber)
                .unwrap()
                .address
                .port(),
            80
        );
        assert!(
            parse_callback("<http://10.0.0.1:80/x>", subscriber).is_none(),
            "another host"
        );
        assert!(
            parse_callback("<http://evil.example/x>", subscriber).is_none(),
            "names are refused"
        );
        assert!(
            parse_callback("http://192.168.1.50/x", subscriber).is_none(),
            "missing brackets"
        );
        let mapped: IpAddr = "::ffff:192.168.1.50".parse().unwrap();
        assert!(parse_callback("<http://192.168.1.50:1/>", mapped).is_some());
    }

    /// Subscribe, renew, sequence numbers, unsubscribe.
    #[test]
    fn table() {
        let table = Subscriptions::default();
        let callback =
            parse_callback("<http://10.0.0.2:1/e>", "10.0.0.2".parse().unwrap()).unwrap();
        let granted = table.subscribe("uuid:a".into(), Service::ContentDirectory, callback, 300);
        assert_eq!(granted.timeout, 300);
        assert_eq!(table.initial_event("uuid:a").unwrap().1, 0);
        let events = table.next_events(Service::ContentDirectory);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].2, 1);
        assert_eq!(table.next_events(Service::ConnectionManager), []);
        assert!(table.renew("uuid:a", 600).is_some());
        assert!(table.renew("uuid:missing", 600).is_none());
        assert!(table.unsubscribe("uuid:a"));
        assert!(table.is_empty());
    }

    /// Property sets escape values.
    #[test]
    fn property_sets() {
        let body = property_set(&[
            ("SystemUpdateID", "7".into()),
            ("ContainerUpdateIDs", "a&b".into()),
        ]);
        assert!(body.contains("<e:property><SystemUpdateID>7</SystemUpdateID></e:property>"));
        assert!(body.contains("a&amp;b"));
    }
}
