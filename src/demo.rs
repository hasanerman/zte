use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use shared::{Antenna, EventKind, Signal, Speed, Spot};

use crate::http::{Reply, Transport};
use crate::monitor::now;
use crate::parse;
use crate::router::decode;
use crate::store::Store;

const DAY: i64 = 86_400;
const GOOD_CELL: i64 = 45 * 60;
const THIRD_CARRIER: i64 = 30 * 60;

pub struct Demo {
    started: i64,
    settings: Map<String, Value>,
    wifi: Vec<Value>,
}

fn noise(seed: i64) -> f32 {
    let mut x = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x % 1000) as f32 / 500.0 - 1.0
}

fn wave(time: i64, seed: i64) -> f32 {
    let slow = |every: i64| {
        let (step, part) = (
            time.div_euclid(every),
            time.rem_euclid(every) as f32 / every as f32,
        );
        noise(step + seed) * (1.0 - part) + noise(step + 1 + seed) * part
    };
    slow(900) + slow(90) * 0.5 + noise(time + seed) * 0.3
}

fn fields(time: i64, age: i64) -> Map<String, Value> {
    let good = age < GOOD_CELL;
    let (rsrp, sinr) = if good { (-84.0, 11.5) } else { (-91.0, 7.0) };
    let mut scells = "202,2,3,1651,20.0;".to_string();
    if age < THIRD_CARRIER {
        scells += "203,2,3,1795,10.0;";
    }
    let busy = (wave(time, 9) * 0.5 + 0.5).clamp(0.02, 1.0);
    let value = json!({
        "loginfo": "ok", "LD": "demo", "RD": "demo", "psw_fail_num_str": "5",
        "wa_inner_version": "DEMO", "cr_version": "DEMO", "Language": "tr",
        "network_type": "LTE_A", "network_provider_fullname": "Turkcell",
        "ppp_status": "ipv4_ipv6_connected",
        "lte_rsrp": format!("{:.0}", rsrp + wave(time, 1) * 2.0),
        "sinr": format!("{:.1}", sinr + wave(time, 2) * 1.5),
        "cell_id": if good { "12D687" } else { "12D688" },
        "Z_PCI": if good { "101" } else { "118" },
        "Z_dl_earfcn": "100", "ZCELLINFO_band": "LTE B1",
        "lte_ca_pcell_band": "1", "lte_ca_pcell_bandwidth": "20.0",
        "lte_ca_scell_info": scells, "lte_band_lock": "0x20000800C5",
        "monthly_rx_bytes": "356000000000", "monthly_tx_bytes": "56000000000",
        "realtime_rx_thrpt": format!("{:.0}", busy * 5_000_000.0),
        "realtime_tx_thrpt": format!("{:.0}", busy * 600_000.0),
        "realtime_time": "44880", "traffic_clear_date": "1",
        "wan_auto_clear_flow_data_switch": "on",
        "lan_station_list": [
            {"mac_addr": "02:00:00:00:00:01", "hostname": "Desktop", "ip_addr": "192.168.1.2", "connect_time": "46800"}
        ],
        "station_list": [
            {"mac_addr": "02:00:00:00:00:02", "hostname": "Living room TV", "ip_addr": "192.168.1.3", "ssid_index": "5G_1", "connect_time": "21900"},
            {"mac_addr": "02:00:00:00:00:03", "hostname": "Phone", "ip_addr": "192.168.1.4", "ssid_index": "5G_1", "connect_time": "7500"},
            {"mac_addr": "02:00:00:00:00:04", "hostname": "Tablet", "ip_addr": "192.168.1.5", "ssid_index": "1", "connect_time": "3100"},
            {"mac_addr": "02:00:00:00:00:05", "hostname": "guest-phone", "ip_addr": "192.168.1.6", "ssid_index": "1", "connect_time": "840"}
        ],
    });
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

impl Demo {
    pub fn new() -> Self {
        let mut settings = Map::new();
        settings.insert("net_select".into(), "NETWORK_auto".into());
        let wifi = ["0", "1"].map(|chip| {
            json!({"ChipIndex": chip, "AccessPointIndex": "0", "AccessPointSwitchStatus": "1",
                "SSID": if chip == "0" { "Demo-2.4" } else { "Demo-5" }, "AuthMode": "WPA2PSK", "EncrypType": "CCMP",
                "Password": "ZGVtby1wYXNzd29yZA==", "ApIsolate": "0", "ApBroadcastDisabled": "0"})
        });
        Self {
            started: now(),
            settings,
            wifi: wifi.into(),
        }
    }

    pub fn fill(&self, store: &Store) -> Result<(), String> {
        let end = self.started;
        let dropped = 3 * 3600..3 * 3600 + 20;
        let samples: Vec<(i64, Signal)> = (1..7 * DAY / 30)
            .map(|i| i * 30)
            .filter(|age| !dropped.contains(age))
            .map(|age| (end - age, parse::signal(&fields(end - age, age))))
            .collect();
        store.save_samples(samples.iter().map(|(time, signal)| (*time, signal)))?;

        let mut known = parse::devices(&fields(end, 0), "lan_station_list", true);
        known.extend(parse::devices(&fields(end, 0), "station_list", false));
        known.truncate(4);
        store.merge_devices(end - 7 * DAY, &mut known)?;

        let minutes: Vec<_> = (1..7 * DAY / 60)
            .map(|i| (end - i * 60) / 60 * 60)
            .map(|time| {
                let evening = matches!(time / 3600 % 24, 17..=20);
                let ms = 29.0 + wave(time, 5) * 3.0 + if evening { 16.0 } else { 0.0 };
                (time, Some(ms), u32::from(evening && noise(time) > 0.8), 12)
            })
            .collect();
        store.save_pings(&minutes)?;

        for (name, antenna, rsrp, sinr) in [
            ("Living room window", Antenna::Internal, -84.0, 11.6),
            ("Balcony door", Antenna::Internal, -81.0, 9.2),
            ("Hallway", Antenna::Internal, -97.0, 3.4),
            ("Living room window", Antenna::External, -79.0, 14.8),
        ] {
            let (time, bands) = (end - DAY, "B1 + B3".into());
            store.add_spot(&Spot {
                id: 0,
                time,
                name: name.into(),
                antenna,
                rsrp,
                sinr,
                samples: 20,
                bands,
            })?;
        }
        for (days, down, up) in [(3, 58.0, 17.0), (2, 41.0, 15.0), (1, 64.0, 19.0)] {
            store.add_speed(&Speed {
                time: end - days * DAY,
                scheduled: days != 1,
                down,
                up,
                idle_ms: Some(30.0),
                down_ms: Some(88.0),
                up_ms: Some(126.0),
                used: 90_000_000,
            })?;
        }

        let bands = |n: usize| ["B1", "B3", "B3"][..n].join(" + ");
        let events = [
            (dropped.start, EventKind::Disconnected),
            (dropped.start - 14, EventKind::Connected { seconds: 14 }),
            (
                GOOD_CELL,
                EventKind::CellChanged {
                    from: Some(118),
                    to: Some(101),
                },
            ),
            (
                THIRD_CARRIER,
                EventKind::BandsChanged {
                    from: bands(2),
                    to: bands(3),
                },
            ),
        ];
        events
            .iter()
            .try_for_each(|(age, kind)| store.add_event(end - age, kind))
    }

    pub fn ping(tick: i64) -> Option<f32> {
        match tick % 97 {
            40 => None,
            22 => Some(71.0),
            _ => Some(28.0 + noise(tick) * 4.0),
        }
    }
}

impl Demo {
    fn write(&mut self, form: &BTreeMap<String, String>) {
        for (from, to) in [
            ("BearerPreference", "net_select"),
            ("lte_band_mask", "lte_band_lock"),
        ] {
            if let Some(value) = form.get(from) {
                self.settings.insert(to.into(), value.as_str().into());
            }
        }
        let chip = form.get("ChipIndex").and_then(|chip| chip.parse::<usize>().ok());
        if let Some(point) = chip.and_then(|chip| self.wifi.get_mut(chip)) {
            for (name, value) in form {
                point[name] = value.as_str().into();
            }
        }
    }
}

fn message(number: &str, tag: &str, date: &str, content: &str) -> Value {
    let content: String = content.encode_utf16().map(|unit| format!("{unit:04X}")).collect();
    json!({"number": number, "tag": tag, "date": date, "content": content})
}

impl Transport for Demo {
    fn send(&mut self, method: &str, path: &str, _: &str, body: &str) -> Result<Reply, String> {
        let body = if method == "POST" {
            let form = decode(body);
            self.write(&form);
            let login = form
                .get("goformId")
                .is_some_and(|name| name == "LOGIN_MULTI_USER");
            json!({"result": if login { "0" } else { "success" }})
        } else if path.contains("sms_data_total") {
            json!({"messages": [
                message("EXAMPLE", "1", "26,12,21,18,40,0,+12", "Example message: you used 412 GB this month."),
                message("+90 555 000 00 00", "0", "26,12,18,9,12,0,+12", "This one is made up too, not from the router."),
            ]})
        } else {
            let names = path
                .split("cmd=")
                .nth(1)
                .and_then(|rest| rest.split('&').next())
                .unwrap_or_default();
            let mut all = fields(now(), 0);
            all.extend(self.settings.clone());
            all.insert("ResponseList".into(), self.wifi.clone().into());
            let allowed = parse::open_bands(&all);
            if !allowed.contains(&3) {
                all.insert("lte_ca_scell_info".into(), "".into());
            }
            if !allowed.contains(&1) {
                let main = allowed.first().map(u16::to_string).unwrap_or_default();
                all.insert("lte_ca_pcell_band".into(), main.into());
            }
            let names = names.split("%2C").map(|name| {
                if name == "queryAccessPointInfo" {
                    "ResponseList"
                } else {
                    name
                }
            });
            names
                .filter_map(|name| all.remove_entry(name))
                .collect::<Map<_, _>>()
                .into()
        };
        Ok(Reply {
            status: 200,
            cookies: Vec::new(),
            body: body.to_string().into(),
        })
    }
}
