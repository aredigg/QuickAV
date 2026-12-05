//! The responder: announces one service and answers queries about it.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::message::{
    Name, Query, Record, RecordData, TYPE_A, TYPE_ANY, TYPE_PTR, TYPE_SRV, TYPE_TXT,
    build_response, parse_query,
};

/// The mDNS multicast group.
pub const MDNS_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
/// The mDNS port.
pub const MDNS_PORT: u16 = 5353;
/// The QuickShow service type.
pub const SERVICE_TYPE: &str = "_quickshow._tcp.local";
/// The DNS-SD service enumeration name.
const SERVICES_NAME: &str = "_services._dns-sd._udp.local";
/// TTL of records naming a host (RFC 6762 §10: 120 s).
const HOST_TTL: u32 = 120;
/// TTL of other records (RFC 6762 §10: 75 minutes).
const OTHER_TTL: u32 = 4500;
/// Largest TTL in replies to legacy unicast queries (RFC 6762 §6.7).
const LEGACY_TTL: u32 = 10;

/// What to announce.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ServiceInfo {
    /// The instance name users see, e.g. "Living Room" (any UTF-8, up to 63 bytes).
    pub instance: String,
    /// The host label, e.g. "quickshow-1a2b3c4d" (announced as `<label>.local`).
    pub host: String,
    /// The service port.
    pub port: u16,
    /// The IPv4 address of the host.
    pub address: Ipv4Addr,
    /// TXT `key=value` strings, e.g. `api=1`, `id=…`.
    pub txt: Vec<String>,
}

/// Where the responder listens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ResponderOptions {
    /// The UDP port (5353; tests use a free port).
    pub port: u16,
    /// Join the multicast group and answer there (off for tests on loopback).
    pub multicast: bool,
}

impl Default for ResponderOptions {
    /// Port 5353 with multicast.
    fn default() -> Self {
        Self {
            port: MDNS_PORT,
            multicast: true,
        }
    }
}

/// The records describing the service.
#[derive(Clone, Debug)]
struct Records {
    /// `_quickshow._tcp.local` → instance.
    service_ptr: Record,
    /// `_services._dns-sd._udp.local` → `_quickshow._tcp.local`.
    enumeration_ptr: Record,
    /// Instance → host and port.
    srv: Record,
    /// Instance metadata.
    txt: Record,
    /// Host → address.
    a: Record,
}

impl Records {
    /// Builds the records of a service.
    fn new(service: &ServiceInfo) -> Self {
        let service_type = Name::parse(SERVICE_TYPE);
        let mut instance = vec![service.instance.clone()];
        instance.extend(service_type.0.iter().cloned());
        let instance = Name(instance);
        let host = Name(vec![service.host.clone(), "local".to_owned()]);
        Self {
            service_ptr: Record {
                name: service_type.clone(),
                data: RecordData::Ptr(instance.clone()),
                ttl: OTHER_TTL,
                unique: false,
            },
            enumeration_ptr: Record {
                name: Name::parse(SERVICES_NAME),
                data: RecordData::Ptr(service_type),
                ttl: OTHER_TTL,
                unique: false,
            },
            srv: Record {
                name: instance.clone(),
                data: RecordData::Srv {
                    port: service.port,
                    target: host.clone(),
                },
                ttl: HOST_TTL,
                unique: true,
            },
            txt: Record {
                name: instance,
                data: RecordData::Txt(service.txt.clone()),
                ttl: OTHER_TTL,
                unique: true,
            },
            a: Record {
                name: host,
                data: RecordData::A(service.address),
                ttl: HOST_TTL,
                unique: true,
            },
        }
    }

    /// Every record (for announcements and goodbyes).
    fn all(&self) -> Vec<Record> {
        vec![
            self.service_ptr.clone(),
            self.srv.clone(),
            self.txt.clone(),
            self.a.clone(),
            self.enumeration_ptr.clone(),
        ]
    }

