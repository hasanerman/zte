use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Weak,
    Fair,
    Good,
    Great,
}

pub const RSRP_STEPS: [f32; 5] = [-120.0, -100.0, -90.0, -80.0, -60.0];
pub const SINR_STEPS: [f32; 5] = [-10.0, 0.0, 13.0, 20.0, 30.0];

pub fn quality(value: f32, steps: &[f32; 5]) -> Quality {
    match value {
        v if v >= steps[3] => Quality::Great,
        v if v >= steps[2] => Quality::Good,
        v if v >= steps[1] => Quality::Fair,
        _ => Quality::Weak,
    }
}

pub fn band_frequency(band: u16) -> Option<u16> {
    Some(match band {
        1 => 2100,
        3 => 1800,
        7 | 38 => 2600,
        8 => 900,
        20 => 800,
        28 => 700,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Carrier {
    pub band: u16,
    pub mhz: Option<f32>,
    pub earfcn: Option<u32>,
    pub pci: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub network: String,
    pub operator: String,
    pub connected: bool,
    pub rsrp: Option<f32>,
    pub sinr: Option<f32>,
    pub cell: Option<u32>,
    pub carriers: Vec<Carrier>,
}

impl Signal {
    pub fn bands(&self) -> String {
        let names: Vec<_> = self.carriers.iter().map(|c| format!("B{}", c.band)).collect();
        names.join(" + ")
    }

    pub fn pci(&self) -> Option<u16> {
        self.carriers.first()?.pci
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub received: u64,
    pub sent: u64,
    pub receive_rate: u64,
    pub send_rate: u64,
    pub session_seconds: u64,
    pub reset_day: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Link {
    Cable,
    Wifi24,
    Wifi5,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub mac: String,
    pub name: String,
    pub ip: String,
    pub link: Link,
    pub seconds: Option<u64>,
    pub new: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum EventKind {
    Disconnected,
    Connected { seconds: i64 },
    CellChanged { from: Option<u16>, to: Option<u16> },
    BandsChanged { from: String, to: String },
    RouterLost,
    RouterBack { seconds: i64 },
    NewDevice { name: String },
    Quota { percent: u8 },
    Applied { change: Change },
    Reverted { change: Change },
    Restarted,
}

pub fn duration(seconds: i64, english: bool) -> String {
    let (value, turkish, short) = match seconds {
        s if s < 60 => (s, "sn", "s"),
        s if s < 3600 => (s / 60, "dk", "min"),
        s if s < 172_800 => (s / 3600, "sa", "h"),
        s => (s / 86_400, "gün", "d"),
    };
    format!("{value} {}", if english { short } else { turkish })
}

impl EventKind {
    pub fn is_bad(&self) -> bool {
        matches!(
            self,
            Self::Disconnected | Self::RouterLost | Self::Quota { percent: 95.. }
        )
    }

    pub fn is_urgent(&self) -> bool {
        !matches!(
            self,
            Self::CellChanged { .. } | Self::BandsChanged { .. } | Self::Applied { .. } | Self::Restarted
        )
    }

    pub fn text(&self, english: bool) -> String {
        let t = |turkish, other| if english { other } else { turkish };
        let pci = |pci: &Option<u16>| pci.map_or("?".into(), |pci| pci.to_string());
        match self {
            Self::Disconnected => t("Bağlantı koptu", "Connection dropped").into(),
            Self::Connected { seconds } => {
                let after = duration(*seconds, english);
                format!(
                    "{} {after}",
                    t("Bağlantı geri geldi, kesinti", "Connected again after")
                )
            }
            Self::CellChanged { from, to } => {
                format!(
                    "{}: PCI {} → {}",
                    t("Hücre değişti", "Cell changed"),
                    pci(from),
                    pci(to)
                )
            }
            Self::BandsChanged { from, to } => {
                format!("{}: {from} → {to}", t("Bantlar değişti", "Bands changed"))
            }
            Self::RouterLost => t("Modeme ulaşılamıyor", "Router unreachable").into(),
            Self::RouterBack { seconds } => {
                let after = duration(*seconds, english);
                format!("{} {after}", t("Modem geri geldi, kesinti", "Router back after"))
            }
            Self::NewDevice { name } => {
                let name = if name.is_empty() {
                    t("adsız", "unnamed")
                } else {
                    name
                };
                format!("{}: {name}", t("Yeni cihaz", "New device"))
            }
            Self::Applied { change } => {
                format!(
                    "{}: {}: {}",
                    t("Ayar değişti", "Setting changed"),
                    change.title(english),
                    change.value(english)
                )
            }
            Self::Reverted { change } => {
                format!(
                    "{}: {}: {}",
                    t("Ayar geri alındı", "Setting reverted"),
                    change.title(english),
                    change.value(english)
                )
            }
            Self::Restarted => t(
                "Modem panelden yeniden başlatıldı",
                "Router restarted from the panel",
            )
            .into(),
            Self::Quota { percent } if english => format!("{percent}% of the monthly quota is used"),
            Self::Quota { percent } => format!("Aylık kotanın %{percent} kadarı kullanıldı"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub time: i64,
    pub kind: EventKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Session {
    #[default]
    SignedOut,
    Connecting,
    Live,
    Lost,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Notice {
    WrongPassword,
    LoginFailed,
    Locked(String),
    Busy,
    SessionClosed,
    Restarting,
    Router(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    Auto,
    Lte,
    Wcdma,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wifi {
    pub chip: u8,
    pub name: String,
    pub hidden: bool,
    pub on: bool,
    pub protected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Modem {
    pub mode: Option<Mode>,
    pub bands: Vec<u16>,
    pub allowed_bands: Vec<u16>,
    pub steering: bool,
    pub wifi: Vec<Wifi>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Change {
    Mode(Mode),
    Bands(Vec<u16>),
    Wifi {
        chip: u8,
        name: String,
        hidden: bool,
        password: Option<String>,
    },
    WifiPower {
        chip: u8,
        on: bool,
    },
}

impl Change {
    pub fn is_wifi(&self) -> bool {
        matches!(self, Self::Wifi { .. } | Self::WifiPower { .. })
    }

    pub fn without_password(&self) -> Self {
        match self.clone() {
            Self::Wifi {
                chip, name, hidden, ..
            } => Self::Wifi {
                chip,
                name,
                hidden,
                password: None,
            },
            other => other,
        }
    }

    pub fn title(&self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Mode(_), false) => "Şebeke modu",
            (Self::Mode(_), true) => "Network mode",
            (Self::Bands(_), false) => "Bantlar",
            (Self::Bands(_), true) => "Bands",
            (Self::Wifi { chip: 0, .. } | Self::WifiPower { chip: 0, .. }, _) => "Wi-Fi 2.4 GHz",
            _ => "Wi-Fi 5 GHz",
        }
    }

    pub fn value(&self, english: bool) -> String {
        let t = |turkish: &'static str, other: &'static str| if english { other } else { turkish };
        match self {
            Self::Mode(Mode::Auto) => t("Otomatik", "Automatic").into(),
            Self::Mode(Mode::Lte) => t("Yalnızca 4G", "4G only").into(),
            Self::Mode(Mode::Wcdma) => t("Yalnızca 3G", "3G only").into(),
            Self::Bands(bands) => bands
                .iter()
                .map(|band| format!("B{band}"))
                .collect::<Vec<_>>()
                .join(" "),
            Self::Wifi { name, hidden, .. } if *hidden => format!("{name} ({})", t("gizli", "hidden")),
            Self::Wifi { name, .. } => name.clone(),
            Self::WifiPower { on: true, .. } => t("Açık", "On").into(),
            Self::WifiPower { on: false, .. } => t("Kapalı", "Off").into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ChangeError {
    SignedOut,
    Waiting,
    Unreadable,
    Stale,
    Same,
    Invalid,
    Steering,
    Refused,
    Router(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Outcome {
    Kept,
    Reverted,
    TimedOut,
    NoConnection,
    NotApplied,
    Interrupted,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub from: Change,
    pub to: Change,
    pub until: i64,
    pub applied: bool,
    pub reverting: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub number: String,
    pub time: String,
    pub unread: bool,
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Antenna {
    #[default]
    Unspecified,
    Internal,
    External,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measuring {
    pub name: String,
    pub antenna: Antenna,
    pub seconds: i64,
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub id: i64,
    pub time: i64,
    pub name: String,
    pub antenna: Antenna,
    pub rsrp: f32,
    pub sinr: f32,
    pub samples: u32,
    pub bands: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Phase {
    Latency,
    Download,
    Upload,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Testing {
    pub phase: Phase,
    pub mbps: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TestError {
    Limited,
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Speed {
    pub time: i64,
    pub scheduled: bool,
    pub down: f32,
    pub up: f32,
    pub idle_ms: Option<f32>,
    pub down_ms: Option<f32>,
    pub up_ms: Option<f32>,
    pub used: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hour {
    pub time: i64,
    pub rsrp: Option<f32>,
    pub sinr: Option<f32>,
    pub ping: Option<f32>,
    pub loss: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub quota_gb: u32,
    pub notify: bool,
    pub english: bool,
    pub speed_hours: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            quota_gb: 1000,
            notify: false,
            english: false,
            speed_hours: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub demo: bool,
    pub session: Session,
    pub notice: Option<Notice>,
    pub updated: Option<i64>,
    pub signal: Option<Signal>,
    pub usage: Option<Usage>,
    pub open_bands: Vec<u16>,
    pub devices: Option<Vec<Device>>,
    pub events: Vec<Event>,
    pub pings: Vec<Option<f32>>,
    pub ping_target: Option<String>,
    pub settings: Settings,
    pub firmware: String,
    pub measuring: Option<Measuring>,
    pub testing: Option<Testing>,
    pub test_error: Option<TestError>,
    pub lan: Option<String>,
    pub modem: Option<Modem>,
    pub pending: Option<Pending>,
    pub outcome: Option<Outcome>,
    pub undo: Option<Change>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub time: i64,
    pub rsrp: Option<f32>,
    pub sinr: Option<f32>,
    pub bands: String,
    pub pci: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    pub from: i64,
    pub to: i64,
    pub step: i64,
    pub points: Vec<Point>,
    pub events: Vec<Event>,
}

#[derive(Serialize, Deserialize)]
pub struct Login {
    pub user: String,
    pub password: String,
}

#[derive(Serialize, Deserialize)]
pub struct Rename {
    pub mac: String,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
pub struct Measure {
    pub name: String,
    pub antenna: Antenna,
}

#[derive(Serialize, Deserialize)]
pub struct Remove {
    pub id: i64,
}

#[derive(Serialize, Deserialize)]
pub struct Unlock {
    pub password: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_changes_at_the_steps() {
        assert_eq!(quality(-77.0, &RSRP_STEPS), Quality::Great);
        assert_eq!(quality(-80.1, &RSRP_STEPS), Quality::Good);
        assert_eq!(quality(-101.0, &RSRP_STEPS), Quality::Weak);
        assert_eq!(quality(13.0, &SINR_STEPS), Quality::Good);
        assert_eq!(quality(12.9, &SINR_STEPS), Quality::Fair);
    }
}
