use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared::{Antenna, Device, EventKind, Measuring, Notice, Session, Settings, Signal, Snapshot, Spot};
use tokio::sync::watch;

use crate::auth::{LoginError, login};
use crate::fields::LIVE;
use crate::http::Transport;
use crate::notify;
use crate::parse;
use crate::router::{Router, text};
use crate::store::{SAMPLE_EVERY, Store};

const POLL: i64 = 3;
const MAX_POLL: i64 = 60;
const DEVICES_EVERY: i64 = 30;
const LOST_AFTER: u32 = 3;
// modemin kendi arayüzünü sürekli atmayalım
const YIELD_SECONDS: i64 = 300;
const STEADY_SECONDS: i64 = 30;
pub const MEASURE: i64 = 60;
const MIN_SAMPLES: usize = 10;
const QUOTA_LEVELS: [u8; 3] = [80, 95, 100];
const DAY: i64 = 86_400;
const RECENT_EVENTS: u32 = 5;

pub enum Command {
    Login { user: String, password: String },
    Retry,
    Rename { mac: String, name: String },
    Settings(Settings),
    Measure { name: String, antenna: Antenna },
    CancelMeasure,
    Stop,
}

struct Measurement {
    name: String,
    antenna: Antenna,
    started: i64,
    values: Vec<(f32, f32)>,
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub struct Monitor<T> {
    router: Router<T>,
    store: Arc<Store>,
    live: watch::Sender<Snapshot>,
    credentials: Option<(String, String)>,
    signed_in_at: Option<i64>,
    retry_at: i64,
    failures: u32,
    failing_since: i64,
    offline_since: Option<i64>,
    last: Option<Signal>,
    bands: String,
    changing_bands: Option<(String, i64)>,
    sampled_at: i64,
    devices_at: i64,
    pruned_at: i64,
    measurement: Option<Measurement>,
}

impl<T: Transport> Monitor<T> {
    pub fn new(router: Router<T>, store: Arc<Store>, live: watch::Sender<Snapshot>) -> Self {
        Self {
            router,
            store,
            live,
            credentials: None,
            signed_in_at: None,
            retry_at: 0,
            failures: 0,
            failing_since: 0,
            offline_since: None,
            last: None,
            bands: String::new(),
            changing_bands: None,
            sampled_at: 0,
            devices_at: 0,
            pruned_at: 0,
            measurement: None,
        }
    }

