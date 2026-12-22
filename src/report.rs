use serde_json::{Value, json};
use shared::{Event, EventKind, Notice, Snapshot, Speed};

use crate::monitor::now;
use crate::store::Store;

fn event(event: Event) -> Value {
    let kind = match event.kind {
        EventKind::CellChanged { .. } => json!("CellChanged"),
        EventKind::NewDevice { .. } => json!("NewDevice"),
        EventKind::Applied { change } if change.is_wifi() => json!("WifiApplied"),
        EventKind::Reverted { change } if change.is_wifi() => json!("WifiReverted"),
        other => json!(other),
    };
    json!({"time": event.time, "kind": kind})
}

fn notice(notice: &Notice) -> &'static str {
    match notice {
        Notice::WrongPassword => "WrongPassword",
        Notice::LoginFailed => "LoginFailed",
        Notice::Locked(_) => "Locked",
        Notice::Busy => "Busy",
        Notice::SessionClosed => "SessionClosed",
        Notice::Restarting => "Restarting",
        Notice::Router(_) => "Router",
    }
}

// no cell, pci, ip, mac or device names in the report
pub fn build(store: &Store, live: &Snapshot) -> Result<String, String> {
    let now = now();
    let day = now - 86_400;
    let events: Vec<_> = store
        .events(now - 7 * 86_400, 200)?
        .into_iter()
        .map(event)
        .collect();
    let speeds: Vec<Speed> = store.speeds(10)?;
    let signal = live.signal.as_ref().map(|s| {
        let carriers: Vec<_> = s
            .carriers
            .iter()
            .map(|c| json!({"band": c.band, "mhz": c.mhz, "earfcn": c.earfcn}))
            .collect();
        json!({"network": s.network, "operator": s.operator, "connected": s.connected,
            "rsrp": s.rsrp, "sinr": s.sinr, "carriers": carriers})
    });
    let devices: Option<Vec<_>> = live
        .devices
        .as_ref()
        .map(|list| list.iter().map(|d| d.link).collect());
    let report = json!({
        "created": now,
        "program": env!("CARGO_PKG_VERSION"),
        "system": std::env::consts::OS,
        "demo": live.demo,
        "firmware": live.firmware,
        "session": live.session,
        "notice": live.notice.as_ref().map(notice),
        "signal": signal,
        "open_bands": live.open_bands,
        "usage": live.usage,
        "settings": live.settings,
        "device_links": devices,
        "hours": store.hours(day)?,
        "speeds": speeds,
        "events": events,
    });
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use shared::{Carrier, Device, Link, Signal};

    use super::*;

    #[test]
    fn identifiers_never_reach_the_report() {
        let store = Store::memory().unwrap();
        for kind in [
            EventKind::Applied {
                change: shared::Change::Wifi {
                    chip: 0,
                    name: "secret-name".into(),
                    hidden: false,
                    password: None,
                },
            },
            EventKind::NewDevice {
                name: "secret-name".into(),
            },
            EventKind::CellChanged {
                from: Some(4711),
                to: Some(4712),
            },
        ] {
            store.add_event(now(), &kind).unwrap();
        }
        let carrier = Carrier {
            band: 1,
            mhz: None,
            earfcn: Some(100),
            pci: Some(4711),
        };
        let live = Snapshot {
            signal: Some(Signal {
                cell: Some(7654321),
                carriers: vec![carrier],
                ..Default::default()
            }),
            devices: Some(vec![Device {
                mac: "02:00:00:00:00:01".into(),
                name: "secret-name".into(),
                ip: "192.168.1.9".into(),
                link: Link::Cable,
                seconds: None,
                new: true,
            }]),
            notice: Some(Notice::Router("192.168.1.1 down".into())),
            lan: Some("192.168.1.2".into()),
            ..Default::default()
        };
        let report = build(&store, &live).unwrap();
        for secret in ["secret-name", "471", "7654321", "02:00", "192.168"] {
            assert!(!report.contains(secret), "{secret}");
        }
        assert!(report.contains("NewDevice"));
    }
}