    /// Works out the answers (and helpful additional records) for a query.
    fn answer(&self, query: &Query) -> (Vec<Record>, Vec<Record>) {
        let mut answers: Vec<Record> = Vec::new();
        let push = |list: &mut Vec<Record>, record: &Record| {
            if !list.contains(record) {
                list.push(record.clone());
            }
        };
        for question in &query.questions {
            let wants = |kind: u16| question.kind == kind || question.kind == TYPE_ANY;
            if question.name.matches(&self.service_ptr.name) && wants(TYPE_PTR) {
                push(&mut answers, &self.service_ptr);
            }
            if question.name.matches(&self.enumeration_ptr.name) && wants(TYPE_PTR) {
                push(&mut answers, &self.enumeration_ptr);
            }
            if question.name.matches(&self.srv.name) {
                if wants(TYPE_SRV) {
                    push(&mut answers, &self.srv);
                }
                if wants(TYPE_TXT) {
                    push(&mut answers, &self.txt);
                }
            }
            if question.name.matches(&self.a.name) && wants(TYPE_A) {
                push(&mut answers, &self.a);
            }
        }
        let mut additional = Vec::new();
        if answers.contains(&self.service_ptr) {
            for record in [&self.srv, &self.txt, &self.a] {
                if !answers.contains(record) {
                    push(&mut additional, record);
                }
            }
        } else if answers.contains(&self.srv) && !answers.contains(&self.a) {
            push(&mut additional, &self.a);
        }
        (answers, additional)
    }
}

/// Opens the UDP socket, shared with any system responder on the same port.
fn open_socket(options: ResponderOptions, interface: Ipv4Addr) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_reuse_port(true)?;
    let bind = if options.multicast {
        Ipv4Addr::UNSPECIFIED
    } else {
        Ipv4Addr::LOCALHOST
    };
    socket.bind(&SocketAddr::from((bind, options.port)).into())?;
    if options.multicast {
        socket.join_multicast_v4(&MDNS_GROUP, &interface)?;
        socket.set_multicast_if_v4(&interface)?;
        socket.set_multicast_ttl_v4(255)?;
        socket.set_multicast_loop_v4(true)?;
    }
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}

/// A running responder.
pub struct Responder {
    /// Signals the task to send goodbyes and stop.
    shutdown: watch::Sender<bool>,
    /// The responder task.
    task: JoinHandle<()>,
    /// The bound address (for tests).
    local: SocketAddr,
}

impl Responder {
    /// Starts announcing `service` and answering queries.
    ///
    /// # Errors
    ///
    /// Fails when the socket cannot be opened or the multicast group cannot be joined.
    pub fn start(service: &ServiceInfo, options: ResponderOptions) -> io::Result<Self> {
        let socket = open_socket(options, service.address)?;
        let local = socket.local_addr()?;
        let records = Records::new(service);
        let (shutdown, receiver) = watch::channel(false);
        let task = tokio::spawn(run(socket, records, options, receiver));
        Ok(Self {
            shutdown,
            task,
            local,
        })
    }

    /// Returns the local socket address.
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.local
    }

    /// Sends goodbye announcements (TTL 0) and stops.
    pub async fn stop(self) {
        let _ = self.shutdown.send(true);
        let _ = self.task.await;
    }
}

/// The multicast destination.
fn group() -> SocketAddr {
    SocketAddr::V4(SocketAddrV4::new(MDNS_GROUP, MDNS_PORT))
}

