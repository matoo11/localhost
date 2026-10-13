//! Cookies and the session store.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const COOKIE_NAME: &str = "SESSIONID";
pub const SESSION_IDLE: Duration = Duration::from_secs(30 * 60);

/// `a=1; b=2` -> [("a", "1"), ("b", "2")]
pub fn parse_cookies(header: &str) -> Vec<(String, String)> {
    header
        .split(';')
        .filter_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            let name = name.trim();
            (!name.is_empty()).then(|| (name.to_string(), value.trim().to_string()))
        })
        .collect()
}

pub fn set_cookie(id: &str) -> String {
    format!("{COOKIE_NAME}={id}; Path=/; HttpOnly; SameSite=Lax")
}

pub struct Session {
    pub visits: u64,
    last_seen: Instant,
}

#[derive(Default)]
pub struct SessionStore {
    sessions: HashMap<String, Session>,
}

impl SessionStore {
    /// Finds the session named in the `Cookie` header, or starts a new one.
    /// Returns its id and whether it is new (then the caller sends `Set-Cookie`).
    pub fn touch(&mut self, cookie_header: Option<&str>) -> (String, bool) {
        let now = Instant::now();
        self.sessions
            .retain(|_, session| now.duration_since(session.last_seen) < SESSION_IDLE);

        let known = cookie_header
            .map(parse_cookies)
            .unwrap_or_default()
            .into_iter()
            .find(|(name, value)| name == COOKIE_NAME && self.sessions.contains_key(value))
            .map(|(_, value)| value);
        let (id, is_new) = match known {
            Some(id) => (id, false),
            None => (new_id(), true),
        };
        let session = self.sessions.entry(id.clone()).or_insert(Session {
            visits: 0,
            last_seen: now,
        });
        session.visits += 1;
        session.last_seen = now;
        (id, is_new)
    }

    pub fn get(&self, id: &str) -> Option<&Session> {
        self.sessions.get(id)
    }
}

/// 32 hex characters from /dev/urandom.
fn new_id() -> String {
    let mut bytes = [0u8; 16];
    let random = File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    if random.is_err() {
        // Very unlikely; still never panic.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        bytes = nanos.to_le_bytes();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cookies() {
        assert_eq!(
            parse_cookies("a=1; SESSIONID=abc ;bad; =x"),
            vec![("a".into(), "1".into()), ("SESSIONID".into(), "abc".into())]
        );
    }

    #[test]
    fn same_cookie_same_session() {
        let mut store = SessionStore::default();
        let (id, is_new) = store.touch(None);
        assert!(is_new);
        assert_eq!(id.len(), 32);

        let cookie = format!("theme=dark; {COOKIE_NAME}={id}");
        assert_eq!(store.touch(Some(&cookie)), (id.clone(), false));
        assert_eq!(store.get(&id).map(|s| s.visits), Some(2));

        let (other, is_new) = store.touch(Some("SESSIONID=made-up"));
        assert!(is_new);
        assert_ne!(other, id);
    }
}
