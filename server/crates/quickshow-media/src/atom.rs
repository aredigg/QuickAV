//! ISO-BMFF box ("atom") headers and child iteration over in-memory data.

use quickshow_core::FourCc;

use crate::bytes::ByteReader;
use crate::error::{ProbeError, Result};

/// The decoded header of a box.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct BoxHeader {
    /// The box type.
    pub(crate) kind: FourCc,
    /// Length of the header itself: 8, 16 with a 64-bit size, plus 16 for a `uuid` type.
    pub(crate) header_len: u64,
    /// Total box size including the header, or `None` when the box extends to the end of
    /// its container (size field 0).
    pub(crate) size: Option<u64>,
}

impl BoxHeader {
    /// The largest header that can occur: 64-bit size plus a `uuid` user type.
    pub(crate) const MAX_LEN: usize = 32;

    /// Decodes a header from the start of `data`, which must hold at least the header.
    ///
    /// # Errors
    ///
    /// [`ProbeError::Truncated`] when `data` is shorter than the header, and
    /// [`ProbeError::Malformed`] when the declared size is smaller than the header.
    pub(crate) fn parse(data: &[u8]) -> Result<Self> {
        let mut reader = ByteReader::new(data, "box header");
        let size32 = reader.u32()?;
        let kind = reader.fourcc()?;
        let (size, mut header_len) = match size32 {
            0 => (None, 8),
            1 => (Some(reader.u64()?), 16),
            other => (Some(u64::from(other)), 8),
        };
        if kind == FourCc::new(*b"uuid") {
            reader.skip(16)?;
            header_len += 16;
        }
        if size.is_some_and(|size| size < header_len) {
            return Err(ProbeError::Malformed("box header"));
        }
        Ok(Self {
            kind,
            header_len,
            size,
        })
    }
}

/// A box whose body is held in memory, with the absolute file offset of that body.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Atom<'a> {
    /// The box type.
    pub(crate) kind: FourCc,
    /// The box body (everything after the header).
    pub(crate) body: &'a [u8],
    /// Absolute offset of the body's first byte in the file, so locations of embedded data
    /// (cover art, chapter samples) can be reported.
    pub(crate) offset: u64,
}

impl<'a> Atom<'a> {
    /// Returns a reader over the body; `context` names the box for errors.
    pub(crate) const fn reader(&self, context: &'static str) -> ByteReader<'a> {
        ByteReader::new(self.body, context)
    }

    /// Iterates over the child boxes that make up the whole body.
    pub(crate) fn children(&self) -> Atoms<'a> {
        Atoms::new(self.body, self.offset)
    }

    /// Iterates over the child boxes that follow `skip` bytes of the body's own fields
    /// (e.g. the 78 bytes of a visual sample entry). Empty when the body is shorter.
    pub(crate) fn children_after(&self, skip: usize) -> Atoms<'a> {
        let skip = skip.min(self.body.len());
        Atoms::new(&self.body[skip..], self.offset + skip as u64)
    }

    /// Returns the first well-formed child of the given type.
    pub(crate) fn child(&self, kind: [u8; 4]) -> Option<Self> {
        find(self.children(), kind)
    }
}

/// Returns the first well-formed box of the given type from an iterator, stopping at the
/// first malformed box (anything after it cannot be located reliably).
pub(crate) fn find(atoms: Atoms<'_>, kind: [u8; 4]) -> Option<Atom<'_>> {
    atoms.map_while(Result::ok).find(|atom| atom.kind.0 == kind)
}

/// Iterator over consecutive boxes in a byte slice.
///
/// Yields an error once and then stops when a box is malformed or overruns the slice.
/// Fewer than 8 trailing bytes are treated as padding (some muxers end `udta` with four zero
/// bytes) and end the iteration quietly.
#[derive(Clone, Debug)]
pub(crate) struct Atoms<'a> {
    /// The bytes holding the boxes.
    data: &'a [u8],
    /// Position of the next box header within `data`.
    pos: usize,
    /// Absolute file offset of `data[0]`.
    base: u64,
    /// Set after an error so the iterator ends.
    done: bool,
}

impl<'a> Atoms<'a> {
    /// Creates an iterator over the boxes in `data`, which starts at file offset `base`.
    pub(crate) const fn new(data: &'a [u8], base: u64) -> Self {
        Self {
            data,
            pos: 0,
            base,
            done: false,
        }
    }

