use serde_json::{Map, Value, json};

use crate::auth::login;
use crate::fields::{AFTER_LOGIN, BEFORE_LOGIN, STRUCTURES};
use crate::http::Transport;
use crate::masking::{outline, summarise};
use crate::router::{Router, text};

fn probe<T: Transport>(router: &mut Router<T>, groups: &[(&str, &[&str])]) -> Value {
    let mut report = Map::new();
    for (group, names) in groups {
        println!("  {group}");
        let entry = match router.read(names) {
            Ok(data) => names
                .iter()
                .map(|n| (n.to_string(), summarise(n, &data)))
                .collect(),
            Err(error) => json!({"error": error}),
        };
        report.insert(group.to_string(), entry);
    }
    report.into()
}

fn probe_structures<T: Transport>(router: &mut Router<T>) -> Value {
    let mut report = Map::new();
    for name in STRUCTURES {
        println!("  {name}");
        let entry = match router.read(&[name]) {
            Ok(data) => outline(&data.into()),
            Err(error) => json!({"error": error}),
        };
        report.insert(name.to_string(), entry);
    }
    report.into()
}

pub fn before_login<T: Transport>(router: &mut Router<T>) -> Value {
    println!("reading without login:");
    json!({"before_login": probe(router, BEFORE_LOGIN)})
}

pub fn with_login<T: Transport>(
    router: &mut Router<T>,
    report: &mut Value,
    user: &str,
    password: &str,
) -> bool {
    report["login"] = match login(router, user, password) {
        Ok(attempt) => attempt.report(router.cookies.keys().collect()),
        Err(error) => json!({"ok": false, "meaning": error.text()}),
    };
    println!("{}", report["login"]["meaning"].as_str().unwrap_or_default());
    if report["login"]["ok"] != true {
        return false;
    }
    println!("reading with login:");
    report["after_login"] = probe(router, AFTER_LOGIN);
    report["structures"] = probe_structures(router);
    report["logout"] = match router.post("LOGOUT", &[]) {
        Ok(reply) if text(&reply, "result") == "success" => "success".into(),
        Ok(_) => "unexpected reply".into(),
        Err(error) => json!({"error": error}),
    };
    println!("logout: {}", report["logout"]);
    true
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::crypto::{login_hash, write_token};
    use crate::http::Reply;

    const PASSWORD: &str = "test-pässword";

    struct Fake {
        values: Value,
        posts: Vec<(String, String)>,
    }

    impl Transport for Fake {
        fn send(&mut self, method: &str, path: &str, cookie: &str, body: &str) -> Result<Reply, String> {
            if method == "GET" {
                let names = path.split("cmd=").nth(1).unwrap().split('&').next().unwrap();
                let found: Map<_, _> = names
                    .split("%2C")
                    .filter_map(|n| Some((n.to_string(), self.values.get(n)?.clone())))
                    .collect();
                return Ok(Reply {
                    status: 200,
                    cookies: vec![],
                    body: Value::from(found).to_string().into(),
                });
            }
            self.posts.push((body.into(), cookie.into()));
            let mut cookies = vec![];
            let token = format!("AD={}", write_token("WA1", "CR1", "rd-nonce"));
            let result = if !body.ends_with(&token) {
                "failure"
            } else if body.contains("goformId=LOGOUT") {
                "success"
            } else if body.contains(&login_hash(PASSWORD, "ld-nonce")) {
                cookies.push(("stok".into(), "secret-cookie".into()));
                "0"
            } else {
                "3"
            };
            Ok(Reply {
                status: 200,
                cookies,
                body: json!({"result": result}).to_string().into(),
            })
        }
    }

    fn router(attempts: &str) -> Router<Fake> {
        let values = json!({
            "wa_inner_version": "WA1", "cr_version": "CR1", "LD": "ld-nonce", "RD": "rd-nonce",
            "psw_fail_num_str": attempts, "lte_rsrp": "-97", "sinr": "", "cell_id": "1A2B3C4",
            "wifi_chip1_ssid1_ssid": "MyHomeSSID", "network_provider_fullname": "359999000000001",
            "station_list": [{"mac_addr": "aa:bb:cc:dd:ee:ff", "hostname": "someones-phone"}],
        });
        Router::new(
            Fake {
                values,
                posts: vec![],
            },
            Duration::ZERO,
        )
    }

    #[test]
    fn logs_in_reads_and_logs_out_without_leaking() {
        let mut router = router("5");
        let mut report = before_login(&mut router);
        assert!(with_login(&mut router, &mut report, "someuser", PASSWORD));
        assert_eq!(report["logout"], "success");
        assert_eq!(report["after_login"]["signal"]["lte_rsrp"]["value"], "-97");
        assert_eq!(router.transport.posts.len(), 2);
        assert_eq!(router.transport.posts[1].1, "stok=secret-cookie");

        let text = report.to_string();
        for secret in [
            PASSWORD,
            "someuser",
            "secret-cookie",
            "ld-nonce",
            "rd-nonce",
            "359999000000001",
            "aa:bb:cc:dd:ee:ff",
            "MyHomeSSID",
            "1A2B3C4",
            "someones-phone",
        ] {
            assert!(!text.contains(secret), "{secret}");
        }
    }

    #[test]
    fn wrong_password_is_tried_once() {
        let mut router = router("5");
        let mut report = json!({});
        assert!(!with_login(&mut router, &mut report, "u", "nope"));
        assert_eq!(report["login"]["result_code"], "3");
        assert_eq!(router.transport.posts.len(), 1);
    }

    #[test]
    fn no_attempt_close_to_lockout() {
        let mut router = router("2");
        assert!(!with_login(&mut router, &mut json!({}), "u", PASSWORD));
        assert!(router.transport.posts.is_empty());
    }

    #[test]
    fn other_writes_are_refused() {
        let mut router = router("5");
        assert!(router.post("RESTORE_FACTORY_SETTINGS", &[]).is_err());
        assert!(router.transport.posts.is_empty());
    }
}
