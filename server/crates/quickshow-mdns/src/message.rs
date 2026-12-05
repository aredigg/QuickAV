//! The DNS message format (RFC 1035) as far as an mDNS responder needs it: reading the
//! questions of a query (with name compression) and writing answer records.

use std::net::Ipv4Addr;

/// Record type A (IPv4 address).
pub const TYPE_A: u16 = 1;
/// Record type PTR (pointer, used for service browsing).
pub const TYPE_PTR: u16 = 12;
/// Record type TXT (service metadata).
pub const TYPE_TXT: u16 = 16;
/// Record type SRV (service location: host and port).
pub const TYPE_SRV: u16 = 33;
/// Query type ANY.
pub const TYPE_ANY: u16 = 255;
/// Class IN (internet).
pub const CLASS_IN: u16 = 1;
/// The cache-flush bit set on unique records in mDNS answers (RFC 6762 §10.2).
pub const CACHE_FLUSH: u16 = 0x8000;

/// Why a message could not be read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum MessageError {
    /// The message ends early.
    #[error("truncated DNS message")]
    Truncated,
    /// A name is malformed (bad label, pointer loop, too long).
    #[error("malformed DNS name")]
    BadName,
}

/// A domain name as lower-case labels, e.g. `["_quickshow", "_tcp", "local"]`.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Name(pub Vec<String>);

impl Name {
    /// Parses a dotted name (`_quickshow._tcp.local`).
    #[must_use]
    pub fn parse(dotted: &str) -> Self {
        Self(
            dotted
                .trim_end_matches('.')
                .split('.')
                .filter(|label| !label.is_empty())
                .map(str::to_owned)
                .collect(),
        )
    }

    /// Returns whether two names are equal, ignoring ASCII case (DNS names are
    /// case-insensitive).
    #[must_use]
    pub fn matches(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .zip(&other.0)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
    }

    /// Appends the wire form (length-prefixed labels, then a zero byte) to `out`. Labels
    /// longer than 63 bytes are cut.
    pub fn write(&self, out: &mut Vec<u8>) {
        for label in &self.0 {
            let bytes = &label.as_bytes()[..label.len().min(63)];
            // At most 63, so it fits in a byte.
            out.push(u8::try_from(bytes.len()).unwrap_or(63));
            out.extend_from_slice(bytes);
        }
        out.push(0);
    }
}

impl std::fmt::Display for Name {
    /// Writes the dotted form.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.join("."))
    }
}

/// A question of a query.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Question {
    /// The name asked about.
    pub name: Name,
    /// The record type asked for.
    pub kind: u16,
    /// Whether the asker prefers a unicast reply (the QU bit).
    pub unicast: bool,
}

/// The parts of a received message the responder uses.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Query {
    /// The message ID (echoed in replies to legacy unicast queries).
    pub id: u16,
    /// Whether this is a response (responders ignore other responses).
    pub is_response: bool,
    /// The questions.
    pub questions: Vec<Question>,
}

/// Reads a big-endian `u16` at `offset`.
fn read_u16(data: &[u8], offset: usize) -> Result<u16, MessageError> {
    let bytes = data
        .get(offset..offset + 2)
        .ok_or(MessageError::Truncated)?;
    Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
}

/// Reads a possibly compressed name starting at `offset`; returns it and the offset just
/// past it in the original position.
fn read_name(data: &[u8], mut offset: usize) -> Result<(Name, usize), MessageError> {
    let mut labels = Vec::new();
    let mut end = None;
    let mut jumps = 0;
    let mut total = 0;
    loop {
        let length = *data.get(offset).ok_or(MessageError::Truncated)?;
        match length {
            0 => {
                return Ok((Name(labels), end.unwrap_or(offset + 1)));
            }
            len if len & 0xC0 == 0xC0 => {
                let pointer = usize::from(read_u16(data, offset)? & 0x3FFF);
                end.get_or_insert(offset + 2);
                jumps += 1;
                if jumps > 32 || pointer >= data.len() {
                    return Err(MessageError::BadName);
                }
                offset = pointer;
            }
            len if len & 0xC0 == 0 => {
                let len = usize::from(len);
                let label = data
                    .get(offset + 1..offset + 1 + len)
                    .ok_or(MessageError::Truncated)?;
                total += len + 1;
                if total > 255 {
                    return Err(MessageError::BadName);
                }
                labels.push(String::from_utf8_lossy(label).into_owned());
                offset += 1 + len;
            }
            _ => return Err(MessageError::BadName),
        }
    }
}

/// Parses the header and questions of a message (answer sections are not needed).
///
/// # Errors
///
/// [`MessageError`] for truncated or malformed messages.
pub fn parse_query(data: &[u8]) -> Result<Query, MessageError> {
    let id = read_u16(data, 0)?;
    let flags = read_u16(data, 2)?;
    let count = read_u16(data, 4)?;
    let mut offset = 12;
    let mut questions = Vec::with_capacity(usize::from(count.min(64)));
    for _ in 0..count.min(64) {
        let (name, next) = read_name(data, offset)?;
        let kind = read_u16(data, next)?;
        let class = read_u16(data, next + 2)?;
        offset = next + 4;
        questions.push(Question {
            name,
            kind,
            unicast: class & 0x8000 != 0,
        });
    }
    Ok(Query {
        id,
        is_response: flags & 0x8000 != 0,
        questions,
    })
}

/// The data of a resource record.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RecordData {
    /// An IPv4 address.
    A(Ipv4Addr),
    /// A pointer to another name.
    Ptr(Name),
    /// Service location.
    Srv {
        /// The port.
        port: u16,
        /// The host name.
        target: Name,
    },
    /// Text strings (`key=value`).
    Txt(Vec<String>),
}

