use serde_json::{Value, json};

use crate::crypto::login_hash;
use crate::fields::LOGIN_STATE;
use crate::http::Transport;
use crate::masking::describe;
use crate::router::{Router, text};

const MAX_ATTEMPTS: i32 = 5;
// locks after 5 wrong tries
const MIN_ATTEMPTS_LEFT: i32 = 3;

fn meaning(code: &str) -> &'static str {
    match code {
        "0" | "4" => "signed in",
        "1" => "login failed",
        "2" => "another user is signed in",
        "3" => "wrong password",
        "5" => "the router refused the login",
        _ => "bilinmeyen kod",
    }
}

pub enum LoginError {
    Locked(String),
    Router(String),
}

impl From<String> for LoginError {
    fn from(error: String) -> Self {
        Self::Router(error)
    }
}

impl LoginError {
    pub fn text(self) -> String {
        match self {
            Self::Locked(text) | Self::Router(text) => text,
        }
    }
}

pub struct Attempt {
    pub code: String,
    pub reply_keys: Vec<String>,
}

impl Attempt {
    pub fn ok(&self) -> bool {
        matches!(self.code.as_str(), "0" | "4")
    }

    pub fn busy(&self) -> bool {
        self.code == "2"
    }

    pub fn meaning(&self) -> &'static str {
        meaning(&self.code)
    }

    pub fn report(&self, cookies: Vec<&String>) -> Value {
        let code = if self.code.len() < 10 {
            self.code.clone()
        } else {
            describe(&self.code.as_str().into())
        };
        json!({
            "ok": self.ok(),
            "result_code": code,
            "meaning": self.meaning(),
            "reply_keys": self.reply_keys,
            "cookie_names": cookies,
        })
    }
}

pub fn login<T: Transport>(
    router: &mut Router<T>,
    user: &str,
    password: &str,
) -> Result<Attempt, LoginError> {
    let state = router.read(LOGIN_STATE)?;
    let left = match state.get("psw_fail_num_str").and_then(Value::as_str) {
        Some("") => MAX_ATTEMPTS,
        Some(count) => count
            .parse()
            .map_err(|_| "could not read the remaining login attempts".to_string())?,
        None => {
            return Err("the router did not report the remaining login attempts"
                .to_string()
                .into());
        }
    };
    if left < MIN_ATTEMPTS_LEFT {
        return Err(LoginError::Locked(format!(
            "{left} login attempts left, sign in and out on the router's own page first"
        )));
    }
    let nonce = router.read(&["LD"])?;
    let ld = text(&nonce, "LD");
    if ld.is_empty() {
        return Err("the router sent no LD value, its login works differently"
            .to_string()
            .into());
    }
    let fields = [("user", user.to_string()), ("password", login_hash(password, ld))];
    let reply = router.post("LOGIN_MULTI_USER", &fields)?;
    Ok(Attempt {
        code: text(&reply, "result").into(),
        reply_keys: reply.keys().cloned().collect(),
    })
}
