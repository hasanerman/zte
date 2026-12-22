use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::Value;
use shared::{Change, ChangeError, Mode, Modem, Wifi};

use crate::http::Transport;
use crate::parse::{band_mask, bands};
use crate::router::{Fields, Router, text};

const MODES: [(Mode, &str); 3] = [
    (Mode::Auto, "NETWORK_auto"),
    (Mode::Lte, "Only_LTE"),
    (Mode::Wcdma, "Only_WCDMA"),
];
const NAME_BYTES: usize = 32;
const PASSWORD: std::ops::RangeInclusive<usize> = 8..=63;
const AWKWARD: &str = "\"'\\&;<>$`,";

type Write = (&'static str, Vec<(&'static str, String)>);

pub struct State {
    mode: Option<Mode>,
    mask: u64,
    steering: bool,
    wifi: Vec<Fields>,
}

fn printable(value: &str) -> bool {
    value
        .chars()
        .all(|c| matches!(c, ' '..='~') && !AWKWARD.contains(c))
}

impl State {
    pub fn read<T: Transport>(router: &mut Router<T>) -> Result<Self, String> {
        let fields = router.read(&["net_select", "lte_band_lock", "wifi_lbd_enable"])?;
        let points = router.read(&["queryAccessPointInfo"]).unwrap_or_default();
        let points = points
            .get("ResponseList")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let known = MODES
            .iter()
            .find(|(_, name)| *name == text(&fields, "net_select"));
        Ok(Self {
            mode: known.map(|(mode, _)| *mode),
            mask: band_mask(&fields),
            steering: text(&fields, "wifi_lbd_enable") == "1",
            wifi: points
                .into_iter()
                .filter_map(|point| match point {
                    Value::Object(point) if text(&point, "AccessPointIndex") == "0" => Some(point),
                    _ => None,
                })
                .collect(),
        })
    }

    pub fn mask(&self) -> u64 {
        self.mask
    }

    pub fn shown(&self, original: u64) -> Modem {
        let wifi = self.wifi.iter().filter_map(|point| {
            Some(Wifi {
                chip: text(point, "ChipIndex").parse().ok()?,
                name: point.get("SSID")?.as_str()?.into(),
                hidden: text(point, "ApBroadcastDisabled") == "1",
                on: text(point, "AccessPointSwitchStatus") == "1",
                protected: text(point, "AuthMode").contains("PSK"),
            })
        });
        Modem {
            mode: self.mode,
            bands: bands(self.mask),
            allowed_bands: bands(original),
            steering: self.steering,
            wifi: wifi.collect(),
        }
    }

    fn point(&self, chip: u8) -> Result<&Fields, ChangeError> {
        if self.steering {
            return Err(ChangeError::Steering);
        }
        let found = self
            .wifi
            .iter()
            .find(|point| text(point, "ChipIndex") == chip.to_string());
        found.ok_or(ChangeError::Unreadable)
    }

    fn password(point: &Fields) -> Result<Option<String>, ChangeError> {
        if !text(point, "AuthMode").contains("PSK") {
            return Ok(None);
        }
        let bytes = BASE64_STANDARD
            .decode(text(point, "Password"))
            .map_err(|_| ChangeError::Unreadable)?;
        let password = String::from_utf8(bytes).map_err(|_| ChangeError::Unreadable)?;
        if !PASSWORD.contains(&password.len()) {
            return Err(ChangeError::Unreadable);
        }
        Ok(Some(password))
    }

    // same setting as it is now, for undo
    pub fn current(&self, change: &Change) -> Result<Change, ChangeError> {
        Ok(match change {
            Change::Mode(_) => Change::Mode(self.mode.ok_or(ChangeError::Unreadable)?),
            Change::Bands(_) if self.mask == 0 => return Err(ChangeError::Unreadable),
            Change::Bands(_) => Change::Bands(bands(self.mask)),
            Change::Wifi { chip, .. } => {
                let point = self.point(*chip)?;
                Change::Wifi {
                    chip: *chip,
                    name: text(point, "SSID").into(),
                    hidden: text(point, "ApBroadcastDisabled") == "1",
                    password: Self::password(point)?,
                }
            }
            Change::WifiPower { chip, .. } => {
                let on = text(self.point(*chip)?, "AccessPointSwitchStatus") == "1";
                Change::WifiPower { chip: *chip, on }
            }
        })
    }