    pub fn run(mut self, commands: Receiver<Command>) {
        self.publish_events();
        loop {
            match commands.recv_timeout(self.wait()) {
                Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.tick(now());
        }
        if self.signed_in_at.is_some() {
            let _ = self.router.post("LOGOUT", &[]);
        }
    }

    fn wait(&self) -> Duration {
        let seconds = (POLL << self.failures.min(5)).min(MAX_POLL);
        Duration::from_secs(seconds as u64)
    }

    pub fn handle(&mut self, command: Command) {
        match command {
            Command::Login { user, password } => {
                self.credentials = Some((user, password));
                self.signed_in_at = None;
                self.failures = 0;
                self.retry_at = 0;
                self.show(Session::Connecting, None);
            }
            Command::Retry => {
                self.failures = 0;
                self.retry_at = 0;
            }
            Command::Settings(settings) => {
                let saved = self.store.save_settings(&settings);
                self.report(saved);
                self.live.send_modify(|s| s.settings = settings);
            }
            Command::Measure { name, antenna } => {
                self.measurement = Some(Measurement {
                    name,
                    antenna,
                    started: now(),
                    values: Vec::new(),
                });
                self.show_measurement(now());
            }
            Command::CancelMeasure => {
                self.measurement = None;
                self.show_measurement(now());
            }
            Command::Rename { mac, name } => {
                let result = self.store.rename_device(&mac, &name);
                self.report(result.map(|_| ()));
                self.devices_at = 0;
            }
            Command::Stop => {}
        }
    }

    pub fn tick(&mut self, now: i64) {
        if self.signed_in_at.is_none() && !self.sign_in(now) {
            return;
        }
        match self.router.read(LIVE) {
            Ok(fields) if text(&fields, "loginfo") == "ok" => {
                self.recovered(now);
                self.accept(&fields, now);
            }
            Ok(_) => self.session_lost(now),
            Err(error) => self.failed(error, now),
        }
    }

    fn sign_in(&mut self, now: i64) -> bool {
        let Some((user, password)) = &self.credentials else {
            return false;
        };
        if now < self.retry_at {
            return false;
        }
        match login(&mut self.router, user, password) {
            Ok(attempt) if attempt.ok() => {
                self.signed_in_at = Some(now);
                self.devices_at = 0;
                if let Some(certificate) = self.router.transport.fingerprint() {
                    let saved = self.store.set_meta("certificate", Some(certificate));
                    self.report(saved);
                }
                true
            }
            Ok(attempt) if attempt.busy() => {
                self.retry_at = now + YIELD_SECONDS;
                self.show(Session::Lost, Some(Notice::Busy));
                false
            }
            Ok(attempt) => {
                self.credentials = None;
                let wrong = attempt.code == "3";
                let notice = if wrong {
                    Notice::WrongPassword
                } else {
                    Notice::LoginFailed
                };
                self.show(Session::SignedOut, Some(notice));
                false
            }
            Err(LoginError::Locked(error)) => {
                self.credentials = None;
                self.show(Session::SignedOut, Some(Notice::Locked(error)));
                false
            }
            Err(LoginError::Router(error)) => {
                self.failed(error, now);
                false
            }
        }
    }

    fn session_lost(&mut self, now: i64) {
        let lasted = now - self.signed_in_at.take().unwrap_or(now);
        self.retry_at = if lasted > 2 * YIELD_SECONDS {
            now + 10
        } else {
            now + YIELD_SECONDS
        };
        self.show(Session::Lost, Some(Notice::SessionClosed));
    }

    fn failed(&mut self, error: String, now: i64) {
        if self.failures == 0 {
            self.failing_since = now;
        }
        self.failures += 1;
        if self.failures == LOST_AFTER && self.last.is_some() {
            self.event(now, EventKind::RouterLost);
        }
        self.live.send_modify(|s| s.notice = Some(Notice::Router(error)));
    }

    fn recovered(&mut self, now: i64) {
        if self.failures >= LOST_AFTER && self.last.is_some() {
            self.event(
                now,
                EventKind::RouterBack {
                    seconds: now - self.failing_since,
                },
            );
        }
        self.failures = 0;
    }

    fn accept(&mut self, fields: &crate::router::Fields, now: i64) {
        let signal = parse::signal(fields);
        self.track(&signal, now);
        if now - self.sampled_at >= SAMPLE_EVERY {
            self.sampled_at = now;
            let saved = self.store.save_samples([(now, &signal)]);
            self.report(saved);
        }
        if now - self.pruned_at >= DAY {
            self.pruned_at = now;
            let pruned = self.store.prune(now);
            self.report(pruned);
        }
        self.measure(&signal, now);
        let usage = parse::usage(fields);
        if let Some(usage) = &usage {
            self.check_quota(usage.received + usage.sent, now);
        }
        self.live.send_modify(|s| {
            s.session = Session::Live;
            s.notice = None;
            s.updated = Some(now);
            s.signal = Some(signal.clone());
            s.usage = usage;
            s.firmware = text(fields, "cr_version").into();
            s.open_bands = parse::open_bands(fields);
        });
        self.last = Some(signal);
        if now - self.devices_at >= DEVICES_EVERY {
            self.devices_at = now;
            self.read_devices(now);
        }
    }

    fn read_devices(&mut self, now: i64) {
        let lists = [("lan_station_list", true), ("station_list", false)];
        let mut found: Vec<Device> = Vec::new();
        for (name, cable) in lists {
            match self.router.read(&[name]) {
                Ok(fields) => {
                    for device in parse::devices(&fields, name, cable) {
                        if !found.iter().any(|known| known.mac == device.mac) {
                            found.push(device);
                        }
                    }
                }
                Err(_) => return,
            }
        }
        match self.store.merge_devices(now, &mut found) {
            Ok(fresh) => fresh.into_iter().for_each(|kind| self.event(now, kind)),
            Err(error) => eprintln!("{error}"),
        }
        self.live.send_modify(|s| s.devices = Some(found));
    }

    fn measure(&mut self, signal: &Signal, now: i64) {
        let Some(measurement) = &mut self.measurement else {
            return;
        };
        if let (Some(rsrp), Some(sinr)) = (signal.rsrp, signal.sinr) {
            measurement.values.push((rsrp, sinr));
        }
        let count = measurement.values.len();
        if now - measurement.started >= MEASURE && count >= MIN_SAMPLES {
            let average = |pick: fn(&(f32, f32)) -> f32| {
                measurement.values.iter().map(pick).sum::<f32>() / count as f32
            };
            let spot = Spot {
                id: 0,
                time: now,
                name: measurement.name.clone(),
                antenna: measurement.antenna,
                rsrp: average(|v| v.0),
                sinr: average(|v| v.1),
                samples: count as u32,
                bands: signal.bands(),
            };
            self.measurement = None;
            let saved = self.store.add_spot(&spot);
            self.report(saved);
        }
        self.show_measurement(now);
    }

    fn show_measurement(&self, now: i64) {
        let shown = self.measurement.as_ref().map(|m| Measuring {
            name: m.name.clone(),
            antenna: m.antenna,
            seconds: (now - m.started).min(MEASURE),
            total: MEASURE,
        });
        self.live.send_modify(|s| s.measuring = shown);
    }

    fn check_quota(&mut self, used: u64, now: i64) {
        let quota = u64::from(self.live.borrow().settings.quota_gb.max(1)) * 1_000_000_000;
        let reached = |level: &&u8| used * 100 >= quota * u64::from(**level);
        let level = QUOTA_LEVELS.iter().rfind(reached).copied().unwrap_or(0);
        let known = self.store.meta("quota_level").ok().flatten();
        let known: u8 = known.and_then(|level| level.parse().ok()).unwrap_or(0);
        if level != known {
            let saved = self.store.set_meta("quota_level", Some(&level.to_string()));
            self.report(saved);
        }
        if level > known {
            self.event(now, EventKind::Quota { percent: level });
        }
    }

    fn track(&mut self, next: &Signal, now: i64) {
        let Some(last) = self.last.take() else {
            self.bands = next.bands();
            return;
        };
        match (last.connected, next.connected) {
            (true, false) => {
                self.offline_since = Some(now);
                self.event(now, EventKind::Disconnected);
            }
            (false, true) => {
                if let Some(since) = self.offline_since.take() {
                    self.event(now, EventKind::Connected { seconds: now - since });
                }
            }
            _ => {}
        }
        if let (Some(old), Some(new)) = (last.cell, next.cell)
            && old != new
        {
            self.event(
                now,
                EventKind::CellChanged {
                    from: last.pci(),
                    to: next.pci(),
                },
            );
        }
        self.track_bands(next.bands(), now);
    }

    // bantlar boşta gidip geliyor, oturunca yaz
    fn track_bands(&mut self, bands: String, now: i64) {
        if bands == self.bands || bands.is_empty() {
            self.changing_bands = None;
            return;
        }
        let since = match &self.changing_bands {
            Some((pending, since)) if *pending == bands => *since,
            _ => now,
        };
        if now - since >= STEADY_SECONDS {
            let from = std::mem::replace(&mut self.bands, bands.clone());
            self.changing_bands = None;
            if !from.is_empty() {
                self.event(now, EventKind::BandsChanged { from, to: bands });
            }
        } else {
            self.changing_bands = Some((bands, since));
        }
    }

    fn event(&mut self, now: i64, kind: EventKind) {
        let saved = self.store.add_event(now, &kind);
        self.report(saved);
        self.publish_events();
        let (notify, english) = {
            let live = self.live.borrow();
            (live.settings.notify && !live.demo, live.settings.english)
        };
        if notify && kind.is_urgent() {
            notify::send(kind.text(english));
        }
    }

    fn publish_events(&self) {
        if let Ok(events) = self.store.events(0, RECENT_EVENTS) {
            self.live.send_if_modified(|s| {
                let changed = s.events != events;
                s.events = events;
                changed
            });
        }
    }

    fn show(&self, session: Session, notice: Option<Notice>) {
        self.live.send_modify(|s| {
            s.session = session;
            s.notice = notice;
        });
    }

    fn report(&self, result: Result<(), String>) {
        if let Err(error) = result {
            eprintln!("{error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};
    use shared::Event;

    use super::*;
    use crate::http::Reply;

    struct Fake {
        values: Value,
        down: bool,
        logins: u32,
        result: &'static str,
    }

    impl Transport for Fake {
        fn send(&mut self, method: &str, path: &str, _: &str, body: &str) -> Result<Reply, String> {
            if self.down {
                return Err("yok".into());
            }
            let reply = if method == "POST" {
                self.logins += u32::from(body.contains("LOGIN_MULTI_USER"));
                json!({"result": self.result})
            } else {
                let names = path.split("cmd=").nth(1).unwrap().split('&').next().unwrap();
                let found: Map<_, _> = names
                    .split("%2C")
                    .filter_map(|n| Some((n.to_string(), self.values.get(n)?.clone())))
                    .collect();
                found.into()
            };
            Ok(Reply {
                status: 200,
                cookies: vec![],
                body: reply.to_string().into(),
            })
        }
    }

    fn monitor() -> Monitor<Fake> {
        let mut values: Value = serde_json::from_str(include_str!("../tests/canli.json")).unwrap();
        values["LD"] = "nonce".into();
        values["psw_fail_num_str"] = "5".into();
        let fake = Fake {
            values,
            down: false,
            logins: 0,
            result: "0",
        };
        let live = watch::Sender::new(Snapshot::default());
        let store = Arc::new(Store::memory().unwrap());
        Monitor::new(Router::new(fake, Duration::ZERO), store, live)
    }

    fn signed_in() -> Monitor<Fake> {
        let mut monitor = monitor();
        monitor.handle(Command::Login {
            user: "u".into(),
            password: "p".into(),
        });
        monitor.tick(1000);
        monitor
    }

    fn set(monitor: &mut Monitor<Fake>, name: &str, value: &str) {
        monitor.router.transport.values[name] = value.into();
    }

    fn kinds(monitor: &Monitor<Fake>) -> Vec<EventKind> {
        monitor
            .store
            .events(0, 50)
            .unwrap()
            .into_iter()
            .rev()
            .map(|Event { kind, .. }| kind)
            .collect()
    }

    #[test]
    fn nothing_is_sent_before_the_password_is_given() {
        let mut monitor = monitor();
        monitor.router.transport.down = true;
        monitor.tick(1000);
        assert_eq!(monitor.failures, 0);
    }

    #[test]
    fn live_values_reach_the_snapshot() {
        let monitor = signed_in();
        let snapshot = monitor.live.borrow();
        assert_eq!(snapshot.session, Session::Live);
        assert_eq!(snapshot.signal.as_ref().unwrap().rsrp, Some(-77.0));
        assert_eq!(snapshot.devices, Some(vec![]));
        assert_eq!(monitor.store.history(1000, 5).unwrap().points.len(), 1);
    }

    #[test]
    fn wrong_password_is_not_repeated() {
        let mut monitor = monitor();
        monitor.router.transport.result = "3";
        monitor.handle(Command::Login {
            user: "u".into(),
            password: "p".into(),
        });
        for second in 0..100 {
            monitor.tick(1000 + second * 60);
        }
        assert_eq!(monitor.router.transport.logins, 1);
        assert_eq!(monitor.live.borrow().session, Session::SignedOut);
    }

    #[test]
    fn stock_ui_gets_five_minutes() {
        let mut monitor = signed_in();
        set(&mut monitor, "loginfo", "timeout");
        monitor.tick(1003);
        assert_eq!(monitor.live.borrow().session, Session::Lost);
        set(&mut monitor, "loginfo", "ok");
        monitor.tick(1003 + YIELD_SECONDS - 1);
        assert_eq!(monitor.router.transport.logins, 1);
        monitor.tick(1003 + YIELD_SECONDS);
        assert_eq!(monitor.router.transport.logins, 2);
        assert_eq!(monitor.live.borrow().session, Session::Live);
    }

    #[test]
    fn drop_and_cell_change_are_logged() {
        let mut monitor = signed_in();
        set(&mut monitor, "ppp_status", "ppp_disconnected");
        monitor.tick(1010);
        set(&mut monitor, "ppp_status", "ppp_connected");
        set(&mut monitor, "cell_id", "ABCDEF");
        set(&mut monitor, "Z_PCI", "7");
        monitor.tick(1024);
        assert_eq!(
            kinds(&monitor),
            [
                EventKind::Disconnected,
                EventKind::Connected { seconds: 14 },
                EventKind::CellChanged {
                    from: Some(101),
                    to: Some(7)
                }
            ]
        );
    }

    #[test]
    fn flickering_bands_are_ignored_until_they_settle() {
        let mut monitor = signed_in();
        let full = "202,2,3,1651,20.0;203,2,3,1795,10.0;";
        set(&mut monitor, "lte_ca_scell_info", "");
        monitor.tick(1010);
        set(&mut monitor, "lte_ca_scell_info", full);
        monitor.tick(1030);
        set(&mut monitor, "lte_ca_scell_info", "");
        monitor.tick(1040);
        monitor.tick(1060);
        assert!(kinds(&monitor).is_empty());
        monitor.tick(1070);
        assert_eq!(
            kinds(&monitor),
            [EventKind::BandsChanged {
                from: "B1 + B3 + B3".into(),
                to: "B1".into()
            }]
        );
    }

    #[test]
    fn a_minute_of_samples_becomes_a_spot() {
        let mut monitor = signed_in();
        monitor.handle(Command::Measure {
            name: "pencere".into(),
            antenna: Antenna::Internal,
        });
        let start = monitor.measurement.as_ref().unwrap().started;
        for step in 0..=19 {
            monitor.tick(start + step * 3);
        }
        assert!(monitor.store.spots().unwrap().is_empty());
        assert_eq!(monitor.live.borrow().measuring.as_ref().unwrap().seconds, 57);
        monitor.tick(start + 60);
        let spots = monitor.store.spots().unwrap();
        assert_eq!(
            (spots[0].name.as_str(), spots[0].rsrp, spots[0].samples),
            ("pencere", -77.0, 21)
        );
        assert!(monitor.live.borrow().measuring.is_none());
    }

    #[test]
    fn quota_is_announced_once_per_level() {
        let mut monitor = signed_in();
        monitor.handle(Command::Settings(Settings {
            quota_gb: 500,
            ..Default::default()
        }));
        monitor.tick(1010);
        monitor.tick(1020);
        set(&mut monitor, "monthly_rx_bytes", "460000000000");
        monitor.tick(1030);
        assert_eq!(
            kinds(&monitor),
            [
                EventKind::Quota { percent: 80 },
                EventKind::Quota { percent: 100 }
            ]
        );
        set(&mut monitor, "monthly_rx_bytes", "0");
        monitor.tick(1040);
        assert_eq!(monitor.store.meta("quota_level").unwrap().unwrap(), "0");
    }

    #[test]
    fn unreachable_router_backs_off_and_is_logged_once() {
        let mut monitor = signed_in();
        monitor.router.transport.down = true;
        for second in [1003, 1010, 1020, 1060] {
            monitor.tick(second);
        }
        assert_eq!(monitor.wait(), Duration::from_secs(48));
        assert!(monitor.live.borrow().notice.is_some());
        monitor.router.transport.down = false;
        monitor.tick(1100);
        assert_eq!(
            kinds(&monitor),
            [EventKind::RouterLost, EventKind::RouterBack { seconds: 97 }]
        );
        assert_eq!(monitor.wait(), Duration::from_secs(3));
    }
}
