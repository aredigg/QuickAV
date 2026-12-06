//! Random-access byte sources the probe reads from.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;

/// A source of bytes that can be read at any offset without a shared cursor.
///
/// The probe only reads box headers, the `moov` box and a few small samples (chapter
/// titles), so it needs positioned reads rather than streaming. Implemented for files (via
/// `pread`, available on macOS, Linux and FreeBSD) and for in-memory buffers (tests).
pub trait ReadAt {
    /// Fills `buf` completely with the bytes starting at `offset`.
    ///
    /// # Errors
    ///
    /// Fails with [`io::ErrorKind::UnexpectedEof`] when the source ends before `buf` is full,
    /// or with the underlying I/O error.
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> io::Result<()>;

    /// Returns the total length of the source in bytes.
    ///
    /// # Errors
    ///
    /// Fails when the length cannot be determined (e.g. `fstat` fails).
    fn len(&self) -> io::Result<u64>;

    /// Returns whether the source holds no bytes.
    ///
    /// # Errors
    ///
    /// Fails when the length cannot be determined.
    fn is_empty(&self) -> io::Result<bool> {
        Ok(self.len()? == 0)
    }

    /// Reads `length` bytes starting at `offset` into a new buffer.
    ///
    /// # Errors
    ///
    /// Fails like [`read_exact_at`](Self::read_exact_at), or with
    /// [`io::ErrorKind::InvalidInput`] when `length` does not fit in memory addressing.
    fn read_vec_at(&self, offset: u64, length: u64) -> io::Result<Vec<u8>> {
        let length = usize::try_from(length).map_err(|_| io::ErrorKind::InvalidInput)?;
        let mut buf = vec![0; length];
        self.read_exact_at(&mut buf, offset)?;
        Ok(buf)
    }
}

impl ReadAt for File {
    /// Reads with positioned I/O (`pread`); the file's own cursor is not moved.
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> io::Result<()> {
        FileExt::read_exact_at(self, buf, offset)
    }

    /// Returns the file size from its metadata.
    fn len(&self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }
}

impl ReadAt for [u8] {
    /// Copies from the slice; reading past the end is an `UnexpectedEof` error.
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> io::Result<()> {
        let start = usize::try_from(offset).map_err(|_| io::ErrorKind::UnexpectedEof)?;
        let end = start
            .checked_add(buf.len())
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        let source = self.get(start..end).ok_or(io::ErrorKind::UnexpectedEof)?;
        buf.copy_from_slice(source);
        Ok(())
    }

    /// Returns the slice length.
    fn len(&self) -> io::Result<u64> {
        Ok(self.len() as u64)
    }
}

impl ReadAt for Vec<u8> {
    /// Delegates to the slice implementation.
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> io::Result<()> {
        self.as_slice().read_exact_at(buf, offset)
    }

    /// Returns the vector length.
    fn len(&self) -> io::Result<u64> {
        Ok(self.len() as u64)
    }
}

/// Unit tests for the in-memory [`ReadAt`] implementation.
#[cfg(test)]
mod tests {
    use super::ReadAt;

    /// Reads inside the buffer succeed; reads past the end fail without panicking.
    #[test]
    fn slice_reads_are_bounds_checked() {
        let data = vec![1_u8, 2, 3, 4];
        let mut buf = [0; 2];
        data.read_exact_at(&mut buf, 2).unwrap();
        assert_eq!(buf, [3, 4]);
        assert!(data.read_exact_at(&mut buf, 3).is_err());
        assert!(data.read_exact_at(&mut buf, u64::MAX).is_err());
        assert_eq!(data.read_vec_at(1, 2).unwrap(), vec![2, 3]);
        assert_eq!(ReadAt::len(&data).unwrap(), 4);
    }
}
