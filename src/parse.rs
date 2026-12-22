use std::str::FromStr;

use serde_json::Value;
use shared::{Carrier, Device, Link, Message, Signal, Usage};

use crate::router::{Fields, text};

fn number<T: FromStr>(fields: &Fields, name: &str) -> Option<T> {
    text(fields, name).trim().parse().ok()
}

fn digits<T: FromStr>(value: &str) -> Option<T> {
    value
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .ok()
}

pub fn signal(fields: &Fields) -> Signal {
    let main_band = number(fields, "lte_ca_pcell_band").or_else(|| digits(text(fields, "ZCELLINFO_band")));
    let mut carriers = Vec::new();
    if let Some(band) = main_band {
        carriers.push(Carrier {
            band,
            mhz: number(fields, "lte_ca_pcell_bandwidth"),
            earfcn: number(fields, "Z_dl_earfcn"),
            pci: number(fields, "Z_PCI"),
        });
        // pci, ?, bant, earfcn, mhz
        for entry in text(fields, "lte_ca_scell_info").split(';') {
            let parts: Vec<_> = entry.split(',').collect();
            if let [pci, _, band, earfcn, mhz, ..] = parts[..]
                && let Ok(band) = band.parse()
            {
                carriers.push(Carrier {
                    band,
                    mhz: mhz.parse().ok(),
                    earfcn: earfcn.parse().ok(),
                    pci: pci.parse().ok(),
                });
            }
        }
    }
    Signal {
        network: text(fields, "network_type").replace('_', "-"),
        operator: text(fields, "network_provider_fullname").into(),
        connected: matches!(
            text(fields, "ppp_status"),
            "ppp_connected" | "ipv6_connected" | "ipv4_ipv6_connected"
        ),
        rsrp: number(fields, "lte_rsrp"),
        sinr: number(fields, "sinr"),
        cell: u32::from_str_radix(text(fields, "cell_id"), 16).ok(),
        carriers,
    }
}

pub fn usage(fields: &Fields) -> Option<Usage> {
    let clears = text(fields, "wan_auto_clear_flow_data_switch") == "on";
    Some(Usage {
        received: number(fields, "monthly_rx_bytes")?,
        sent: number(fields, "monthly_tx_bytes")?,
        receive_rate: number(fields, "realtime_rx_thrpt").unwrap_or(0),
        send_rate: number(fields, "realtime_tx_thrpt").unwrap_or(0),
        session_seconds: number(fields, "realtime_time").unwrap_or(0),
        reset_day: number(fields, "traffic_clear_date").filter(|day| clears && (1..=31).contains(day)),
    })
}

pub fn band_mask(fields: &Fields) -> u64 {
    let mask = text(fields, "lte_band_lock").trim_start_matches("0x");
    u64::from_str_radix(mask, 16).unwrap_or(0)
}

pub fn bands(mask: u64) -> Vec<u16> {
    (0..64)
        .filter(|bit| mask >> bit & 1 == 1)
        .map(|bit| bit + 1)
        .collect()
}

pub fn open_bands(fields: &Fields) -> Vec<u16> {
    bands(band_mask(fields))
}

fn sms_text(hex: &str) -> Option<String> {
    let units: Option<Vec<u16>> = hex
        .as_bytes()
        .chunks(4)
        .map(|unit| u16::from_str_radix(std::str::from_utf8(unit).ok()?, 16).ok())
        .collect();
    Some(String::from_utf16_lossy(&units?).replace('\r', ""))
}

// tarih yy,aa,gg,ss,dd,sn,+dilim
fn sms_time(date: &str) -> String {
    match date.split(',').collect::<Vec<_>>()[..] {
        [year, month, day, hour, minute, ..] => {
            format!("{day:0>2}.{month:0>2}.20{year:0>2} {hour:0>2}:{minute:0>2}")
        }
        _ => String::new(),
    }
}

pub fn messages(fields: &Fields) -> Option<Vec<Message>> {
    let items = fields.get("messages")?.as_array()?;
    let received = items.iter().filter_map(Value::as_object).filter(|item| {
        // 0 okunmuş, 1 yeni, gerisi giden ve taslak
        matches!(text(item, "tag"), "0" | "1")
    });
    let read = |item: &Fields| Message {
        number: text(item, "number").into(),
        time: sms_time(text(item, "date")),
        unread: text(item, "tag") == "1",
        text: sms_text(text(item, "content")),
    };
    Some(received.map(read).collect())
}