/// The responder loop: two announcements, then answers until shutdown, then goodbyes.
async fn run(
    socket: UdpSocket,
    records: Records,
    options: ResponderOptions,
    mut shutdown: watch::Receiver<bool>,
) {
    let announcement = build_response(0, &[], &records.all(), &[]);
    if options.multicast {
        let _ = socket.send_to(&announcement, group()).await;
    }
    let mut second_announcement = Box::pin(tokio::time::sleep(Duration::from_secs(1)));
    let mut announced_twice = !options.multicast;
    let mut buffer = vec![0_u8; 9000];
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            () = &mut second_announcement, if !announced_twice => {
                announced_twice = true;
                let _ = socket.send_to(&announcement, group()).await;
            }
            received = socket.recv_from(&mut buffer) => {
                let Ok((length, source)) = received else { continue };
                let Ok(query) = parse_query(&buffer[..length]) else { continue };
                if query.is_response {
                    continue;
                }
                let (answers, additional) = records.answer(&query);
                if answers.is_empty() {
                    continue;
                }
                let legacy = source.port() != MDNS_PORT || !options.multicast;
                if legacy {
                    // Legacy unicast (RFC 6762 §6.7): echo ID and questions, short TTLs.
                    let cap = |records: Vec<Record>| -> Vec<Record> {
                        records.into_iter().map(|mut record| { record.ttl = record.ttl.min(LEGACY_TTL); record.unique = false; record }).collect()
                    };
                    let reply = build_response(query.id, &query.questions, &cap(answers), &cap(additional));
                    let _ = socket.send_to(&reply, source).await;
                } else {
                    let reply = build_response(0, &[], &answers, &additional);
                    let _ = socket.send_to(&reply, group()).await;
                }
            }
        }
    }
    if options.multicast {
        let goodbye: Vec<Record> = records
            .all()
            .into_iter()
            .map(|mut record| {
                record.ttl = 0;
                record
            })
            .collect();
        let _ = socket
            .send_to(&build_response(0, &[], &goodbye, &[]), group())
            .await;
    }
}

/// Unit tests for the answer rules.
#[cfg(test)]
mod tests {
    use super::{Records, ServiceInfo};
    use crate::message::{Name, Query, Question, RecordData, TYPE_A, TYPE_ANY, TYPE_PTR, TYPE_SRV};
    use std::net::Ipv4Addr;

    /// A test service.
    fn service() -> ServiceInfo {
        ServiceInfo {
            instance: "Living Room".into(),
            host: "quickshow-1a2b".into(),
            port: 9393,
            address: Ipv4Addr::new(192, 168, 1, 20),
            txt: vec!["api=1".into()],
        }
    }

    /// A query with one question.
    fn query(name: &str, kind: u16) -> Query {
        let name = match name.strip_prefix("Living Room.") {
            Some(rest) => {
                let mut labels = vec!["Living Room".to_owned()];
                labels.extend(Name::parse(rest).0);
                Name(labels)
            }
            None => Name::parse(name),
        };
        Query {
            id: 0,
            is_response: false,
            questions: vec![Question {
                name,
                kind,
                unicast: false,
            }],
        }
    }

    /// Browsing returns the instance pointer with SRV, TXT and A as additional records.
    #[test]
    fn browse() {
        let records = Records::new(&service());
        let (answers, additional) = records.answer(&query("_quickshow._tcp.local", TYPE_PTR));
        assert_eq!(answers.len(), 1);
        assert!(matches!(&answers[0].data, RecordData::Ptr(name) if name.0[0] == "Living Room"));
        assert_eq!(additional.len(), 3);
    }

    /// Resolving the instance returns SRV with the port, plus the address.
    #[test]
    fn resolve() {
        let records = Records::new(&service());
        let (answers, additional) =
            records.answer(&query("Living Room._quickshow._tcp.local", TYPE_SRV));
        assert!(matches!(
            answers[0].data,
            RecordData::Srv { port: 9393, .. }
        ));
        assert!(
            matches!(additional[0].data, RecordData::A(address) if address == Ipv4Addr::new(192, 168, 1, 20))
        );
        let (all, _) = records.answer(&query("Living Room._quickshow._tcp.local", TYPE_ANY));
        assert_eq!(all.len(), 2);
    }

    /// Host lookups, enumeration, and unrelated names.
    #[test]
    fn host_enumeration_and_others() {
        let records = Records::new(&service());
        assert_eq!(
            records
                .answer(&query("QUICKSHOW-1A2B.local", TYPE_A))
                .0
                .len(),
            1
        );
        assert_eq!(
            records
                .answer(&query("_services._dns-sd._udp.local", TYPE_PTR))
                .0
                .len(),
            1
        );
        assert_eq!(records.answer(&query("_http._tcp.local", TYPE_PTR)).0, []);
        assert_eq!(
            records.answer(&query("quickshow-1a2b.local", TYPE_PTR)).0,
            []
        );
    }
}
