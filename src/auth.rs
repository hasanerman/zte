use serde_json::{Value, json};

use crate::crypto::login_hash;
use crate::fields::LOGIN_STATE;
use crate::http::Transport;
use crate::masking::describe;
use crate::router::{Router, text};

const MAX_ATTEMPTS: i32 = 5;
// 5 yanlışta kilitliyor
const MIN_ATTEMPTS_LEFT: i32 = 3;

fn meaning(code: &str) -> &'static str {
    match code {
        "0" | "4" => "giriş yapıldı",
        "1" => "giriş başarısız",
        "2" => "başka bir kullanıcı açık",
        "3" => "şifre yanlış",
        "5" => "modem girişi reddetti",
        _ => "bilinmeyen kod",
    }
}

pub fn login<T: Transport>(router: &mut Router<T>, user: &str, password: &str) -> Result<Value, String> {
    let state = router.read(LOGIN_STATE)?;
    let left = match state.get("psw_fail_num_str").and_then(Value::as_str) {
        Some("") => MAX_ATTEMPTS,
        Some(count) => count.parse().map_err(|_| "kalan giriş hakkı okunamadı")?,
        None => return Err("modem kalan giriş hakkını bildirmedi".into()),
    };
    if left < MIN_ATTEMPTS_LEFT {
        return Err(format!(
            "{left} giriş hakkı kaldı, önce modemin kendi arayüzünden girip çık"
        ));
    }
    let nonce = router.read(&["LD"])?;
    let ld = text(&nonce, "LD");
    if ld.is_empty() {
        return Err("modem LD değeri vermedi, giriş yöntemi farklı".into());
    }
    let fields = [("user", user.to_string()), ("password", login_hash(password, ld))];
    let reply = router.post("LOGIN_MULTI_USER", &fields)?;
    let code = text(&reply, "result");
    let shown = if code.len() < 10 {
        code.to_string()
    } else {
        describe(&code.into())
    };
    Ok(json!({
        "ok": matches!(code, "0" | "4"),
        "result_code": shown,
        "meaning": meaning(code),
        "reply_keys": reply.keys().collect::<Vec<_>>(),
        "cookie_names": router.cookies.keys().collect::<Vec<_>>(),
    }))
}