    pub fn has(&self, change: &Change) -> bool {
        match (self.current(change), change) {
            (Ok(Change::Bands(now)), Change::Bands(wanted)) => {
                now.len() == wanted.len() && wanted.iter().all(|band| now.contains(band))
            }
            (
                Ok(Change::Wifi {
                    name: a,
                    hidden: b,
                    password: c,
                    ..
                }),
                Change::Wifi {
                    name,
                    hidden,
                    password,
                    ..
                },
            ) => a == *name && b == *hidden && (password.is_none() || c == *password),
            (Ok(now), wanted) => now == *wanted,
            _ => false,
        }
    }

    pub fn write(&self, change: &Change, original: u64) -> Result<Write, ChangeError> {
        match change {
            Change::Mode(mode) => {
                let name = MODES
                    .iter()
                    .find(|(known, _)| known == mode)
                    .ok_or(ChangeError::Invalid)?
                    .1;
                Ok(("SET_BEARER_PREFERENCE", vec![("BearerPreference", name.into())]))
            }
            Change::Bands(wanted) => {
                if wanted.is_empty() || wanted.iter().any(|band| !(1..=64).contains(band)) {
                    return Err(ChangeError::Invalid);
                }
                let mask = wanted.iter().fold(0_u64, |mask, band| mask | 1 << (band - 1));
                // never open a band the operator closed
                if mask & !original != 0 {
                    return Err(ChangeError::Invalid);
                }
                let fields = vec![
                    ("is_gw_band", "0".into()),
                    ("gw_band_mask", "0".into()),
                    ("is_lte_band", "1".into()),
                    ("lte_band_mask", format!("0x{mask:X}")),
                ];
                Ok(("BAND_SELECT", fields))
            }
            Change::WifiPower { chip, on } => {
                let mut fields = self.address(*chip)?;
                fields.push(("AccessPointSwitchStatus", if *on { "1" } else { "0" }.into()));
                Ok(("setAccessPointInfo", fields))
            }
            Change::Wifi {
                chip,
                name,
                hidden,
                password,
            } => self.wifi(*chip, name, *hidden, password.as_deref()),
        }
    }

    fn address(&self, chip: u8) -> Result<Vec<(&'static str, String)>, ChangeError> {
        let point = self.point(chip)?;
        let mut fields = vec![("ChipIndex", chip.to_string()), ("AccessPointIndex", "0".into())];
        fields.extend(kept(point, "QrImageShow"));
        Ok(fields)
    }

    fn wifi(&self, chip: u8, name: &str, hidden: bool, password: Option<&str>) -> Result<Write, ChangeError> {
        let point = self.point(chip)?;
        let old = Self::password(point)?;
        if text(point, "AccessPointSwitchStatus") != "1" {
            return Err(ChangeError::Invalid);
        }
        if name != text(point, "SSID")
            && !(printable(name) && !name.trim().is_empty() && name.len() <= NAME_BYTES)
        {
            return Err(ChangeError::Invalid);
        }
        let mut fields = self.address(chip)?;
        fields.push(("AccessPointSwitchStatus", "1".into()));
        fields.push(("SSID", name.into()));
        for name in ["ApIsolate", "AuthMode"] {
            fields.push(kept(point, name).ok_or(ChangeError::Unreadable)?);
        }
        fields.push(("ApBroadcastDisabled", if hidden { "1" } else { "0" }.into()));
        fields.extend(kept(point, "ApMaxStationNumber"));
        match (old, password) {
            (Some(old), password) => {
                let password = password.unwrap_or(&old);
                if password != old && !(printable(password) && PASSWORD.contains(&password.len())) {
                    return Err(ChangeError::Invalid);
                }
                fields.push(kept(point, "EncrypType").ok_or(ChangeError::Unreadable)?);
                fields.push(("Password", BASE64_STANDARD.encode(password)));
            }
            (None, None) => fields.push(("EncrypType", "NONE".into())),
            (None, Some(_)) => return Err(ChangeError::Invalid),
        }
        Ok(("setAccessPointInfo", fields))
    }
}

