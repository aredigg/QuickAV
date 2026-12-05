//! PIN unlocking (decision Q-PIN-2): 24-hour unlock tokens and a limit on wrong PINs.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::session::random_token;

/// How long an unlock lasts.
pub const UNLOCK_DURATION: Duration = Duration::from_secs(24 * 3600);
/// Wrong PINs allowed per client address within [`FAILURE_WINDOW`].
const MAX_FAILURES: u32 = 5;
/// The window in which wrong PINs are counted.
const FAILURE_WINDOW: Duration = Duration::from_secs(60);
/// Most unlock tokens kept (oldest dropped beyond this).
const MAX_TOKENS: usize = 1024;

/// Issued unlock tokens and recent wrong-PIN counts. Kept in memory: a server restart asks
/// every client for the PIN again.
#[derive(Debug, Default)]
pub struct UnlockStore {
    /// Token → expiry.
    tokens: Mutex<HashMap<String, Instant>>,
    /// Client address → (wrong PINs, start of the counting window).
    failures: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

impl UnlockStore {
    /// Returns whether the client at `peer` has used up its wrong PINs for now.
    #[must_use]
    pub fn is_throttled(&self, peer: IpAddr) -> bool {
        let now = Instant::now();
        let failures = self
            .failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        failures.get(&peer).is_some_and(|&(count, since)| {
            count >= MAX_FAILURES && now.duration_since(since) < FAILURE_WINDOW
        })
    }

    /// Records a wrong PIN from `peer`.
    pub fn record_failure(&self, peer: IpAddr) {
        let now = Instant::now();
        let mut failures = self
            .failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        failures.retain(|_, (_, since)| now.duration_since(*since) < FAILURE_WINDOW);
        let entry = failures.entry(peer).or_insert((0, now));
        entry.0 += 1;
    }

    /// Issues a new unlock token valid for [`UNLOCK_DURATION`].
    ///
    /// # Errors
    ///
    /// Fails when no random token can be generated.
    pub fn issue(&self) -> io::Result<String> {
        let token = random_token()?;
        let now = Instant::now();
        let mut tokens = self
            .tokens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        tokens.retain(|_, expiry| *expiry > now);
        while tokens.len() >= MAX_TOKENS {
            let oldest = tokens
                .iter()
                .min_by_key(|(_, expiry)| **expiry)
                .map(|(token, _)| token.clone());
            match oldest {
                Some(oldest) => tokens.remove(&oldest),
                None => break,
            };
        }
        tokens.insert(token.clone(), now + UNLOCK_DURATION);
        Ok(token)
    }

    /// Returns whether a token is valid now.
    #[must_use]
    pub fn is_valid(&self, token: &str) -> bool {
        let tokens = self
            .tokens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        tokens
            .get(token)
            .is_some_and(|expiry| *expiry > Instant::now())
    }
}

/// Unit tests for tokens and throttling.
#[cfg(test)]
mod tests {
    use super::UnlockStore;
    use std::net::IpAddr;

    /// Issued tokens are valid; others are not.
    #[test]
    fn tokens() {
        let store = UnlockStore::default();
        let token = store.issue().unwrap();
        assert!(store.is_valid(&token));
        assert!(!store.is_valid("nope"));
    }

    /// Five wrong PINs throttle that address only.
    #[test]
    fn throttling() {
        let store = UnlockStore::default();
        let (a, b): (IpAddr, IpAddr) = ("10.0.0.1".parse().unwrap(), "10.0.0.2".parse().unwrap());
        for _ in 0..4 {
            store.record_failure(a);
        }
        assert!(!store.is_throttled(a));
        store.record_failure(a);
        assert!(store.is_throttled(a));
        assert!(!store.is_throttled(b));
    }
}
