//! Connections for reading, next to the one connection that writes.
//!
//! The index is in WAL mode: any number of connections read the last committed state while
//! one writes. Reads therefore never wait for a scan, an import or a saved position, and a
//! read that takes long keeps nobody else waiting.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;

use crate::error::Result;
use crate::index;

/// The most connections reading at once; further reads wait for one. Each has its own page
/// cache (2 MB by default), so this also bounds the memory.
const MAX_READERS: usize = 16;

/// The reading connections of an index file, opened when needed and kept.
pub(crate) struct Readers {
    /// The index file.
    path: PathBuf,
    /// The connections.
    state: Mutex<State>,
    /// Told when a connection comes back.
    returned: Condvar,
}

/// The connections of [`Readers`].
#[derive(Default)]
struct State {
    /// Connections nobody uses.
    idle: Vec<Connection>,
    /// The number of connections in use.
    busy: usize,
}

impl Readers {
    /// Readers of the index file at `path`, which exists; opens nothing yet.
    pub(crate) fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            state: Mutex::default(),
            returned: Condvar::new(),
        }
    }

    /// Takes a connection, waiting when [`MAX_READERS`] are in use.
    ///
    /// # Errors
    ///
    /// Fails when a new connection cannot be opened.
    pub(crate) fn get(&self) -> Result<Reader<'_>> {
        let mut state = self
            .returned
            .wait_while(self.state(), |state| state.busy >= MAX_READERS)
            .unwrap_or_else(PoisonError::into_inner);
        state.busy += 1;
        let idle = state.idle.pop();
        drop(state);
        let conn = match idle {
            Some(conn) => conn,
            None => index::open_reader(&self.path).inspect_err(|_| self.put_back(None))?,
        };
        Ok(Reader::Pooled {
            readers: self,
            conn: Some(conn),
        })
    }

    /// Ends a use; keeps the connection for the next one.
    fn put_back(&self, conn: Option<Connection>) {
        let mut state = self.state();
        state.busy -= 1;
        state.idle.extend(conn);
        drop(state);
        self.returned.notify_one();
    }

    /// Locks the state (never held while the database is used).
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A connection to read with; goes back when dropped.
pub(crate) enum Reader<'a> {
    /// One of the reading connections.
    Pooled {
        /// Where it goes back to.
        readers: &'a Readers,
        /// The connection; `None` only while it goes back.
        conn: Option<Connection>,
    },
    /// The writing connection (an index in memory has only that one).
    Writer(MutexGuard<'a, Connection>),
}

impl Deref for Reader<'_> {
    type Target = Connection;

    /// The connection.
    fn deref(&self) -> &Connection {
        match self {
            Self::Pooled { conn, .. } => conn.as_ref().unwrap_or_else(|| unreachable!()),
            Self::Writer(conn) => conn,
        }
    }
}

impl Drop for Reader<'_> {
    /// Gives a pooled connection back.
    fn drop(&mut self) {
        if let Self::Pooled { readers, conn } = self {
            readers.put_back(conn.take());
        }
    }
}
