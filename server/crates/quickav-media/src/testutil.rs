//! Builders for synthetic boxes, used by the unit tests.

/// Builds a box with a 32-bit size header around `body`.
pub(crate) fn bx(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
    let size = u32::try_from(body.len() + 8).expect("test box fits in 32 bits");
    let mut out = size.to_be_bytes().to_vec();
    out.extend_from_slice(&kind);
    out.extend_from_slice(body);
    out
}

/// Builds a full box: version byte and 24-bit flags, then `body`.
pub(crate) fn full(kind: [u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut inner = vec![version];
    inner.extend_from_slice(&flags.to_be_bytes()[1..]);
    inner.extend_from_slice(body);
    bx(kind, &inner)
}

/// Concatenates byte vectors.
pub(crate) fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

/// Big-endian `u16` bytes.
pub(crate) fn be16(value: u16) -> Vec<u8> {
    value.to_be_bytes().to_vec()
}

/// Big-endian `u32` bytes.
pub(crate) fn be32(value: u32) -> Vec<u8> {
    value.to_be_bytes().to_vec()
}

/// Big-endian `u64` bytes.
pub(crate) fn be64(value: u64) -> Vec<u8> {
    value.to_be_bytes().to_vec()
}
