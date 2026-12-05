//! A bounds-checked, zero-copy cursor over big-endian box data.

use quickshow_core::FourCc;

use crate::error::{ProbeError, Result};

/// Reads big-endian fields from a byte slice, never past its end.
///
/// Every read returns [`ProbeError::Truncated`] instead of panicking when the data runs out,
/// which is what makes the parser safe on untrusted files. Sub-slices borrow from the
/// original buffer, so nothing is copied.
#[derive(Clone, Debug)]
pub(crate) struct ByteReader<'a> {
    /// The bytes being read.
    data: &'a [u8],
    /// The read position within `data`.
    pos: usize,
    /// What is being read, for error messages.
    context: &'static str,
}

impl<'a> ByteReader<'a> {
    /// Creates a reader at the start of `data`; `context` names the box for errors.
    pub(crate) const fn new(data: &'a [u8], context: &'static str) -> Self {
        Self {
            data,
            pos: 0,
            context,
        }
    }

    /// Returns the number of unread bytes.
    pub(crate) const fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    /// Returns the current read position from the start of the data.
    pub(crate) const fn position(&self) -> usize {
        self.pos
    }

    /// Returns the next `n` bytes and advances past them.
    pub(crate) fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or(ProbeError::Truncated(self.context))?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or(ProbeError::Truncated(self.context))?;
        self.pos = end;
        Ok(slice)
    }

    /// Returns all unread bytes and moves to the end.
    pub(crate) fn rest(&mut self) -> &'a [u8] {
        let slice = &self.data[self.pos..];
        self.pos = self.data.len();
        slice
    }

    /// Skips `n` bytes.
    pub(crate) fn skip(&mut self, n: usize) -> Result<()> {
        self.bytes(n).map(|_| ())
    }

    /// Reads exactly `N` bytes as an array.
    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let slice = self.bytes(N)?;
        // `bytes` returned exactly N bytes, so the conversion cannot fail.
        slice
            .try_into()
            .map_err(|_| ProbeError::Truncated(self.context))
    }

    /// Reads one byte.
    pub(crate) fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    /// Reads a big-endian `u16`.
    pub(crate) fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    /// Reads a big-endian 24-bit unsigned integer.
    pub(crate) fn u24(&mut self) -> Result<u32> {
        let [a, b, c] = self.array()?;
        Ok(u32::from_be_bytes([0, a, b, c]))
    }

    /// Reads a big-endian `u32`.
    pub(crate) fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    /// Reads a big-endian `u64`.
    pub(crate) fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.array()?))
    }

    /// Reads a four-character code.
    pub(crate) fn fourcc(&mut self) -> Result<FourCc> {
        Ok(FourCc::new(self.array()?))
    }

    /// Reads the version byte and 24-bit flags that start every ISO "full box".
    pub(crate) fn full_box_header(&mut self) -> Result<(u8, u32)> {
        let version = self.u8()?;
        let flags = self.u24()?;
        Ok((version, flags))
    }

    /// Reads a `u32` when `version` is 0, a `u64` otherwise — the pattern used for times and
    /// durations in `mvhd`, `tkhd`, `mdhd` and `mehd`.
    pub(crate) fn versioned_u64(&mut self, version: u8) -> Result<u64> {
        if version == 0 {
            self.u32().map(u64::from)
        } else {
            self.u64()
        }
    }

    /// Reads a NUL-terminated UTF-8 string (lossily decoded), or the rest of the data when
    /// there is no terminator.
    pub(crate) fn c_string(&mut self) -> String {
        let rest = &self.data[self.pos..];
        let length = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        let text = String::from_utf8_lossy(&rest[..length]).into_owned();
        self.pos += (length + 1).min(rest.len());
        text
    }
}

/// Reads bit fields most-significant bit first, for the packed configuration records.
#[derive(Clone, Debug)]
pub(crate) struct BitReader<'a> {
    /// The bytes being read.
    data: &'a [u8],
    /// The read position in bits from the start of `data`.
    bit: usize,
    /// What is being read, for error messages.
    context: &'static str,
}

