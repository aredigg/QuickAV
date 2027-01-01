//! Capability sessions (decision Q-CAP-3): registered by clients on every start, kept in
//! memory only.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use quickav_core::ClientCapabilities;

/// Who registered a session (for display and diagnostics only).
#[derive(Clone, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    /// Device or app name, e.g. "Living Room Apple TV".
    #[serde(default)]
    pub name: String,
    /// Platform, e.g. "tvOS 27.1".
    #[serde(default)]
    pub platform: String,
    /// App version.
    #[serde(default)]
    pub app_version: String,
    /// The app's own random ID, the same each time, so that what is learnt about playing on
    /// this device is found again.
    #[serde(default)]
    pub device: String,
    /// The kind of network it is on.
    #[serde(default)]
    pub network: Network,
}

/// The kinds of network a client can be on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    /// A cable.
    Wired,
    /// Wi-Fi.
    Wifi,
    /// A mobile network.
    Mobile,
    /// Something else, or not known.
    #[default]
    #[serde(other)]
    Other,
}

/// The longest device ID accepted, in bytes.
const MAX_DEVICE: usize = 64;

impl ClientInfo {
    /// What playback reports of this client are kept under; `None` when it gave no ID.
    #[must_use]
    pub fn place(&self) -> Option<quickav_library::Place<'_>> {
        (!self.device.is_empty() && self.device.len() <= MAX_DEVICE).then_some(
            quickav_library::Place {
                device: &self.device,
                network: match self.network {
                    Network::Wired => "wired",
                    Network::Wifi => "wifi",
                    Network::Mobile => "mobile",
                    Network::Other => "other",
                },
            },
        )
    }
}

/// One registered client.
#[derive(Clone, Debug)]
pub struct Session {
    /// Who registered it.
    pub client: ClientInfo,
    /// What it can play.
    pub capabilities: ClientCapabilities,
    /// Last use, for idle expiry.
    last_used: Instant,
}

/// In-memory session store. Sessions expire after a period without requests; after a
/// server restart all are gone and clients re-register (an unknown session answers 404).
#[derive(Debug)]
pub struct SessionStore {
    /// Sessions by token.
    sessions: Mutex<HashMap<String, Session>>,
    /// Idle time after which a session is forgotten.
    idle_expiry: Duration,
    /// Most sessions kept; the least recently used is dropped beyond this (threat R6).
    max_sessions: usize,
}

/// Creates a random 128-bit token as 32 hex digits, from the OS random source.
///
/// # Errors
///
/// Fails when `/dev/urandom` cannot be read.
pub fn random_token() -> io::Result<String> {
    let mut bytes = [0_u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes
        .iter()
        .fold(String::with_capacity(32), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        }))
}

impl SessionStore {
    /// Creates a store with the given idle expiry and capacity.
    #[must_use]
    pub fn new(idle_expiry: Duration, max_sessions: usize) -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            idle_expiry,
            max_sessions: max_sessions.max(1),
        }
    }

    /// Locks the table; a poisoned lock is recovered because the data stays valid.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Session>> {
        self.sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Registers a client and returns its token.
    ///
    /// # Errors
    ///
    /// Fails when no random token can be generated.
    pub fn register(
        &self,
        client: ClientInfo,
        capabilities: ClientCapabilities,
    ) -> io::Result<String> {
        let token = random_token()?;
        let now = Instant::now();
        let mut sessions = self.lock();
        sessions.retain(|_, session| now.duration_since(session.last_used) < self.idle_expiry);
        while sessions.len() >= self.max_sessions {
            let oldest = sessions
                .iter()
                .min_by_key(|(_, session)| session.last_used)
                .map(|(token, _)| token.clone());
            match oldest {
                Some(oldest) => sessions.remove(&oldest),
                None => break,
            };
        }
        sessions.insert(
            token.clone(),
            Session {
                client,
                capabilities,
                last_used: now,
            },
        );
        Ok(token)
    }

    /// Returns a session and marks it used, or `None` when unknown or expired.
    #[must_use]
    pub fn get(&self, token: &str) -> Option<Session> {
        let now = Instant::now();
        let mut sessions = self.lock();
        let session = sessions.get_mut(token)?;
        if now.duration_since(session.last_used) >= self.idle_expiry {
            sessions.remove(token);
            return None;
        }
        session.last_used = now;
        Some(session.clone())
    }

    /// Ends a session; returns whether it existed.
    pub fn remove(&self, token: &str) -> bool {
        self.lock().remove(token).is_some()
    }

    /// Returns the number of live sessions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Returns whether there are no sessions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Unit tests for the session store.
#[cfg(test)]
mod tests {
    use super::{ClientInfo, SessionStore, random_token};
    use quickav_core::ClientCapabilities;
    use std::time::Duration;

    /// Tokens are 32 hex digits and differ.
    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (random_token().unwrap(), random_token().unwrap());
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    /// Register, look up, remove; capacity evicts the least recently used.
    #[test]
    fn lifecycle_and_capacity() {
        let store = SessionStore::new(Duration::from_secs(60), 2);
        let first = store
            .register(ClientInfo::default(), ClientCapabilities::default())
            .unwrap();
        let second = store
            .register(ClientInfo::default(), ClientCapabilities::default())
            .unwrap();
        assert!(store.get(&first).is_some()); // first is now the most recent
        let third = store
            .register(ClientInfo::default(), ClientCapabilities::default())
            .unwrap();
        assert!(store.get(&second).is_none());
        assert!(store.get(&first).is_some() && store.get(&third).is_some());
        assert!(store.remove(&third));
        assert!(!store.remove(&third));
        assert_eq!(store.len(), 1);
    }

    /// Idle sessions expire.
    #[test]
    fn idle_expiry() {
        let store = SessionStore::new(Duration::from_millis(1), 10);
        let token = store
            .register(ClientInfo::default(), ClientCapabilities::default())
            .unwrap();
        std::thread::sleep(Duration::from_millis(5));
        assert!(store.get(&token).is_none());
    }
}