impl RecordData {
    /// Returns the record type.
    #[must_use]
    pub const fn kind(&self) -> u16 {
        match self {
            Self::A(_) => TYPE_A,
            Self::Ptr(_) => TYPE_PTR,
            Self::Srv { .. } => TYPE_SRV,
            Self::Txt(_) => TYPE_TXT,
        }
    }
}

/// A resource record to send.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Record {
    /// The owner name.
    pub name: Name,
    /// The data.
    pub data: RecordData,
    /// Time to live in seconds (0 announces removal).
    pub ttl: u32,
    /// Whether the record is unique to this host (sets the cache-flush bit).
    pub unique: bool,
}

impl Record {
    /// Appends the wire form of the record.
    fn write(&self, out: &mut Vec<u8>) {
        self.name.write(out);
        out.extend_from_slice(&self.data.kind().to_be_bytes());
        let class = if self.unique {
            CLASS_IN | CACHE_FLUSH
        } else {
            CLASS_IN
        };
        out.extend_from_slice(&class.to_be_bytes());
        out.extend_from_slice(&self.ttl.to_be_bytes());
        let mut rdata = Vec::new();
        match &self.data {
            RecordData::A(address) => rdata.extend_from_slice(&address.octets()),
            RecordData::Ptr(name) => name.write(&mut rdata),
            RecordData::Srv { port, target } => {
                rdata.extend_from_slice(&[0, 0, 0, 0]); // priority, weight
                rdata.extend_from_slice(&port.to_be_bytes());
                target.write(&mut rdata);
            }
            RecordData::Txt(strings) => {
                for text in strings {
                    let bytes = &text.as_bytes()[..text.len().min(255)];
                    rdata.push(u8::try_from(bytes.len()).unwrap_or(255));
                    rdata.extend_from_slice(bytes);
                }
                if strings.is_empty() {
                    rdata.push(0);
                }
            }
        }
        // Record data of a responder stays far below 64 KiB.
        out.extend_from_slice(&u16::try_from(rdata.len()).unwrap_or(u16::MAX).to_be_bytes());
        out.extend_from_slice(&rdata);
    }
}

/// Builds a response message: authoritative, with the given ID (0 for multicast), the
/// echoed questions (legacy unicast only), answers and additional records.
#[must_use]
pub fn build_response(
    id: u16,
    questions: &[Question],
    answers: &[Record],
    additional: &[Record],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(512);
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&0x8400_u16.to_be_bytes()); // QR + AA
    for count in [questions.len(), answers.len(), 0, additional.len()] {
        out.extend_from_slice(&u16::try_from(count).unwrap_or(u16::MAX).to_be_bytes());
    }
    for question in questions {
        question.name.write(&mut out);
        out.extend_from_slice(&question.kind.to_be_bytes());
        out.extend_from_slice(&CLASS_IN.to_be_bytes());
    }
    for record in answers.iter().chain(additional) {
        record.write(&mut out);
    }
    out
}

/// Builds a query for one name and type (used by tests and diagnostics).
#[must_use]
pub fn build_query(id: u16, name: &Name, kind: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    name.write(&mut out);
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&CLASS_IN.to_be_bytes());
    out
}

/// Unit tests for parsing and building messages.
#[cfg(test)]
mod tests {
    use super::{Name, Record, RecordData, TYPE_PTR, build_query, build_response, parse_query};
    use std::net::Ipv4Addr;

    /// A query round-trips, names compare case-insensitively.
    #[test]
    fn query_round_trip() {
        let name = Name::parse("_quickshow._tcp.local.");
        let query = parse_query(&build_query(7, &name, TYPE_PTR)).unwrap();
        assert_eq!(query.id, 7);
        assert!(!query.is_response);
        assert_eq!(query.questions.len(), 1);
        assert!(
            query.questions[0]
                .name
                .matches(&Name::parse("_QuickShow._TCP.local"))
        );
        assert_eq!(query.questions[0].kind, TYPE_PTR);
    }

    /// Compressed names are followed; pointer loops and truncation are errors.
    #[test]
    fn compression_and_errors() {
        // Question 1: "local", question 2: "_tcp" + pointer to "local" at offset 12.
        let mut data = vec![0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        data.extend_from_slice(&[5, b'l', b'o', b'c', b'a', b'l', 0, 0, 12, 0, 1]);
        data.extend_from_slice(&[4, b'_', b't', b'c', b'p', 0xC0, 12, 0, 12, 0x80, 1]);
        let query = parse_query(&data).unwrap();
        assert_eq!(query.questions[1].name.to_string(), "_tcp.local");
        assert!(query.questions[1].unicast);

        let mut looped = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        looped.extend_from_slice(&[0xC0, 12, 0, 1, 0, 1]);
        assert!(parse_query(&looped).is_err());
        assert!(parse_query(&[0, 1]).is_err());
    }

    /// Responses carry the authoritative flag and the records in wire form.
    #[test]
    fn response_layout() {
        let record = Record {
            name: Name::parse("host.local"),
            data: RecordData::A(Ipv4Addr::new(192, 168, 1, 2)),
            ttl: 120,
            unique: true,
        };
        let message = build_response(0, &[], &[record], &[]);
        assert_eq!(&message[2..4], &[0x84, 0x00]);
        assert_eq!(&message[6..8], &[0, 1]);
        assert!(message.ends_with(&[0x80, 0x01, 0, 0, 0, 120, 0, 4, 192, 168, 1, 2]));
    }
}
