use std::collections::BTreeMap;
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::crypto::write_token;
use crate::fields::VERSIONS;
use crate::http::Transport;

const GET_PATH: &str = "/goform/goform_get_cmd_process";
const SET_PATH: &str = "/goform/goform_set_cmd_process";
// başka hiçbir yazma komutu gitmez
const ALLOWED_POSTS: &[&str] = &["LOGIN_MULTI_USER", "LOGOUT"];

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
            _ => Err(format!("beklenmeyen yanıt ({} bayt)", reply.body.len())),
        }
    }

    pub fn read(&mut self, names: &[&str]) -> Result<Fields, String> {
        let mut params = vec![("isTest", "false".to_string()), ("cmd", names.join(","))];
        if names.len() > 1 {
            params.push(("multi_data", "1".into()));
        }
        self.request("GET", &format!("{GET_PATH}?{}", encode(&params)), "")
    }

    pub fn post(&mut self, goform_id: &str, fields: &[(&str, String)]) -> Result<Fields, String> {
        if !ALLOWED_POSTS.contains(&goform_id) {
            return Err(format!("{goform_id} izinli değil"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_values_are_escaped() {
        assert_eq!(encode(&[("user", "a&b=ü".into())]), "user=a%26b%3D%C3%BC");
    }
}
