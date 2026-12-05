//! Request guards against browser-based attacks (threat model R1, R2).

use std::net::IpAddr;

use quickshow_http::{Method, Request};

/// Decides which `Host` header values are accepted (threat R1, DNS rebinding).
///
/// A web page in a browser on the LAN can make its own host name resolve to the server's
/// address and then read responses. Such requests carry the attacker's host name, so
/// only IP literals, the machine's own names, `*.local` names and configured extra names
/// are accepted.
#[derive(Clone, Debug, Default)]
pub struct HostPolicy {
    /// Accepted host names, lower-cased (the machine's names plus configured ones).
    names: Vec<String>,
}

impl HostPolicy {
    /// Creates a policy accepting the given names in addition to IP literals and `.local`.
    #[must_use]
    pub fn new(names: impl IntoIterator<Item = String>) -> Self {
        Self {
            names: names
                .into_iter()
                .map(|name| name.trim_end_matches('.').to_ascii_lowercase())
                .collect(),
        }
    }

    /// Returns whether a `Host` header value is acceptable. A missing header is accepted
    /// (HTTP/1.0 clients and some DLNA renderers omit it; browsers always send it).
    #[must_use]
    pub fn allows(&self, host: Option<&str>) -> bool {
        let Some(host) = host else { return true };
        let host = host.trim();
        // Strip the port: "[v6]:port", "v4:port" or "name:port".
        let name = if let Some(rest) = host.strip_prefix('[') {
            rest.split(']').next().unwrap_or("")
        } else {
            match host.rsplit_once(':') {
                Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
                _ => host,
            }
        };
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        if name.is_empty() {
            return false;
        }
        name.parse::<IpAddr>().is_ok()
            || name
                .rsplit('.')
                .next()
                .is_some_and(|label| label == "local")
                && name.contains('.')
            || name == "localhost"
            || self.names.contains(&name)
    }
}

/// Returns whether a state-changing request carries a JSON body type (threat R2): a
/// cross-site form cannot send `application/json` without a CORS preflight, which this
/// server never answers positively.
#[must_use]
pub fn is_json_write(request: &Request) -> bool {
    match request.method {
        Method::Post | Method::Put | Method::Patch => request
            .headers
            .get("content-type")
            .and_then(|value| value.split(';').next())
            .is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("application/json")),
        _ => true,
    }
}

/// Unit tests for the guards.
#[cfg(test)]
mod tests {
    use super::HostPolicy;

    /// IP literals, `.local`, localhost and configured names pass; others fail.
    #[test]
    fn host_policy() {
        let policy = HostPolicy::new(["Media.Home.Arpa".to_owned(), "nas".to_owned()]);
        for allowed in [
            "192.168.1.10:9393",
            "192.168.1.10",
            "[fe80::1]:9393",
            "[::1]",
            "nas",
            "nas:9393",
            "media.home.arpa",
            "box.local",
            "Box.Local.:9393",
            "localhost:9393",
        ] {
            assert!(policy.allows(Some(allowed)), "{allowed}");
        }
        for denied in [
            "evil.example",
            "evil.example:9393",
            "media.home.arpa.evil.example",
            "",
            ":9393",
            "[]",
        ] {
            assert!(!policy.allows(Some(denied)), "{denied}");
        }
        assert!(policy.allows(None));
    }
}
