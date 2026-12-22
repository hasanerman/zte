use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use crate::tls;

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REPLY: u64 = 2_000_000;

pub struct Reply {
    pub status: u16,
    pub cookies: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub trait Transport {
    fn send(&mut self, method: &str, path: &str, cookie: &str, body: &str) -> Result<Reply, String>;

    fn fingerprint(&self) -> Option<&str> {
        None
    }
}

pub struct Https {
    host: Ipv4Addr,
    pinned: Option<String>,
}

impl Https {
    pub fn new(host: &str, pinned: Option<String>) -> Result<Self, String> {
        let host: Ipv4Addr = host
            .parse()
            .map_err(|_| format!("'{host}' bir IPv4 adresi değil, örnek: 192.168.1.1"))?;
        if !host.is_private() {
            return Err(format!("{host} yerel ağ adresi değil"));
        }
        Ok(Self { host, pinned })
    }
}

impl Transport for Https {
    fn fingerprint(&self) -> Option<&str> {
        self.pinned.as_deref()
    }

    fn send(&mut self, method: &str, path: &str, cookie: &str, body: &str) -> Result<Reply, String> {
        let host = self.host.to_string();
        let fail = |e: std::io::Error| format!("{host} ile konuşulamadı: {e}");
        let tcp = TcpStream::connect_timeout(&SocketAddr::from((self.host, 443)), TIMEOUT).map_err(fail)?;
        tcp.set_read_timeout(Some(TIMEOUT)).map_err(fail)?;
        tcp.set_write_timeout(Some(TIMEOUT)).map_err(fail)?;
        tcp.set_nodelay(true).map_err(fail)?;
        let (mut stream, fingerprint) = tls::connect(&host, tcp)?;
        if self.pinned.get_or_insert_with(|| fingerprint.clone()) != &fingerprint {
            return Err("modemin sertifikası değişti, eminsen --yeni-sertifika ile başlat".into());
        }

        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nReferer: https://{host}/index.html\r\n\
             X-Requested-With: XMLHttpRequest\r\nAccept: application/json\r\nConnection: close\r\n"
        );
        if !cookie.is_empty() {
            request += &format!("Cookie: {cookie}\r\n");
        }
        if method == "POST" {
            request += &format!(
                "Content-Type: application/x-www-form-urlencoded; charset=UTF-8\r\nContent-Length: {}\r\n",
                body.len()
            );
        }
        request += "\r\n";
        request += body;
        stream.write_all(request.as_bytes()).map_err(fail)?;
        stream.flush().map_err(fail)?;

        let mut raw = Vec::new();
        match stream.take(MAX_REPLY).read_to_end(&mut raw) {
            Err(e)
                if raw.is_empty() || e.kind() == ErrorKind::TimedOut || e.kind() == ErrorKind::WouldBlock =>
            {
                Err(fail(e))
            }
            _ => parse(&raw),
        }
    }
}

pub fn parse(raw: &[u8]) -> Result<Reply, String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("yanıt yarım kaldı")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut body = raw[split + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or("yanıt HTTP değil")?;

    let mut cookies = Vec::new();
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        let value = value.trim();
        if name.eq_ignore_ascii_case("set-cookie") {
            let pair = value.split(';').next().unwrap_or_default();
            if let Some((key, val)) = pair.split_once('=') {
                cookies.push((key.trim().into(), val.trim().into()));
            }
        } else if name.eq_ignore_ascii_case("content-length") {
            let length: usize = value.parse().map_err(|_| "bozuk içerik uzunluğu")?;
            if body.len() < length {
                return Err("yanıt yarım kaldı".into());
            }
            body.truncate(length);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err("parçalı yanıt desteklenmiyor".into());
        }
    }
    Ok(Reply {
        status,
        cookies,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lan_addresses_are_accepted() {
        for host in ["8.8.8.8", "example.com", "192.168.1.1.evil.test"] {
            assert!(Https::new(host, None).is_err(), "{host}");
        }
        assert!(Https::new("192.168.1.1", None).is_ok());
    }

    #[test]
    fn reply_is_parsed() {
        let reply = parse(b"HTTP/1.0 200 OK\r\nSet-Cookie: stok=a=b; path=/\r\n\r\n{\"a\":1}").unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(reply.cookies, [("stok".into(), "a=b".into())]);
        assert_eq!(reply.body, b"{\"a\":1}");
    }

    #[test]
    fn cut_off_reply_is_an_error() {
        assert!(parse(b"HTTP/1.0 200 OK\r\nContent-Length: 10\r\n\r\nabc").is_err());
        assert!(parse(b"HTTP/1.0 200 OK\r\n").is_err());
    }
}
