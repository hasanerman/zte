use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shared::{
    Antenna, Change, ChangeError, Device, EventKind, Measuring, Message, Notice, Outcome, Pending, Session,
    Settings, Signal, Snapshot, Spot,
};
use tokio::sync::{oneshot, watch};

use crate::auth::{LoginError, login};
use crate::change::State;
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
// don't keep kicking out the router's own page
const YIELD_SECONDS: i64 = 300;
const STEADY_SECONDS: i64 = 30;
pub const MEASURE: i64 = 60;
const MIN_SAMPLES: usize = 10;
const QUOTA_LEVELS: [u8; 3] = [80, 95, 100];
const MODEM_EVERY: i64 = 300;
pub const KEEP_WITHIN: i64 = 180;
const APPLY_WITHIN: i64 = 30;
const OFFLINE_LIMIT: i64 = 90;
const RESTART_SECONDS: i64 = 60;
const PENDING: &str = "pending_change";
const ORIGINAL: &str = "original_bands";
const DAY: i64 = 86_400;
const RECENT_EVENTS: u32 = 5;

pub enum Command {
    Login { user: String, password: String },
    Retry,
    Rename { mac: String, name: String },
    Settings(Settings),
    Measure { name: String, antenna: Antenna },
    CancelMeasure,
    Change { change: Change, reply: Answer<()> },
    Keep(Answer<()>),
    Revert(Answer<()>),
    Undo(Answer<()>),
    Restart(Answer<()>),
    Messages(Answer<Vec<Message>>),
    Stop,
}

pub type Answer<T> = oneshot::Sender<Result<T, ChangeError>>;

