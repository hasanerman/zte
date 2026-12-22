use js_sys::Date;
use leptos::prelude::*;
use leptos::task::spawn_local;
use shared::{Link, Quality, Settings, Snapshot};
use wasm_bindgen::JsValue;

use crate::net;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Overview,
    Aim,
    Speed,
    History,
    Devices,
    Sms,
    Modem,
    Settings,
}

#[derive(Clone, Copy)]
pub struct Ui {
    pub english: RwSignal<bool>,
    pub dark: RwSignal<bool>,
    pub page: RwSignal<Page>,
    pub live: RwSignal<Snapshot>,
    pub loaded: RwSignal<bool>,
    pub offline: RwSignal<bool>,
    pub locked: RwSignal<bool>,
    pub now: RwSignal<i64>,
}

pub fn use_ui() -> Ui {
    expect_context()
}

pub fn now() -> i64 {
    (Date::now() / 1000.0) as i64
}

pub fn date(time: i64) -> Date {
    Date::new(&JsValue::from_f64(time as f64 * 1000.0))
}

const MONTHS: [(&str, &str); 12] = [
    ("Oca", "Jan"),
    ("Şub", "Feb"),
    ("Mar", "Mar"),
    ("Nis", "Apr"),
    ("May", "May"),
    ("Haz", "Jun"),
    ("Tem", "Jul"),
    ("Ağu", "Aug"),
    ("Eyl", "Sep"),
    ("Eki", "Oct"),
    ("Kas", "Nov"),
    ("Ara", "Dec"),
];

impl Ui {
    pub fn t(self, turkish: &'static str, english: &'static str) -> &'static str {
        if self.english.get() { english } else { turkish }
    }

    pub fn slice<T: Clone + PartialEq + Send + Sync + 'static>(
        self,
        pick: impl Fn(&Snapshot) -> T + Send + Sync + 'static,
    ) -> Memo<T> {
        Memo::new(move |_| self.live.with(&pick))
    }

    pub fn number(self, value: f64, decimals: usize) -> String {
        let text = format!("{value:.decimals$}");
        if self.english.get() {
            text
        } else {
            text.replace('.', ",")
        }
    }

    pub fn percent(self, value: f64, decimals: usize) -> String {
        let text = self.number(value, decimals);
        if self.english.get() {
            format!("{text}%")
        } else {
            format!("%{text}")
        }
    }

    pub fn bytes(self, bytes: f64) -> String {
        let gigabytes = bytes / 1e9;
        self.number(gigabytes, if gigabytes < 100.0 { 1 } else { 0 }) + " GB"
    }

    pub fn rate(self, bytes: u64) -> String {
        let megabits = bytes as f64 * 8.0 / 1e6;
        self.number(megabits, if megabits < 10.0 { 1 } else { 0 }) + " Mb/s"
    }

    pub fn duration(self, seconds: i64) -> String {
        shared::duration(seconds, self.english.get())
    }

    pub fn save(self, mut settings: Settings) {
        settings.english = self.english.get_untracked();
        spawn_local(async move {
            net::post("/api/settings", &settings).await;
        });
    }

    pub fn day(self, time: i64) -> String {
        let date = date(time);
        let (turkish, english) = MONTHS[date.get_month() as usize % 12];
        format!("{} {}", date.get_date(), self.t(turkish, english))
    }

    pub fn clock(self, time: i64) -> String {
        let date = date(time);
        format!("{:02}:{:02}", date.get_hours(), date.get_minutes())
    }

    pub fn moment(self, time: i64) -> String {
        let today = date(self.now.get()).to_date_string() == date(time).to_date_string();
        if today {
            self.clock(time)
        } else {
            format!("{} {}", self.day(time), self.clock(time))
        }
    }

    pub fn quality(self, quality: Quality) -> (&'static str, &'static str) {
        match quality {
            Quality::Great => (self.t("Çok iyi", "Very good"), "good"),
            Quality::Good => (self.t("İyi", "Good"), "good"),
            Quality::Fair => (self.t("Orta", "Fair"), "warn"),
            Quality::Weak => (self.t("Zayıf", "Weak"), "bad"),
        }
    }

    pub fn link(self, link: Link) -> &'static str {
        match link {
            Link::Cable => self.t("Kablo", "Cable"),
            Link::Wifi24 => self.t("2,4 GHz", "2.4 GHz"),
            Link::Wifi5 => "5 GHz",
        }
    }

    pub fn device_name(self, name: &str) -> String {
        if name.is_empty() {
            self.t("Adsız cihaz", "Unnamed device").into()
        } else {
            name.into()
        }
    }
}