impl<'a> BitReader<'a> {
    /// Creates a reader at the first bit of `data`; `context` names the box for errors.
    pub(crate) const fn new(data: &'a [u8], context: &'static str) -> Self {
        Self {
            data,
            bit: 0,
            context,
        }
    }

    /// Reads `count` bits (at most 32) as an unsigned integer.
    pub(crate) fn bits(&mut self, count: u8) -> Result<u32> {
        debug_assert!(count <= 32, "at most 32 bits per read");
        let mut value = 0_u32;
        for _ in 0..count {
            let byte = self
                .data
                .get(self.bit / 8)
                .ok_or(ProbeError::Truncated(self.context))?;
            let bit = (byte >> (7 - self.bit % 8)) & 1;
            value = (value << 1) | u32::from(bit);
            self.bit += 1;
        }
        Ok(value)
    }

    /// Reads up to 8 bits as a byte.
    pub(crate) fn bits_u8(&mut self, count: u8) -> Result<u8> {
        debug_assert!(count <= 8, "at most 8 bits for a byte");
        // At most 8 bits were read, so the value fits.
        u8::try_from(self.bits(count)?).map_err(|_| ProbeError::Malformed(self.context))
    }

    /// Reads one bit as a boolean.
    pub(crate) fn flag(&mut self) -> Result<bool> {
        Ok(self.bits(1)? == 1)
    }

    /// Returns the number of unread bits.
    pub(crate) const fn remaining_bits(&self) -> usize {
        self.data.len() * 8 - self.bit
    }

    /// Skips `count` bits.
    pub(crate) fn skip(&mut self, count: usize) -> Result<()> {
        let end = self
            .bit
            .checked_add(count)
            .ok_or(ProbeError::Truncated(self.context))?;
        if end > self.data.len() * 8 {
            return Err(ProbeError::Truncated(self.context));
        }
        self.bit = end;
        Ok(())
    }
}

/// Unit tests for the byte and bit readers.
#[cfg(test)]
mod tests {
    use super::{BitReader, ByteReader};

    /// Fields read big-endian, and running out is an error rather than a panic.
    #[test]
    fn byte_reader_reads_and_stops_at_end() {
        let data = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, b'a', b'b', 0, b'c',
        ];
        let mut reader = ByteReader::new(&data, "test");
        assert_eq!(reader.u16().unwrap(), 0x0001);
        assert_eq!(reader.u24().unwrap(), 0x02_0304);
        assert_eq!(reader.u8().unwrap(), 0x05);
        assert_eq!(reader.u16().unwrap(), 0x0607);
        assert_eq!(reader.c_string(), "ab");
        assert_eq!(reader.remaining(), 1);
        assert!(reader.u16().is_err());
        assert_eq!(reader.rest(), b"c");
        assert!(reader.u8().is_err());
    }

    /// Version 0 reads 32 bits, any other version 64.
    #[test]
    fn versioned_reads() {
        let data = [0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 7];
        let mut reader = ByteReader::new(&data, "test");
        assert_eq!(reader.versioned_u64(0).unwrap(), 5);
        assert_eq!(reader.versioned_u64(1).unwrap(), 7);
    }

    /// A string without terminator takes the rest of the data.
    #[test]
    fn unterminated_string() {
        let mut reader = ByteReader::new(b"name", "test");
        assert_eq!(reader.c_string(), "name");
        assert_eq!(reader.remaining(), 0);
    }

    /// Bits are read most significant first, across byte boundaries.
    #[test]
    fn bit_reader_msb_first() {
        let data = [0b1010_0001, 0b1100_0000];
        let mut reader = BitReader::new(&data, "test");
        assert!(reader.flag().unwrap());
        assert_eq!(reader.bits(3).unwrap(), 0b010);
        reader.skip(3).unwrap();
        assert_eq!(reader.bits_u8(3).unwrap(), 0b111);
        assert!(reader.skip(7).is_err());
        assert!(reader.bits(7).is_err());
    }
}
