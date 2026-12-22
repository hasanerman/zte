use std::collections::BTreeMap;
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::crypto::write_token;
use crate::fields::VERSIONS;
use crate::http::Transport;

const GET_PATH: &str = "/goform/goform_get_cmd_process";
const SET_PATH: &str = "/goform/goform_set_cmd_process";
// no other write command gets out
const ALLOWED_POSTS: &[&str] = &[
    "LOGIN_MULTI_USER",
    "LOGOUT",
    "SET_BEARER_PREFERENCE",
    "BAND_SELECT",
    "setAccessPointInfo",
    "REBOOT_DEVICE",
];

pub type Fields = Map<String, Value>;

pub struct Router<T> {
    pub transport: T,
    pub cookies: BTreeMap<String, String>,
    pause: Duration,
}

impl<T: Transport> Router<T> {
    pub fn new(transport: T, pause: Duration) -> Self {
        Self {
            transport,
            cookies: BTreeMap::new(),
            pause,
        }
    }

    fn request(&mut self, method: &str, path: &str, body: &str) -> Result<Fields, String> {
        sleep(self.pause);
        let cookie: Vec<_> = self.cookies.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let reply = self.transport.send(method, path, &cookie.join("; "), body)?;
        self.cookies.extend(reply.cookies);
        if reply.status != 200 {
            return Err(format!("HTTP {}", reply.status));
        }
        match serde_json::from_slice(&reply.body) {
            Ok(Value::Object(fields)) => Ok(fields),
            _ => Err(format!("unexpected reply ({} bytes)", reply.body.len())),
        }
    }

    pub fn read(&mut self, names: &[&str]) -> Result<Fields, String> {
        let mut params = vec![("isTest", "false".to_string()), ("cmd", names.join(","))];
        if names.len() > 1 {
            params.push(("multi_data", "1".into()));
        }
        self.request("GET", &format!("{GET_PATH}?{}", encode(&params)), "")
    }

    pub fn messages(&mut self) -> Result<Fields, String> {
        let params = [
            ("isTest", "false"),
            ("cmd", "sms_data_total"),
            ("page", "0"),
            ("data_per_page", "100"),
            ("mem_store", "1"),
            ("tags", "10"),
            ("order_by", "order by id desc"),
        ]
        .map(|(name, value)| (name, value.to_string()));
        self.request("GET", &format!("{GET_PATH}?{}", encode(&params)), "")
    }

    pub fn post(&mut self, goform_id: &str, fields: &[(&str, String)]) -> Result<Fields, String> {
        if !ALLOWED_POSTS.contains(&goform_id) {
            return Err(format!("{goform_id} is not allowed"));
        }
        let versions = self.read(VERSIONS)?;
        let rd = self.read(&["RD"])?;
        let token = write_token(
            text(&versions, "wa_inner_version"),
            text(&versions, "cr_version"),
            text(&rd, "RD"),
        );
        let mut params = vec![("isTest", "false".to_string()), ("goformId", goform_id.into())];
        params.extend_from_slice(fields);
        params.push(("AD", token));
        self.request("POST", SET_PATH, &encode(&params))
    }
}

pub fn text<'a>(fields: &'a Fields, name: &str) -> &'a str {
    fields.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn encode(params: &[(&str, String)]) -> String {
    let escape = |value: &str| -> String {
        value
            .bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect()
    };
    let pairs: Vec<_> = params.iter().map(|(k, v)| format!("{k}={}", escape(v))).collect();
    pairs.join("&")
}

pub fn decode(body: &str) -> BTreeMap<String, String> {
    let unescape = |value: &str| {
        let mut bytes = value.bytes();
        let mut out = Vec::new();
        while let Some(byte) = bytes.next() {
            let hex = |b: Option<u8>| b.and_then(|b| (b as char).to_digit(16)).unwrap_or(0) as u8;
            out.push(if byte == b'%' {
                hex(bytes.next()) << 4 | hex(bytes.next())
            } else {
                byte
            });
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    body.split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.into(), unescape(v)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_writes_are_refused() {
        struct Never;
        impl Transport for Never {
            fn send(&mut self, _: &str, _: &str, _: &str, _: &str) -> Result<crate::http::Reply, String> {
                panic!("a request was sent")
            }
        }
        let mut router = Router::new(Never, Duration::ZERO);
        for name in [
            "LTE_LOCK_CELL_SET",
            "RESTORE_FACTORY_SETTINGS",
            "SEND_SMS",
            "DELETE_SMS",
        ] {
            assert!(router.post(name, &[]).unwrap_err().contains("is not allowed"));
        }
    }

    #[test]
    fn form_values_are_escaped() {
        let body = encode(&[("user", "a&b=ü".into())]);
        assert_eq!(body, "user=a%26b%3D%C3%BC");
        assert_eq!(decode(&body)["user"], "a&b=ü");
    }
}