pub fn devices(fields: &Fields, name: &str, cable: bool) -> Vec<Device> {
    let items = fields
        .get(name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    items
        .iter()
        .filter_map(Value::as_object)
        .filter(|item| !text(item, "mac_addr").is_empty())
        .map(|item| Device {
            mac: text(item, "mac_addr").to_lowercase(),
            name: text(item, "hostname").into(),
            ip: text(item, "ip_addr").into(),
            link: match (cable, text(item, "ssid_index").contains("5G")) {
                (true, _) => Link::Cable,
                (_, true) => Link::Wifi5,
                _ => Link::Wifi24,
            },
            seconds: number(item, "connect_time"),
            new: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn fields(value: Value) -> Fields {
        value.as_object().unwrap().clone()
    }

    fn recorded() -> Fields {
        fields(serde_json::from_str(include_str!("../tests/canli.json")).unwrap())
    }

    #[test]
    fn messages_are_decoded() {
        let list = json!({"messages": [
            {"id": "2", "number": "TURKCELL", "content": "0130006C006BD83DDE00", "tag": "1", "date": "26,12,22,9,5,1,+12"},
            {"id": "1", "number": "1", "content": "zz", "tag": "0", "date": ""},
            {"id": "0", "number": "2", "content": "0041", "tag": "2", "date": ""}
        ]});
        let found = messages(&fields(list)).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].text.as_deref(), Some("İlk😀"));
        assert_eq!(
            (found[0].time.as_str(), found[0].unread),
            ("22.12.2026 09:05", true)
        );
        assert_eq!(found[1].text, None);
        assert!(messages(&Fields::new()).is_none());
    }

    #[test]
    fn recorded_reply_is_understood() {
        let signal = signal(&recorded());
        assert_eq!(signal.network, "LTE-A");
        assert!(signal.connected);
        assert_eq!((signal.rsrp, signal.sinr), (Some(-77.0), Some(13.0)));
        assert_eq!(signal.bands(), "B1 + B3 + B3");
        assert_eq!(signal.pci(), Some(101));
        assert_eq!(
            signal.carriers[2],
            Carrier {
                band: 3,
                mhz: Some(10.0),
                earfcn: Some(1795),
                pci: Some(203)
            }
        );
        assert_eq!(signal.cell, Some(0x1234567));
        assert_eq!(open_bands(&recorded()), [1, 3, 7, 8, 20, 38]);
        let usage = usage(&recorded()).unwrap();
        assert_eq!((usage.received, usage.reset_day), (356_000_000_000, Some(1)));
    }

    #[test]
    fn empty_reply_shows_nothing() {
        let empty = fields(json!({"lte_rsrp": "", "sinr": "", "cell_id": "", "lte_band_lock": ""}));
        let signal = signal(&empty);
        assert_eq!(
            (signal.rsrp, signal.sinr, signal.cell, signal.connected),
            (None, None, None, false)
        );
        assert!(signal.carriers.is_empty());
        assert!(usage(&empty).is_none());
        assert!(open_bands(&empty).is_empty());
    }

    #[test]
    fn band_is_found_without_aggregation() {
        let signal = signal(&fields(
            json!({"ZCELLINFO_band": "LTE B20", "lte_ca_scell_info": ""}),
        ));
        assert_eq!(signal.bands(), "B20");
    }

    #[test]
    fn device_links_are_told_apart() {
        let list = fields(json!({"station_list": [
            {"mac_addr": "AA:BB:CC:00:00:01", "hostname": "a", "ssid_index": "5G_1", "connect_time": "60"},
            {"mac_addr": "AA:BB:CC:00:00:02", "hostname": "", "ssid_index": "1"},
            {"hostname": "x"}
        ]}));
        let found = devices(&list, "station_list", false);
        assert_eq!(
            found.iter().map(|d| d.link).collect::<Vec<_>>(),
            [Link::Wifi5, Link::Wifi24]
        );
        assert_eq!(
            (found[0].mac.as_str(), found[0].seconds),
            ("aa:bb:cc:00:00:01", Some(60))
        );
        assert!(devices(&list, "lan_station_list", true).is_empty());
    }
}