fn kept(point: &Fields, name: &'static str) -> Option<(&'static str, String)> {
    let value = point.get(name)?.as_str()?;
    (!value.is_empty()).then(|| (name, value.into()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ALL: u64 = 0x20000800C5;

    fn state() -> State {
        let point = json!({"ChipIndex": "0", "AccessPointIndex": "0", "AccessPointSwitchStatus": "1",
            "SSID": "Home", "AuthMode": "WPA2PSK", "EncrypType": "CCMP", "Password": BASE64_STANDARD.encode("old-secret"),
            "ApIsolate": "0", "ApBroadcastDisabled": "0"});
        let wifi = vec![point.as_object().unwrap().clone()];
        State {
            mode: Some(Mode::Auto),
            mask: ALL,
            steering: false,
            wifi,
        }
    }

    fn wifi(name: &str, password: Option<&str>) -> Change {
        Change::Wifi {
            chip: 0,
            name: name.into(),
            hidden: false,
            password: password.map(Into::into),
        }
    }

    fn value(write: &Write, name: &str) -> String {
        write.1.iter().find(|(key, _)| *key == name).unwrap().1.clone()
    }

    #[test]
    fn bands_can_only_be_narrowed() {
        let state = state();
        let write = state.write(&Change::Bands(vec![3, 1]), ALL).unwrap();
        assert_eq!(
            (write.0, value(&write, "lte_band_mask")),
            ("BAND_SELECT", "0x5".into())
        );
        let back = state.current(&Change::Bands(vec![1])).unwrap();
        assert_eq!(
            value(&state.write(&back, ALL).unwrap(), "lte_band_mask"),
            "0x20000800C5"
        );
        for wrong in [vec![], vec![1, 28], vec![0], vec![90]] {
            assert_eq!(state.write(&Change::Bands(wrong), ALL), Err(ChangeError::Invalid));
        }
    }

    #[test]
    fn wifi_keeps_what_was_not_changed() {
        let state = state();
        let write = state.write(&wifi("Lounge", None), ALL).unwrap();
        assert_eq!(value(&write, "SSID"), "Lounge");
        assert_eq!(value(&write, "EncrypType"), "CCMP");
        assert_eq!(value(&write, "Password"), BASE64_STANDARD.encode("old-secret"));
        let back = state.current(&wifi("Lounge", None)).unwrap();
        assert_eq!(back, wifi("Home", Some("old-secret")));
        assert!(state.has(&back) && state.has(&wifi("Home", None)));
        assert!(!state.has(&wifi("Home", Some("new-secret"))));
    }

    #[test]
    fn risky_wifi_values_are_refused() {
        let mut state = state();
        for (name, password) in [
            ("", None),
            ("a&b", None),
            ("Home", Some("short")),
            ("Home", Some("pässwörd1")),
        ] {
            assert_eq!(
                state.write(&wifi(name, password), ALL),
                Err(ChangeError::Invalid),
                "{name}"
            );
        }
        state.wifi[0].remove("EncrypType");
        assert_eq!(
            state.write(&wifi("Lounge", None), ALL),
            Err(ChangeError::Unreadable)
        );
        state.steering = true;
        assert_eq!(
            state.write(&wifi("Lounge", None), ALL),
            Err(ChangeError::Steering)
        );
    }

    #[test]
    fn wifi_password_is_never_shown() {
        let shown = serde_json::to_string(&state().shown(ALL)).unwrap();
        assert!(!shown.contains("old-secret") && !shown.contains(&BASE64_STANDARD.encode("old-secret")));
    }
}
