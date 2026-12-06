//! SSDP discovery (UPnP Device Architecture 1.0 §1): announcements and answers to
//! `M-SEARCH` on UDP 1900.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// The SSDP multicast group.
pub const SSDP_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
/// The SSDP port.
pub const SSDP_PORT: u16 = 1900;
/// How long announcements stay valid, in seconds.
const MAX_AGE: u32 = 1800;
/// Interval of repeated announcements (well within `MAX_AGE`, as in ApusDLNA).
const REANNOUNCE: Duration = Duration::from_secs(15 * 60);
/// Most search answers per peer address and second (threat R4).
const ANSWERS_PER_SECOND: u32 = 10;

/// Decides which peers get answers.
pub type PeerCheck = Arc<dyn Fn(&SocketAddr) -> bool + Send + Sync>;

/// What the SSDP service announces.
#[derive(Clone)]
pub struct SsdpConfig {
    /// The device UUID (without `uuid:`).
    pub uuid: String,
    /// The description URL (`LOCATION`).
    pub location: String,
    /// The `SERVER` header.
    pub server: String,
    /// The interface to send multicast on.
    pub interface: Ipv4Addr,
    /// The UDP port (1900; tests use a free port).
    pub port: u16,
    /// Join the multicast group and announce (off for tests on loopback).
    pub multicast: bool,
    /// Which peers get answers (threat R4: local networks only).
    pub accept: PeerCheck,
}

/// The notification types and unique service names of the device, shared by
/// announcements, goodbyes and search answers.
fn targets(uuid: &str) -> Vec<(String, String)> {
    let base = format!("uuid:{uuid}");
    let mut list = vec![
        (
            "upnp:rootdevice".to_owned(),
            format!("{base}::upnp:rootdevice"),
        ),
        (base.clone(), base.clone()),
    ];
    for kind in [
        "urn:schemas-upnp-org:device:MediaServer:1",
        "urn:schemas-upnp-org:service:ContentDirectory:1",
        "urn:schemas-upnp-org:service:ConnectionManager:1",
    ] {
        list.push((kind.to_owned(), format!("{base}::{kind}")));
    }
    list
}

/// Builds an `ssdp:alive` or `ssdp:byebye` notification.
#[must_use]
pub fn notify(config: &SsdpConfig, nt: &str, usn: &str, alive: bool) -> String {
    if alive {
        format!(
            "NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nCACHE-CONTROL: max-age={MAX_AGE}\r\nLOCATION: {}\r\nNT: {nt}\r\nNTS: ssdp:alive\r\nSERVER: {}\r\nUSN: {usn}\r\n\r\n",
            config.location, config.server
        )
    } else {
        format!(
            "NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nNT: {nt}\r\nNTS: ssdp:byebye\r\nUSN: {usn}\r\n\r\n"
        )
    }
}

/// Builds the answer to an `M-SEARCH` for one target.
#[must_use]
pub fn search_response(config: &SsdpConfig, st: &str, usn: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age={MAX_AGE}\r\nDATE: {}\r\nEXT:\r\nLOCATION: {}\r\nSERVER: {}\r\nST: {st}\r\nUSN: {usn}\r\nContent-Length: 0\r\n\r\n",
        quickshow_http::date::format(SystemTime::now()),
        config.location,
        config.server
    )
}

/// A parsed `M-SEARCH` request.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Search {
    /// The search target.
    pub st: String,
    /// The maximum wait in seconds the searcher allows (capped at 5).
    pub mx: u64,
}

/// Parses an `M-SEARCH * HTTP/1.1` request with `MAN: "ssdp:discover"`; anything else gives
/// `None`.
#[must_use]
pub fn parse_search(datagram: &[u8]) -> Option<Search> {
    let text = std::str::from_utf8(datagram).ok()?;
    let mut lines = text.lines();
    if !lines
        .next()?
        .trim()
        .eq_ignore_ascii_case("M-SEARCH * HTTP/1.1")
    {
        return None;
    }
    let mut st = None;
    let mut mx = 1;
    let mut discover = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_uppercase().as_str() {
            "ST" => st = Some(value.to_owned()),
            "MX" => mx = value.parse::<u64>().unwrap_or(1).clamp(0, 5),
            "MAN" => {
                discover = value
                    .trim_matches('"')
                    .eq_ignore_ascii_case("ssdp:discover");
            }
            _ => {}
        }
    }
    discover.then_some(())?;
    Some(Search { st: st?, mx })
}

