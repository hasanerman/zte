use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, MutexGuard};

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::http::{HeaderMap, HeaderName, Method, header};

pub const MIN_PASSWORD: usize = 8;
const TRIES: u32 = 5;
const PAUSE: i64 = 60;
const COOKIE: &str = "panel";

#[derive(Debug, PartialEq)]
pub enum Visitor {
    Owner,
    Guest,
    Stranger,
}

#[derive(Default)]
struct State {
    tokens: HashSet<String>,
    failures: u32,
    paused_until: i64,
}

pub struct Access {
    port: u16,
    hash: Option<String>,
    state: Mutex<State>,
}

pub fn hash(password: &str) -> Result<String, String> {
    let hash = Argon2::default().hash_password(password.as_bytes());
    hash.map(|hash| hash.to_string()).map_err(|e| e.to_string())
}

fn token() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn is_home(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback(),
    }
}

impl Access {
    pub fn new(port: u16, hash: Option<String>) -> Self {
        Self {
            port,
            hash,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // keep other sites out, the browser would let them in
    pub fn visitor(&self, peer: IpAddr, headers: &HeaderMap, method: &Method) -> Visitor {
        let value = |name: HeaderName| headers.get(name).and_then(|value| value.to_str().ok());
        let Some(host) = value(header::HOST) else {
            return Visitor::Stranger;
        };
        if method != Method::GET && value(header::ORIGIN) != Some(&format!("http://{host}")) {
            return Visitor::Stranger;
        }
        let here = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ];
        if peer.is_loopback() && here.iter().any(|known| known == host) {
            return Visitor::Owner;
        }
        let by_address = host
            .parse::<SocketAddr>()
            .is_ok_and(|a| a.port() == self.port && is_home(a.ip()));
        if self.hash.is_some() && is_home(peer) && by_address {
            Visitor::Guest
        } else {
            Visitor::Stranger
        }
    }

    pub fn is_unlocked(&self, headers: &HeaderMap) -> bool {
        let cookies = headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok());
        let state = self.state();
        cookies
            .flat_map(|line| line.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .any(|(name, value)| name == COOKIE && state.tokens.contains(value))
    }

    pub fn unlock(&self, password: &str, now: i64) -> Option<String> {
        let hash = PasswordHash::new(self.hash.as_deref()?).ok()?;
        {
            let mut state = self.state();
            if now < state.paused_until {
                return None;
            }
            state.failures += 1;
            if state.failures >= TRIES {
                state.failures = 0;
                state.paused_until = now + PAUSE;
            }
        }
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .ok()?;
        let token = token().ok()?;
        let mut state = self.state();
        state.failures = 0;
        state.paused_until = 0;
        state.tokens.insert(token.clone());
        Some(format!("{COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(host: &str, origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, host.parse().unwrap());
        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, origin.parse().unwrap());
        }
        headers
    }

    fn visitor(access: &Access, peer: &str, host: &str, origin: Option<&str>, method: Method) -> Visitor {
        access.visitor(peer.parse().unwrap(), &headers(host, origin), &method)
    }

    #[test]
    fn closed_panel_only_answers_this_computer() {
        let access = Access::new(80, None);
        let get = |peer, host| visitor(&access, peer, host, None, Method::GET);
        assert_eq!(get("127.0.0.1", "127.0.0.1:80"), Visitor::Owner);
        assert_eq!(get("127.0.0.1", "evil.test:80"), Visitor::Stranger);
        assert_eq!(get("192.168.1.5", "192.168.1.2:80"), Visitor::Stranger);
        let post = |origin| visitor(&access, "127.0.0.1", "localhost:80", origin, Method::POST);
        assert_eq!(post(Some("http://localhost:80")), Visitor::Owner);
        assert_eq!(post(Some("http://evil.test")), Visitor::Stranger);
        assert_eq!(post(None), Visitor::Stranger);
    }

    #[test]
    fn open_panel_treats_the_home_network_as_guests() {
        let access = Access::new(80, Some(String::new()));
        let get = |peer, host| visitor(&access, peer, host, None, Method::GET);
        assert_eq!(get("192.168.1.5", "192.168.1.2:80"), Visitor::Guest);
        assert_eq!(get("192.168.1.5", "localhost:80"), Visitor::Stranger);
        assert_eq!(get("192.168.1.5", "evil.test:80"), Visitor::Stranger);
        assert_eq!(get("8.8.8.8", "192.168.1.2:80"), Visitor::Stranger);
    }

    #[test]
    fn guessing_is_paused_and_the_cookie_opens() {
        let access = Access::new(80, Some(hash("right-password").unwrap()));
        let cookie = access.unlock("right-password", 0).unwrap();
        let mut sent = HeaderMap::new();
        sent.insert(header::COOKIE, cookie.split(';').next().unwrap().parse().unwrap());
        assert!(access.is_unlocked(&sent));
        assert!(!access.is_unlocked(&HeaderMap::new()));
        for _ in 0..TRIES {
            assert!(access.unlock("yanlis", 10).is_none());
        }
        assert!(access.unlock("right-password", 11).is_none());
        assert!(access.unlock("right-password", 10 + PAUSE).is_some());
    }
}
