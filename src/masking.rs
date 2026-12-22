use serde_json::{Map, Value, json};

use crate::fields::is_shareable;

const VERSION_FIELDS: &[&str] = &["cr_version", "wa_inner_version"];

pub fn describe(value: &Value) -> String {
    let text = match value {
        Value::String(text) => text,
        Value::Null => return "null".into(),
        Value::Bool(_) => return "bool".into(),
        Value::Number(_) => return "number".into(),
        Value::Array(_) => return "list".into(),
        Value::Object(_) => return "object".into(),
    };
    if text.is_empty() {
        return "empty".into();
    }
    let kind = if text.parse::<f64>().is_ok() {
        "number"
    } else if text.bytes().all(|b| b.is_ascii_hexdigit()) {
        "hex"
    } else {
        "text"
    };
    format!("{kind}, {} chars", text.chars().count())
}

fn looks_like_identifier(text: &str) -> bool {
    let long_number = text
        .split(|c: char| !c.is_ascii_digit())
        .any(|run| run.len() >= 14);
    let address = text
        .split(|c: char| !(c.is_ascii_hexdigit() || ".:-".contains(c)))
        .any(|word| {
            word.parse::<std::net::IpAddr>().is_ok()
                || word.split([':', '-']).filter(|part| part.len() == 2).count() == 6
        });
    long_number || address
}

pub fn summarise(name: &str, data: &Map<String, Value>) -> Value {
    let value = match data.get(name) {
        None => return json!({"state": "absent"}),
        Some(Value::Null) => return json!({"state": "empty"}),
        Some(Value::String(text)) if text.is_empty() => return json!({"state": "empty"}),
        Some(value) => value,
    };
    let mut entry = json!({"state": "value", "form": describe(value)});
    if is_shareable(name)
        && let Value::String(text) = value
        && (VERSION_FIELDS.contains(&name) || !looks_like_identifier(text))
    {
        entry["value"] = value.clone();
    }
    entry
}

pub fn outline(value: &Value) -> Value {
    match value {
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), outline(v))).collect(),
        Value::Array(items) => json!({"count": items.len(), "first_item": items.first().map(outline)}),
        other => describe(other).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, value: &str) -> Value {
        summarise(name, json!({name: value}).as_object().unwrap())
    }

    #[test]
    fn states_are_distinguished() {
        assert_eq!(entry("lte_rsrp", "-97")["value"], "-97");
        assert_eq!(entry("sinr", ""), json!({"state": "empty"}));
        assert_eq!(summarise("Z_PCI", &Map::new()), json!({"state": "absent"}));
    }

    #[test]
    fn private_fields_are_masked() {
        for name in ["cell_id", "wifi_chip1_ssid1_ssid", "imei"] {
            assert!(entry(name, "1A2B3C4").get("value").is_none(), "{name}");
        }
    }

    #[test]
    fn identifiers_are_masked_even_in_shareable_fields() {
        for value in [
            "359999000000001",
            "aa:bb:cc:dd:ee:ff",
            "10.1.2.3",
            "fe80::1",
            "x 10.1.2.3",
        ] {
            assert!(entry("ppp_status", value).get("value").is_none(), "{value}");
        }
        assert!(entry("ppp_status", "ipv4_ipv6_connected").get("value").is_some());
    }

    #[test]
    fn lists_keep_only_their_shape() {
        assert_eq!(
            outline(&json!([{"ip": "10.1.2.3"}])),
            json!({"count": 1, "first_item": {"ip": "text, 8 chars"}})
        );
    }
}
