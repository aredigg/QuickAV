//! The server PIN and PIN-locked folders (decisions Q-PIN-1, Q-PIN-2).

use std::fmt::Write as _;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

use crate::error::{LibraryError, Result};
use crate::index::{self, LOCKED_EXPRESSION, bytes_path, path_bytes};
use crate::library::Library;
use crate::model::{ChangeKind, ItemId};

/// Reads a setting.
fn setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()?)
}

/// Writes or removes a setting.
fn set_setting(conn: &Connection, key: &str, value: Option<&str>) -> Result<()> {
    match value {
        Some(value) => conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2",
            params![key, value],
        )?,
        None => conn.execute("DELETE FROM settings WHERE key = ?1", params![key])?,
    };
    Ok(())
}

/// Formats bytes as lowercase hex.
fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Hashes a PIN with its salt: SHA-256 over the salt text and the PIN.
fn hash_pin(salt: &str, pin: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(pin.as_bytes());
    hex(&hasher.finalize())
}

/// Validates a PIN: 4 to 8 ASCII digits.
fn valid_pin(pin: &str) -> bool {
    (4..=8).contains(&pin.len()) && pin.bytes().all(|byte| byte.is_ascii_digit())
}

/// Recomputes every item's `locked` flag and records an `updated` change for each item
/// whose flag flipped, so clients refresh. Returns the number of flipped items.
fn recompute_locks(conn: &Connection, now: i64) -> Result<usize> {
    let flipped: Vec<i64> = {
        let mut statement = conn.prepare(&format!(
            "SELECT id FROM items WHERE locked != ({LOCKED_EXPRESSION})"
        ))?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    conn.execute(
        &format!("UPDATE items SET locked = ({LOCKED_EXPRESSION})"),
        [],
    )?;
    for id in &flipped {
        index::record_change(conn, ItemId(*id), ChangeKind::Updated, now)?;
    }
    Ok(flipped.len())
}

impl Library {
    /// Returns whether a server PIN is set (locks only take effect while one is).
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn has_pin(&self) -> Result<bool> {
        Ok(setting(&*self.conn()?, "pin_hash")?.is_some())
    }

    /// Sets (or, with `None`, removes) the server PIN. Removing it unlocks everything.
    ///
    /// # Errors
    ///
    /// [`LibraryError::InvalidPin`] unless the PIN is 4 to 8 digits; I/O errors when no
    /// random salt can be generated; database errors.
    pub fn set_pin(&self, pin: Option<&str>) -> Result<()> {
        let now = self.clock.now();
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        if let Some(pin) = pin {
            if !valid_pin(pin) {
                return Err(LibraryError::InvalidPin);
            }
            let mut salt = [0_u8; 16];
            File::open("/dev/urandom")?.read_exact(&mut salt)?;
            let salt = hex(&salt);
            set_setting(&tx, "pin_salt", Some(&salt))?;
            set_setting(&tx, "pin_hash", Some(&hash_pin(&salt, pin)))?;
        } else {
            set_setting(&tx, "pin_salt", None)?;
            set_setting(&tx, "pin_hash", None)?;
        }
        recompute_locks(&tx, now)?;
        tx.commit()?;
        Ok(())
    }

    /// Checks a PIN against the server PIN; `false` when none is set.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn verify_pin(&self, pin: &str) -> Result<bool> {
        let conn = self.conn()?;
        let (Some(salt), Some(hash)) = (setting(&conn, "pin_salt")?, setting(&conn, "pin_hash")?)
        else {
            return Ok(false);
        };
        Ok(valid_pin(pin) && hash_pin(&salt, pin) == hash)
    }

    /// Lists the locked folders.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn locks(&self) -> Result<Vec<PathBuf>> {
        let conn = self.conn()?;
        let mut statement = conn.prepare("SELECT path FROM locks ORDER BY path")?;
        let rows = statement.query_map([], |row| row.get::<_, Vec<u8>>(0))?;
        Ok(rows
            .map(|row| row.map(|bytes| bytes_path(&bytes)))
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Canonicalizes a folder and checks that it lies inside the media roots.
    fn lock_path(&self, folder: &Path) -> Result<PathBuf> {
        let canonical = self.fs.canonicalize(folder)?;
        let roots: Vec<PathBuf> = self
            .roots
            .iter()
            .filter_map(|root| self.fs.canonicalize(root).ok())
            .collect();
        if roots.iter().any(|root| canonical.starts_with(root)) {
            Ok(canonical)
        } else {
            Err(LibraryError::OutsideRoots(folder.to_path_buf()))
        }
    }

    /// Locks a folder (everything at or below it, including future files). Returns
    /// whether it was not locked before.
    ///
    /// # Errors
    ///
    /// [`LibraryError::Io`] when the folder does not exist, [`LibraryError::OutsideRoots`]
    /// when it is not inside the media roots, or database errors.
    pub fn add_lock(&self, folder: &Path) -> Result<bool> {
        let path = self.lock_path(folder)?;
        let now = self.clock.now();
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let added = tx.execute(
            "INSERT INTO locks (path, created_at) VALUES (?1, ?2) ON CONFLICT (path) DO NOTHING",
            params![path_bytes(&path), now],
        )? > 0;
        recompute_locks(&tx, now)?;
        tx.commit()?;
        Ok(added)
    }

    /// Unlocks a folder; returns whether it was locked. The folder need not exist any more.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn remove_lock(&self, folder: &Path) -> Result<bool> {
        let path = self
            .fs
            .canonicalize(folder)
            .unwrap_or_else(|_| folder.to_path_buf());
        let now = self.clock.now();
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let removed = tx.execute(
            "DELETE FROM locks WHERE path = ?1",
            params![path_bytes(&path)],
        )? > 0;
        recompute_locks(&tx, now)?;
        tx.commit()?;
        Ok(removed)
    }

    /// Returns whether items tagged explicit are locked.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn lock_explicit(&self) -> Result<bool> {
        Ok(setting(&*self.conn()?, "lock_explicit")?.as_deref() == Some("1"))
    }

    /// Locks or unlocks every item tagged explicit.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn set_lock_explicit(&self, locked: bool) -> Result<()> {
        let now = self.clock.now();
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        set_setting(&tx, "lock_explicit", Some(if locked { "1" } else { "0" }))?;
        recompute_locks(&tx, now)?;
        tx.commit()?;
        Ok(())
    }
}

/// Unit tests for PIN validation and hashing.
#[cfg(test)]
mod tests {
    use super::{hash_pin, valid_pin};

    /// Only 4 to 8 digits are PINs; hashes depend on the salt.
    #[test]
    fn pins() {
        for pin in ["1234", "12345678"] {
            assert!(valid_pin(pin), "{pin}");
        }
        for pin in ["123", "123456789", "12a4", "", " 1234"] {
            assert!(!valid_pin(pin), "{pin:?}");
        }
        assert_ne!(hash_pin("a", "1234"), hash_pin("b", "1234"));
        assert_eq!(hash_pin("a", "1234").len(), 64);
    }
}