    /// Decodes the box at the current position and advances past it.
    fn next_atom(&mut self) -> Result<Atom<'a>> {
        let rest = &self.data[self.pos..];
        let header = BoxHeader::parse(rest)?;
        let size = match header.size {
            None => rest.len() as u64,
            Some(size) => size,
        };
        let size = usize::try_from(size).map_err(|_| ProbeError::Truncated("box"))?;
        if size > rest.len() {
            return Err(ProbeError::Truncated("box"));
        }
        // header_len is at most 32 and was checked against size.
        let header_len = usize::try_from(header.header_len).unwrap_or(size);
        let atom = Atom {
            kind: header.kind,
            body: &rest[header_len..size],
            offset: self.base + (self.pos + header_len) as u64,
        };
        self.pos += size;
        Ok(atom)
    }
}

impl<'a> Iterator for Atoms<'a> {
    type Item = Result<Atom<'a>>;

    /// Returns the next box, an error for a malformed one, or `None` at the end.
    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.data.len() - self.pos < 8 {
            return None;
        }
        let item = self.next_atom();
        self.done = item.is_err();
        Some(item)
    }
}

/// Unit tests for box headers and iteration.
#[cfg(test)]
mod tests {
    use super::{Atom, Atoms, BoxHeader};
    use crate::testutil::{bx, cat};
    use quickshow_core::FourCc;

    /// 32-bit, 64-bit, to-the-end and `uuid` headers decode to the right lengths.
    #[test]
    fn header_forms() {
        let plain = BoxHeader::parse(&[0, 0, 0, 16, b'f', b'r', b'e', b'e']).unwrap();
        assert_eq!((plain.header_len, plain.size), (8, Some(16)));

        let mut large = vec![0, 0, 0, 1, b'm', b'd', b'a', b't'];
        large.extend_from_slice(&(1_u64 << 33).to_be_bytes());
        let large = BoxHeader::parse(&large).unwrap();
        assert_eq!((large.header_len, large.size), (16, Some(1 << 33)));

        let open = BoxHeader::parse(&[0, 0, 0, 0, b'm', b'd', b'a', b't']).unwrap();
        assert_eq!(open.size, None);

        let mut uuid = vec![0, 0, 0, 40, b'u', b'u', b'i', b'd'];
        uuid.extend_from_slice(&[7; 16]);
        assert_eq!(BoxHeader::parse(&uuid).unwrap().header_len, 24);

        assert!(BoxHeader::parse(&[0, 0, 0, 4, b'b', b'a', b'd', b'!']).is_err());
        assert!(BoxHeader::parse(&[0, 0, 0]).is_err());
    }

    /// Children are found with correct bodies and absolute offsets.
    #[test]
    fn children_and_offsets() {
        let data = cat(&[bx(*b"free", b"ab"), bx(*b"moov", &bx(*b"mvhd", b"xyz"))]);
        let parent = Atom {
            kind: FourCc::new(*b"root"),
            body: &data,
            offset: 100,
        };
        let kinds: Vec<_> = parent.children().map(|atom| atom.unwrap().kind).collect();
        assert_eq!(kinds, [FourCc::new(*b"free"), FourCc::new(*b"moov")]);

        let moov = parent.child(*b"moov").unwrap();
        assert_eq!(moov.offset, 100 + 10 + 8);
        let mvhd = moov.child(*b"mvhd").unwrap();
        assert_eq!(mvhd.body, b"xyz");
        assert_eq!(mvhd.offset, 100 + 10 + 8 + 8);
    }

    /// A box overrunning its parent yields one error, then the iteration stops.
    #[test]
    fn overrun_stops_iteration() {
        let mut data = bx(*b"free", b"");
        data.extend_from_slice(&[0, 0, 0, 99, b'b', b'a', b'd', b'!']);
        let mut atoms = Atoms::new(&data, 0);
        assert!(atoms.next().unwrap().is_ok());
        assert!(atoms.next().unwrap().is_err());
        assert!(atoms.next().is_none());
    }

    /// Short trailing padding ends the iteration without an error.
    #[test]
    fn trailing_padding_is_ignored() {
        let mut data = bx(*b"name", b"x");
        data.extend_from_slice(&[0, 0, 0, 0]);
        let results: Vec<_> = Atoms::new(&data, 0).collect();
        assert_eq!(results.len(), 1);
        assert!(results[0].is_ok());
    }
}