struct Attempt {
    from: Change,
    to: Change,
    started: i64,
    was_connected: bool,
    connected_at: i64,
    applied: bool,
    reverting: Option<Outcome>,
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
    modem_at: i64,
    attempt: Option<Attempt>,
    undo: Option<Change>,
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
            modem_at: 0,
            attempt: None,
            undo: None,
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
        if self.attempt.is_some() {
            self.revert(Outcome::Interrupted, now());
            if self.attempt.is_some() {
                eprintln!("could not revert the last router setting, check it on the router's own page");
            }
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
            Command::Change { change, reply } => {
                let _ = reply.send(self.change(change, now()));
            }
            Command::Keep(reply) => {
                let _ = reply.send(self.keep(now()));
            }
            Command::Revert(reply) => {
                let done = match self.attempt {
                    Some(_) => {
                        self.revert(Outcome::Reverted, now());
                        Ok(())
                    }
                    None => Err(ChangeError::Stale),
                };
                let _ = reply.send(done);
            }
            Command::Undo(reply) => {
                let done = match self.undo.clone() {
                    Some(change) => self.change(change, now()),
                    None => Err(ChangeError::Stale),
                };
                let _ = reply.send(done);
            }
            Command::Restart(reply) => {
                let _ = reply.send(self.restart(now()));
            }
            Command::Messages(reply) => {
                let _ = reply.send(self.messages());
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
                self.modem_at = 0;
                self.resume(now);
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
        self.retry_at = if lasted > 2 * YIELD_SECONDS || self.attempt.is_some() {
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
        let connected = signal.connected;
        self.last = Some(signal);
        self.follow(connected, now);
        if now - self.modem_at >= MODEM_EVERY
            && let Ok(state) = State::read(&mut self.router)
        {
            self.show_modem(&state, now);
        }
        if now - self.devices_at >= DEVICES_EVERY {
            self.devices_at = now;
            self.read_devices(now);
        }
    }

    fn original_bands(&self, mask: u64) -> u64 {
        let saved = self
            .store
            .meta(ORIGINAL)
            .ok()
            .flatten()
            .and_then(|mask| mask.parse().ok());
        let original = saved.unwrap_or(0) | mask;
        if saved != Some(original) && mask != 0 {
            let done = self.store.set_meta(ORIGINAL, Some(&original.to_string()));
            self.report(done);
        }
        original
    }

    fn show_modem(&mut self, state: &State, now: i64) {
        self.modem_at = now;
        let modem = state.shown(self.original_bands(state.mask()));
        self.live.send_modify(|s| s.modem = Some(modem));
    }

    fn show_change(&self) {
        let pending = self.attempt.as_ref().map(|attempt| Pending {
            from: attempt.from.without_password(),
            to: attempt.to.without_password(),
            until: attempt.started + KEEP_WITHIN,
            applied: attempt.applied,
            reverting: attempt.reverting.is_some(),
        });
        let undo = self.undo.as_ref().map(Change::without_password);
        self.live.send_modify(|s| {
            s.pending = pending;
            s.undo = undo;
        });
    }

    fn change(&mut self, change: Change, now: i64) -> Result<(), ChangeError> {
        if self.signed_in_at.is_none() {
            return Err(ChangeError::SignedOut);
        }
        if self.attempt.is_some() {
            return Err(ChangeError::Waiting);
        }
        let state = State::read(&mut self.router).map_err(ChangeError::Router)?;
        let seen = self.live.borrow().modem.clone();
        self.show_modem(&state, now);
        if seen != self.live.borrow().modem {
            return Err(ChangeError::Stale);
        }
        if state.has(&change) {
            return Err(ChangeError::Same);
        }
        let from = state.current(&change)?;
        let original = self.original_bands(state.mask());
        // don't start what can't be undone
        state.write(&from, original)?;
        let (name, fields) = state.write(&change, original)?;
        if !matches!(from, Change::Wifi { .. }) {
            let saved = serde_json::to_string(&from).map_err(|e| e.to_string());
            let saved = saved.and_then(|from| self.store.set_meta(PENDING, Some(&from)));
            saved.map_err(ChangeError::Router)?;
        }
        let was_connected = self.last.as_ref().is_some_and(|signal| signal.connected);
        // may have worked even without a reply, keep watching
        if let Ok(reply) = self.router.post(name, &fields)
            && text(&reply, "result") != "success"
        {
            let cleared = self.store.set_meta(PENDING, None);
            self.report(cleared);
            return Err(ChangeError::Refused);
        }
        self.attempt = Some(Attempt {
            from,
            to: change,
            started: now,
            was_connected,
            connected_at: now,
            applied: false,
            reverting: None,
        });
        self.live.send_modify(|s| s.outcome = None);
        self.show_change();
        Ok(())
    }

    fn follow(&mut self, connected: bool, now: i64) {
        let Some(attempt) = &mut self.attempt else {
            return;
        };
        if connected {
            attempt.connected_at = now;
        }
        if !attempt.applied
            && attempt.reverting.is_none()
            && let Ok(state) = State::read(&mut self.router)
        {
            attempt.applied = state.has(&attempt.to);
            self.show_modem(&state, now);
        }
        let Some(attempt) = &self.attempt else {
            return;
        };
        let elapsed = now - attempt.started;
        let reason = if attempt.reverting.is_some() {
            attempt.reverting
        } else if !attempt.applied && elapsed >= APPLY_WITHIN {
            Some(Outcome::NotApplied)
        } else if attempt.was_connected && now - attempt.connected_at >= OFFLINE_LIMIT {
            Some(Outcome::NoConnection)
        } else {
            (elapsed >= KEEP_WITHIN).then_some(Outcome::TimedOut)
        };
        match reason {
            Some(reason) => self.revert(reason, now),
            None => self.show_change(),
        }
    }

    fn keep(&mut self, now: i64) -> Result<(), ChangeError> {
        let ready = |attempt: &mut Attempt| attempt.applied && attempt.reverting.is_none();
        let attempt = self.attempt.take_if(ready).ok_or(ChangeError::Stale)?;
        self.event(
            now,
            EventKind::Applied {
                change: attempt.to.without_password(),
            },
        );
        self.undo = Some(attempt.from);
        self.finish(Outcome::Kept);
        Ok(())
    }

    fn revert(&mut self, reason: Outcome, now: i64) {
        let Some(attempt) = &mut self.attempt else {
            return;
        };
        attempt.reverting = Some(reason);
        let from = attempt.from.clone();
        match self.put_back(&from, now) {
            Ok(changed) => {
                self.attempt = None;
                if changed {
                    self.event(
                        now,
                        EventKind::Reverted {
                            change: from.without_password(),
                        },
                    );
                }
                self.finish(reason);
            }
            // tries again next round
            Err(error) => {
                eprintln!("could not revert the setting: {error:?}");
                self.show_change();
            }
        }
    }

    fn put_back(&mut self, from: &Change, now: i64) -> Result<bool, ChangeError> {
        let state = State::read(&mut self.router).map_err(ChangeError::Router)?;
        if state.has(from) {
            self.show_modem(&state, now);
            return Ok(false);
        }
        let (name, fields) = state.write(from, self.original_bands(state.mask()))?;
        let reply = self.router.post(name, &fields).map_err(ChangeError::Router)?;
        if text(&reply, "result") != "success" {
            return Err(ChangeError::Refused);
        }
        let state = State::read(&mut self.router).map_err(ChangeError::Router)?;
        self.show_modem(&state, now);
        if state.has(from) {
            Ok(true)
        } else {
            Err(ChangeError::Stale)
        }
    }

    fn finish(&mut self, outcome: Outcome) {
        let cleared = self.store.set_meta(PENDING, None);
        self.report(cleared);
        self.live.send_modify(|s| s.outcome = Some(outcome));
        self.show_change();
    }

    // go back if the program stopped midway
    fn resume(&mut self, now: i64) {
        let saved = self.store.meta(PENDING).ok().flatten();
        if self.attempt.is_none()
            && let Some(from) = saved.and_then(|saved| serde_json::from_str::<Change>(&saved).ok())
        {
            self.attempt = Some(Attempt {
                to: from.clone(),
                from,
                started: now,
                was_connected: false,
                connected_at: now,
                applied: false,
                reverting: Some(Outcome::Interrupted),
            });
        }
    }

    fn restart(&mut self, now: i64) -> Result<(), ChangeError> {
        if self.signed_in_at.is_none() {
            return Err(ChangeError::SignedOut);
        }
        if self.attempt.is_some() {
            return Err(ChangeError::Waiting);
        }
        let reply = self
            .router
            .post("REBOOT_DEVICE", &[])
            .map_err(ChangeError::Router)?;
        if text(&reply, "result") != "success" {
            return Err(ChangeError::Refused);
        }
        self.event(now, EventKind::Restarted);
        self.signed_in_at = None;
        self.retry_at = now + RESTART_SECONDS;
        self.show(Session::Lost, Some(Notice::Restarting));
        Ok(())
    }

    fn messages(&mut self) -> Result<Vec<Message>, ChangeError> {
        if self.signed_in_at.is_none() {
            return Err(ChangeError::SignedOut);
        }
        let fields = self.router.messages().map_err(ChangeError::Router)?;
        parse::messages(&fields).ok_or(ChangeError::Unreadable)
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

    // bands come and go when idle, wait until they settle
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
    use shared::{Event, Mode};

    use super::*;
    use crate::http::Reply;

    struct Fake {
        values: Value,
        down: bool,
        logins: u32,
        result: &'static str,
        stubborn: bool,
        writes: Vec<String>,
    }

    impl Transport for Fake {
        fn send(&mut self, method: &str, path: &str, _: &str, body: &str) -> Result<Reply, String> {
            if self.down {
                return Err("down".into());
            }
            let reply = if method == "POST" {
                let form = crate::router::decode(body);
                self.logins += u32::from(form["goformId"] == "LOGIN_MULTI_USER");
                let login = form["goformId"].starts_with("LOG");
                if !login {
                    self.writes.push(form["goformId"].clone());
                }
                for (from, to) in [
                    ("BearerPreference", "net_select"),
                    ("lte_band_mask", "lte_band_lock"),
                ] {
                    if let Some(value) = form.get(from).filter(|_| !self.stubborn) {
                        self.values[to] = value.as_str().into();
                    }
                }
                if form["goformId"] == "setAccessPointInfo" {
                    for (name, value) in form.iter().filter(|(name, _)| name.as_str() != "goformId") {
                        self.values["queryAccessPointInfo"][0][name] = value.as_str().into();
                    }
                }
                json!({"result": if login { self.result } else { "success" }})
            } else {
                let names = path.split("cmd=").nth(1).unwrap().split('&').next().unwrap();
                let found: Map<_, _> = names
                    .split("%2C")
                    .filter_map(|n| Some((n.to_string(), self.values.get(n)?.clone())))
                    .collect();
                if names == "queryAccessPointInfo" {
                    json!({"ResponseList": self.values["queryAccessPointInfo"]})
                } else {
                    found.into()
                }
            };
            Ok(Reply {
                status: 200,
                cookies: vec![],
                body: reply.to_string().into(),
            })
        }
    }

    fn monitor() -> Monitor<Fake> {
        let mut values: Value = serde_json::from_str(include_str!("../tests/live.json")).unwrap();
        values["LD"] = "nonce".into();
        values["net_select"] = "NETWORK_auto".into();
        values["queryAccessPointInfo"] = json!([{"ChipIndex": "0", "AccessPointIndex": "0",
            "AccessPointSwitchStatus": "1", "SSID": "Home", "AuthMode": "WPA2PSK", "EncrypType": "CCMP",
            "Password": "b2xkLXNlY3JldA==", "ApIsolate": "0", "ApBroadcastDisabled": "0"}]);
        values["psw_fail_num_str"] = "5".into();
        let fake = Fake {
            values,
            down: false,
            logins: 0,
            result: "0",
            stubborn: false,
            writes: Vec::new(),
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

    const LTE: Change = Change::Mode(Mode::Lte);

    fn mode(monitor: &Monitor<Fake>) -> &str {
        monitor.router.transport.values["net_select"].as_str().unwrap()
    }

    fn outcome(monitor: &Monitor<Fake>) -> Option<Outcome> {
        monitor.live.borrow().outcome
    }

    #[test]
    fn a_kept_change_stays_and_can_be_undone() {
        let mut monitor = signed_in();
        monitor.change(LTE, 1010).unwrap();
        assert_eq!(monitor.keep(1010), Err(ChangeError::Stale));
        assert_eq!(monitor.change(LTE, 1010), Err(ChangeError::Waiting));
        monitor.tick(1013);
        monitor.keep(1020).unwrap();
        monitor.tick(2000);
        assert_eq!(
            (mode(&monitor), outcome(&monitor)),
            ("Only_LTE", Some(Outcome::Kept))
        );
        assert_eq!(monitor.change(LTE, 2000), Err(ChangeError::Same));
        assert_eq!(monitor.live.borrow().undo, Some(Change::Mode(Mode::Auto)));
        assert_eq!(monitor.store.meta(PENDING).unwrap(), None);
    }

    #[test]
    fn a_change_nobody_keeps_is_reverted() {
        let mut monitor = signed_in();
        monitor.change(Change::Bands(vec![3]), 1010).unwrap();
        monitor.tick(1010 + KEEP_WITHIN - 1);
        assert_eq!(monitor.router.transport.values["lte_band_lock"], "0x4");
        monitor.tick(1010 + KEEP_WITHIN);
        assert_eq!(monitor.router.transport.values["lte_band_lock"], "0x20000800C5");
        assert_eq!(outcome(&monitor), Some(Outcome::TimedOut));
        assert_eq!(
            monitor.live.borrow().modem.as_ref().unwrap().allowed_bands.len(),
            6
        );
    }

    #[test]
    fn losing_the_internet_reverts_early() {
        let mut monitor = signed_in();
        monitor.change(LTE, 1010).unwrap();
        set(&mut monitor, "ppp_status", "ppp_disconnected");
        monitor.tick(1013);
        monitor.tick(1099);
        assert_eq!(mode(&monitor), "Only_LTE");
        monitor.tick(1100);
        assert_eq!(
            (mode(&monitor), outcome(&monitor)),
            ("NETWORK_auto", Some(Outcome::NoConnection))
        );
    }

    #[test]
    fn a_change_the_router_ignores_is_reported() {
        let mut monitor = signed_in();
        monitor.router.transport.stubborn = true;
        monitor.change(LTE, 1010).unwrap();
        monitor.tick(1040);
        assert_eq!(outcome(&monitor), Some(Outcome::NotApplied));
        assert_eq!(monitor.router.transport.writes, ["SET_BEARER_PREFERENCE"]);
        assert!(
            !kinds(&monitor)
                .iter()
                .any(|kind| matches!(kind, EventKind::Reverted { .. }))
        );
    }

    #[test]
    fn revert_waits_for_an_unreachable_router() {
        let mut monitor = signed_in();
        monitor.change(LTE, 1010).unwrap();
        monitor.router.transport.down = true;
        monitor.revert(Outcome::Reverted, 1020);
        assert!(monitor.live.borrow().pending.as_ref().unwrap().reverting);
        monitor.router.transport.down = false;
        monitor.tick(1030);
        assert_eq!(
            (mode(&monitor), outcome(&monitor)),
            ("NETWORK_auto", Some(Outcome::Reverted))
        );
    }

    #[test]
    fn a_closed_session_does_not_block_the_revert() {
        let mut monitor = signed_in();
        monitor.change(LTE, 1010).unwrap();
        set(&mut monitor, "loginfo", "timeout");
        monitor.tick(1013);
        set(&mut monitor, "loginfo", "ok");
        monitor.tick(1200);
        assert_eq!(mode(&monitor), "NETWORK_auto");
    }

    #[test]
    fn an_interrupted_change_is_reverted_at_the_next_start() {
        let mut first = signed_in();
        first.change(LTE, 1010).unwrap();
        let mut second = signed_in();
        second.signed_in_at = None;
        second.store = first.store.clone();
        set(&mut second, "net_select", "Only_LTE");
        second.tick(5000);
        assert_eq!(
            (mode(&second), outcome(&second)),
            ("NETWORK_auto", Some(Outcome::Interrupted))
        );
        assert_eq!(second.store.meta(PENDING).unwrap(), None);
    }

    #[test]
    fn wifi_password_stays_out_of_the_database_and_the_page() {
        let mut monitor = signed_in();
        let password = Some("new-secret".to_string());
        let change = Change::Wifi {
            chip: 0,
            name: "Lounge".into(),
            hidden: false,
            password,
        };
        monitor.change(change, 1010).unwrap();
        assert_eq!(monitor.store.meta(PENDING).unwrap(), None);
        monitor.tick(1013);
        monitor.keep(1014).unwrap();
        let page = serde_json::to_string(&*monitor.live.borrow()).unwrap();
        assert!(page.contains("Lounge") && !page.contains("secret") && !page.contains("b2xk"));
        assert!(!format!("{:?}", kinds(&monitor)).contains("secret"));
        let undo = monitor.undo.clone().unwrap();
        monitor.change(undo, 1020).unwrap();
        assert_eq!(
            monitor.router.transport.values["queryAccessPointInfo"][0]["Password"],
            "b2xkLXNlY3JldA=="
        );
    }

    #[test]
    fn a_change_made_elsewhere_stops_ours() {
        let mut monitor = signed_in();
        set(&mut monitor, "net_select", "Only_WCDMA");
        assert_eq!(monitor.change(LTE, 1010), Err(ChangeError::Stale));
        assert!(monitor.router.transport.writes.is_empty());
    }

    #[test]
    fn restart_waits_before_signing_in_again() {
        let mut monitor = signed_in();
        monitor.restart(1010).unwrap();
        assert_eq!(monitor.router.transport.writes, ["REBOOT_DEVICE"]);
        monitor.tick(1030);
        assert_eq!(monitor.router.transport.logins, 1);
        monitor.tick(1070);
        assert_eq!(monitor.live.borrow().session, Session::Live);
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