/// The targets an `ST` value selects: all for `ssdp:all`, otherwise exact matches.
fn matching<'a>(targets: &'a [(String, String)], st: &str) -> Vec<&'a (String, String)> {
    targets
        .iter()
        .filter(|(nt, _)| st == "ssdp:all" || nt.eq_ignore_ascii_case(st))
        .collect()
}

/// A pseudo-random delay below `max` from the clock (answers are spread over the `MX`
/// window so many devices do not answer at once).
fn jitter(max: Duration) -> Duration {
    if max.is_zero() {
        return max;
    }
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| u64::from(since.subsec_nanos()));
    let max_ms = u64::try_from(max.as_millis()).unwrap_or(5000).max(1);
    Duration::from_millis(nanos % max_ms)
}

/// Opens the UDP socket, shared with other SSDP users on the same port.
fn open_socket(config: &SsdpConfig) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_reuse_port(true)?;
    let bind = if config.multicast {
        Ipv4Addr::UNSPECIFIED
    } else {
        Ipv4Addr::LOCALHOST
    };
    socket.bind(&SocketAddr::from((bind, config.port)).into())?;
    if config.multicast {
        socket.join_multicast_v4(&SSDP_GROUP, &config.interface)?;
        socket.set_multicast_if_v4(&config.interface)?;
        socket.set_multicast_ttl_v4(2)?;
    }
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}

/// The running SSDP service.
pub struct Ssdp {
    /// Signals the task to say goodbye and stop.
    shutdown: watch::Sender<bool>,
    /// The task.
    task: JoinHandle<()>,
    /// The bound address (tests).
    local: SocketAddr,
}

impl Ssdp {
    /// Starts announcing and answering searches.
    ///
    /// # Errors
    ///
    /// Fails when the socket cannot be opened or the group joined.
    pub fn start(config: SsdpConfig) -> io::Result<Self> {
        let socket = Arc::new(open_socket(&config)?);
        let local = socket.local_addr()?;
        let (shutdown, receiver) = watch::channel(false);
        let task = tokio::spawn(run(socket, config, receiver));
        Ok(Self {
            shutdown,
            task,
            local,
        })
    }

    /// Returns the bound address.
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.local
    }

    /// Sends `ssdp:byebye` for every target and stops.
    pub async fn stop(self) {
        let _ = self.shutdown.send(true);
        let _ = self.task.await;
    }
}

/// The multicast destination.
fn group() -> SocketAddr {
    SocketAddr::V4(SocketAddrV4::new(SSDP_GROUP, SSDP_PORT))
}

/// Sends the alive (or byebye) burst for every target.
async fn announce(
    socket: &UdpSocket,
    config: &SsdpConfig,
    targets: &[(String, String)],
    alive: bool,
) {
    for (nt, usn) in targets {
        let _ = socket
            .send_to(notify(config, nt, usn, alive).as_bytes(), group())
            .await;
    }
}

/// The SSDP loop.
async fn run(socket: Arc<UdpSocket>, config: SsdpConfig, mut shutdown: watch::Receiver<bool>) {
    let targets = targets(&config.uuid);
    let config = Arc::new(config);
    if config.multicast {
        announce(&socket, &config, &targets, true).await;
    }
    let mut reannounce = tokio::time::interval(REANNOUNCE);
    reannounce.tick().await;
    let mut answered: HashMap<IpAddr, (Instant, u32)> = HashMap::new();
    let mut buffer = [0_u8; 2048];
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            _ = reannounce.tick(), if config.multicast => announce(&socket, &config, &targets, true).await,
            received = socket.recv_from(&mut buffer) => {
                let Ok((length, peer)) = received else { continue };
                if !(config.accept)(&peer) {
                    continue;
                }
                let Some(search) = parse_search(&buffer[..length]) else { continue };
                let now = Instant::now();
                answered.retain(|_, (since, _)| now.duration_since(*since) < Duration::from_secs(1));
                let entry = answered.entry(peer.ip()).or_insert((now, 0));
                if entry.1 >= ANSWERS_PER_SECOND {
                    continue;
                }
                entry.1 += 1;
                let replies: Vec<String> = matching(&targets, &search.st)
                    .into_iter()
                    .map(|(nt, usn)| {
                        let st = if search.st == "ssdp:all" { nt.as_str() } else { search.st.as_str() };
                        search_response(&config, st, usn)
                    })
                    .collect();
                if replies.is_empty() {
                    continue;
                }
                let (socket, delay) = (Arc::clone(&socket), jitter(Duration::from_secs(search.mx)));
                tokio::spawn(async move {
                    tokio::time::sleep(delay).await;
                    for reply in replies {
                        let _ = socket.send_to(reply.as_bytes(), peer).await;
                    }
                });
            }
        }
    }
    if config.multicast {
        announce(&socket, &config, &targets, false).await;
    }
}

/// Unit tests for SSDP messages.
#[cfg(test)]
mod tests {
    use super::{SsdpConfig, matching, notify, parse_search, search_response, targets};
    use std::net::Ipv4Addr;
    use std::sync::Arc;

    /// A test configuration.
    fn config() -> SsdpConfig {
        SsdpConfig {
            uuid: "1234".into(),
            location: "http://10.0.0.5:9393/dlna/description.xml".into(),
            server: "Linux UPnP/1.0 QuickShow/0.1.0".into(),
            interface: Ipv4Addr::LOCALHOST,
            port: 0,
            multicast: false,
            accept: Arc::new(|_| true),
        }
    }

    /// Five targets, as ApusDLNA announced.
    #[test]
    fn target_table() {
        let list = targets("1234");
        assert_eq!(list.len(), 5);
        assert_eq!(
            list[0],
            (
                "upnp:rootdevice".to_owned(),
                "uuid:1234::upnp:rootdevice".to_owned()
            )
        );
        assert_eq!(list[1], ("uuid:1234".to_owned(), "uuid:1234".to_owned()));
    }

    /// Alive, byebye and search answers carry the right headers.
    #[test]
    fn messages() {
        let config = config();
        let alive = notify(
            &config,
            "upnp:rootdevice",
            "uuid:1234::upnp:rootdevice",
            true,
        );
        assert!(
            alive.starts_with("NOTIFY * HTTP/1.1\r\n")
                && alive.contains("NTS: ssdp:alive")
                && alive.contains("LOCATION: http://10.0.0.5")
        );
        assert!(notify(&config, "a", "b", false).contains("NTS: ssdp:byebye"));
        let answer = search_response(&config, "ssdp:all", "uuid:1234");
        assert!(
            answer.starts_with("HTTP/1.1 200 OK\r\n")
                && answer.contains("\r\nEXT:\r\n")
                && answer.contains("ST: ssdp:all")
        );
    }

    /// M-SEARCH parsing: MAN required, MX capped, other methods ignored.
    #[test]
    fn searches() {
        let search = parse_search(b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 9\r\nST: ssdp:all\r\n\r\n").unwrap();
        assert_eq!((search.st.as_str(), search.mx), ("ssdp:all", 5));
        assert!(parse_search(b"M-SEARCH * HTTP/1.1\r\nST: ssdp:all\r\n\r\n").is_none());
        assert!(
            parse_search(b"NOTIFY * HTTP/1.1\r\nMAN: \"ssdp:discover\"\r\nST: x\r\n\r\n").is_none()
        );
        let list = targets("1234");
        assert_eq!(matching(&list, "ssdp:all").len(), 5);
        assert_eq!(
            matching(&list, "urn:schemas-upnp-org:device:MediaServer:1").len(),
            1
        );
        assert_eq!(
            matching(&list, "urn:schemas-upnp-org:device:MediaRenderer:1").len(),
            0
        );
    }
}
