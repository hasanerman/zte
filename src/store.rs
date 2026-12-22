use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, params};
use shared::{Antenna, Device, Event, EventKind, History, Hour, Point, Settings, Signal, Speed, Spot};

const DAY: i64 = 86_400;
const KEEP: i64 = 90 * DAY;
const MAX_POINTS: i64 = 360;
pub const SAMPLE_EVERY: i64 = 10;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS samples (
        time INTEGER PRIMARY KEY, rsrp REAL, sinr REAL, bands TEXT NOT NULL, pci INTEGER);
    CREATE TABLE IF NOT EXISTS events (time INTEGER NOT NULL, body TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS events_time ON events (time);
    CREATE TABLE IF NOT EXISTS devices (
        mac TEXT PRIMARY KEY, name TEXT, first_seen INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS pings (
        time INTEGER PRIMARY KEY, ms REAL, lost INTEGER NOT NULL, count INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS spots (
        id INTEGER PRIMARY KEY, time INTEGER NOT NULL, name TEXT NOT NULL, antenna INTEGER NOT NULL,
        rsrp REAL NOT NULL, sinr REAL NOT NULL, samples INTEGER NOT NULL, bands TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS speeds (time INTEGER NOT NULL, body TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

pub struct Store(Mutex<Connection>);

type Result<T> = std::result::Result<T, String>;

fn fail(error: rusqlite::Error) -> String {
    format!("veritabanı: {error}")
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path).map_err(fail)?;
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
            .map_err(fail)?;
        Self::prepare(db)
    }

    pub fn memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory().map_err(fail)?)
    }

    fn prepare(db: Connection) -> Result<Self> {
        db.execute_batch(SCHEMA).map_err(fail)?;
        Ok(Self(Mutex::new(db)))
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn save_samples<'a>(&self, samples: impl IntoIterator<Item = (i64, &'a Signal)>) -> Result<()> {
        let mut db = self.db();
        let batch = db.transaction().map_err(fail)?;
        for (time, signal) in samples {
            batch
                .prepare_cached("INSERT OR REPLACE INTO samples VALUES (?, ?, ?, ?, ?)")
                .and_then(|mut q| {
                    q.execute(params![
                        time,
                        signal.rsrp,
                        signal.sinr,
                        signal.bands(),
                        signal.pci()
                    ])
                })
                .map_err(fail)?;
        }
        batch.commit().map_err(fail)
    }

    pub fn prune(&self, now: i64) -> Result<()> {
        let db = self.db();
        for table in ["samples", "events", "pings"] {
            db.execute(&format!("DELETE FROM {table} WHERE time < ?"), [now - KEEP])
                .map_err(fail)?;
        }
        Ok(())
    }

    pub fn add_event(&self, time: i64, kind: &EventKind) -> Result<()> {
        let body = serde_json::to_string(kind).map_err(|e| e.to_string())?;
        self.db()
            .execute("INSERT INTO events VALUES (?, ?)", params![time, body])
            .map_err(fail)?;
        Ok(())
    }

    pub fn events(&self, from: i64, limit: u32) -> Result<Vec<Event>> {
        let db = self.db();
        let mut query = db
            .prepare_cached(
                "SELECT time, body FROM events WHERE time >= ? ORDER BY time DESC, rowid DESC LIMIT ?",
            )
            .map_err(fail)?;
        let rows = query
            .query_map(params![from, limit], |row| {
                Ok((row.get(0)?, row.get::<_, String>(1)?))
            })
            .map_err(fail)?;
        let mut events = Vec::new();
        for row in rows {
            let (time, body) = row.map_err(fail)?;
            if let Ok(kind) = serde_json::from_str(&body) {
                events.push(Event { time, kind });
            }
        }
        Ok(events)
    }

    pub fn history(&self, now: i64, minutes: i64) -> Result<History> {
        let from = now - minutes * 60;
        let step = (minutes * 60 / MAX_POINTS).max(SAMPLE_EVERY);
        let points = {
            let db = self.db();
            let mut query = db
                .prepare_cached(
                    "SELECT max(time), avg(rsrp), avg(sinr), bands, pci FROM samples
                     WHERE time BETWEEN ? AND ? GROUP BY time / ? ORDER BY 1",
                )
                .map_err(fail)?;
            let rows = query
                .query_map(params![from, now, step], |row| {
                    Ok(Point {
                        time: row.get(0)?,
                        rsrp: row.get(1)?,
                        sinr: row.get(2)?,
                        bands: row.get(3)?,
                        pci: row.get(4)?,
                    })
                })
                .map_err(fail)?;
            rows.collect::<std::result::Result<_, _>>().map_err(fail)?
        };
        Ok(History {
            from,
            to: now,
            step,
            points,
            events: self.events(from, 200)?,
        })
    }

    pub fn csv(&self, now: i64, minutes: i64) -> Result<String> {
        let db = self.db();
        let mut query = db
            .prepare(
                "SELECT strftime('%Y-%m-%dT%H:%M:%SZ', time, 'unixepoch'), rsrp, sinr, bands, pci
                 FROM samples WHERE time BETWEEN ? AND ? ORDER BY time",
            )
            .map_err(fail)?;
        let mut rows = query.query(params![now - minutes * 60, now]).map_err(fail)?;
        let mut out = String::from("time_utc,rsrp_dbm,sinr_db,bands,pci\n");
        let show = |value: Option<f64>| {
            value
                .map(|v| ((v * 10.0).round() / 10.0).to_string())
                .unwrap_or_default()
        };
        while let Some(row) = rows.next().map_err(fail)? {
            let read = || -> rusqlite::Result<String> {
                Ok(format!(
                    "{},{},{},{},{}\n",
                    row.get::<_, String>(0)?,
                    show(row.get(1)?),
                    show(row.get(2)?),
                    row.get::<_, String>(3)?,
                    show(row.get(4)?),
                ))
            };
            out += &read().map_err(fail)?;
        }
        Ok(out)
    }

    pub fn merge_devices(&self, now: i64, devices: &mut [Device]) -> Result<Vec<EventKind>> {
        let mut fresh = Vec::new();
        {
            let db = self.db();
            let known: i64 = db
                .query_row("SELECT count(*) FROM devices", [], |r| r.get(0))
                .map_err(fail)?;
            for device in devices.iter_mut() {
                let row: Option<(Option<String>, i64)> = db
                    .query_row(
                        "SELECT name, first_seen FROM devices WHERE mac = ?",
                        [&device.mac],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(fail)?;
                let first_seen = match row {
                    Some((name, first_seen)) => {
                        if let Some(name) = name {
                            device.name = name;
                        }
                        first_seen
                    }
                    None => {
                        // ilk açılışta herkes yeni sayılmasın
                        let first_seen = if known == 0 { 0 } else { now };
                        db.execute(
                            "INSERT INTO devices (mac, first_seen) VALUES (?, ?)",
                            params![device.mac, first_seen],
                        )
                        .map_err(fail)?;
                        if known > 0 {
                            fresh.push(EventKind::NewDevice {
                                name: device.name.clone(),
                            });
                        }
                        first_seen
                    }
                };
                device.new = first_seen > now - DAY;
            }
        }
        Ok(fresh)
    }

    pub fn rename_device(&self, mac: &str, name: &str) -> Result<bool> {
        let name = Some(name.trim()).filter(|name| !name.is_empty());
        let changed = self
            .db()
            .execute("UPDATE devices SET name = ? WHERE mac = ?", params![name, mac]);
        changed.map(|count| count == 1).map_err(fail)
    }

    pub fn save_pings(&self, minutes: &[(i64, Option<f32>, u32, u32)]) -> Result<()> {
        let mut db = self.db();
        let batch = db.transaction().map_err(fail)?;
        for (time, ms, lost, count) in minutes {
            batch
                .prepare_cached("INSERT OR REPLACE INTO pings VALUES (?, ?, ?, ?)")
                .and_then(|mut query| query.execute(params![time, ms, lost, count]))
                .map_err(fail)?;
        }
        batch.commit().map_err(fail)
    }

    pub fn hours(&self, from: i64) -> Result<Vec<Hour>> {
        let db = self.db();
        let mut query = db
            .prepare_cached(
                "SELECT hour * 3600, max(rsrp), max(sinr), max(ping), max(loss) FROM (
                     SELECT time / 3600 AS hour, avg(rsrp) AS rsrp, avg(sinr) AS sinr, NULL AS ping, NULL AS loss
                     FROM samples WHERE time >= ?1 GROUP BY 1
                     UNION ALL
                     SELECT time / 3600, NULL, NULL, sum(ms * (count - lost)) / nullif(sum(count - lost), 0),
                            sum(lost) * 100.0 / sum(count)
                     FROM pings WHERE time >= ?1 GROUP BY 1)
                 GROUP BY hour ORDER BY hour",
            )
            .map_err(fail)?;
        let rows = query
            .query_map([from], |row| {
                Ok(Hour {
                    time: row.get(0)?,
                    rsrp: row.get(1)?,
                    sinr: row.get(2)?,
                    ping: row.get(3)?,
                    loss: row.get(4)?,
                })
            })
            .map_err(fail)?;
        rows.collect::<std::result::Result<_, _>>().map_err(fail)
    }

    pub fn add_spot(&self, spot: &Spot) -> Result<()> {
        self.db()
            .execute(
                "INSERT INTO spots (time, name, antenna, rsrp, sinr, samples, bands) VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![spot.time, spot.name, spot.antenna as u8, spot.rsrp, spot.sinr, spot.samples, spot.bands],
            )
            .map(|_| ())
            .map_err(fail)
    }

    // 1 dB altı fark sayılmaz, o zaman rsrp bakar
    pub fn spots(&self) -> Result<Vec<Spot>> {
        let db = self.db();
        let mut query = db
            .prepare_cached("SELECT * FROM spots ORDER BY round(sinr) DESC, rsrp DESC, time DESC")
            .map_err(fail)?;
        let rows = query
            .query_map([], |row| {
                Ok(Spot {
                    id: row.get(0)?,
                    time: row.get(1)?,
                    name: row.get(2)?,
                    antenna: match row.get(3)? {
                        1 => Antenna::Internal,
                        2 => Antenna::External,
                        _ => Antenna::Unspecified,
                    },
                    rsrp: row.get(4)?,
                    sinr: row.get(5)?,
                    samples: row.get(6)?,
                    bands: row.get(7)?,
                })
            })
            .map_err(fail)?;
        rows.collect::<std::result::Result<_, _>>().map_err(fail)
    }

    pub fn remove_spot(&self, id: i64) -> Result<bool> {
        let removed = self.db().execute("DELETE FROM spots WHERE id = ?", [id]);
        removed.map(|count| count == 1).map_err(fail)
    }

    pub fn add_speed(&self, speed: &Speed) -> Result<()> {
        let body = serde_json::to_string(speed).map_err(|e| e.to_string())?;
        self.db()
            .execute("INSERT INTO speeds VALUES (?, ?)", params![speed.time, body])
            .map(|_| ())
            .map_err(fail)
    }

    pub fn speeds(&self, limit: u32) -> Result<Vec<Speed>> {
        let db = self.db();
        let mut query = db
            .prepare_cached("SELECT body FROM speeds ORDER BY time DESC LIMIT ?")
            .map_err(fail)?;
        let rows = query
            .query_map([limit], |row| row.get::<_, String>(0))
            .map_err(fail)?;
        let bodies: Vec<String> = rows.collect::<std::result::Result<_, _>>().map_err(fail)?;
        Ok(bodies
            .iter()
            .filter_map(|body| serde_json::from_str(body).ok())
            .collect())
    }

    pub fn settings(&self) -> Result<Settings> {
        let saved = self.meta("settings")?;
        Ok(saved
            .and_then(|body| serde_json::from_str(&body).ok())
            .unwrap_or_default())
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let body = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        self.set_meta("settings", Some(&body))
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        let db = self.db();
        db.query_row("SELECT value FROM meta WHERE key = ?", [key], |r| r.get(0))
            .optional()
            .map_err(fail)
    }

    pub fn set_meta(&self, key: &str, value: Option<&str>) -> Result<()> {
        let db = self.db();
        match value {
            Some(value) => db.execute("INSERT OR REPLACE INTO meta VALUES (?, ?)", [key, value]),
            None => db.execute("DELETE FROM meta WHERE key = ?", [key]),
        }
        .map(|_| ())
        .map_err(fail)
    }
}

#[cfg(test)]
mod tests {
    use shared::{Carrier, Link};

    use super::*;

    fn signal(rsrp: f32, band: u16) -> Signal {
        let carriers = vec![Carrier {
            band,
            mhz: None,
            earfcn: None,
            pci: Some(band * 10),
        }];
        Signal {
            rsrp: Some(rsrp),
            carriers,
            ..Default::default()
        }
    }

    fn device(mac: &str) -> Device {
        Device {
            mac: mac.into(),
            name: "pc".into(),
            ip: String::new(),
            link: Link::Cable,
            seconds: None,
            new: false,
        }
    }

    #[test]
    fn history_is_averaged_and_keeps_the_latest_band() {
        let store = Store::memory().unwrap();
        let (a, b) = (signal(-80.0, 1), signal(-90.0, 3));
        store
            .save_samples([(86_400, &a), (86_410, &b), (86_460, &a)])
            .unwrap();
        let history = store.history(86_400 + 7 * DAY, 7 * 1440).unwrap();
        assert_eq!(history.points.len(), 1);
        assert_eq!(
            (history.points[0].rsrp, history.points[0].time),
            (Some(-250.0 / 3.0), 86_460)
        );
        assert_eq!(history.points[0].bands, "B1");
        assert_eq!(store.history(86_460, 60).unwrap().points.len(), 3);
    }

    #[test]
    fn csv_has_one_line_per_sample() {
        let store = Store::memory().unwrap();
        store.save_samples([(0, &signal(-80.0, 1))]).unwrap();
        assert_eq!(
            store.csv(60, 5).unwrap(),
            "time_utc,rsrp_dbm,sinr_db,bands,pci\n1970-01-01T00:00:00Z,-80,,B1,10\n"
        );
    }

    #[test]
    fn only_later_devices_are_new() {
        let store = Store::memory().unwrap();
        let mut list = [device("a")];
        store.merge_devices(DAY * 5, &mut list).unwrap();
        assert!(!list[0].new);
        assert!(store.rename_device("a", " Salon ").unwrap());
        let mut list = [device("a"), device("b")];
        let fresh = store.merge_devices(DAY * 5 + 60, &mut list).unwrap();
        assert_eq!(
            (list[0].name.as_str(), list[0].new, list[1].new),
            ("Salon", false, true)
        );
        assert_eq!(fresh, [EventKind::NewDevice { name: "pc".into() }]);
        assert!(!store.rename_device("yok", "x").unwrap());
    }

    #[test]
    fn hours_join_signal_and_ping() {
        let store = Store::memory().unwrap();
        store
            .save_samples([(3600, &signal(-80.0, 1)), (3700, &signal(-90.0, 1))])
            .unwrap();
        store
            .save_pings(&[
                (3600, Some(30.0), 0, 12),
                (3660, Some(60.0), 6, 12),
                (7200, None, 12, 12),
            ])
            .unwrap();
        let hours = store.hours(0).unwrap();
        assert_eq!(
            (hours[0].rsrp, hours[0].ping, hours[0].loss),
            (Some(-85.0), Some(40.0), Some(25.0))
        );
        assert_eq!(
            (hours[1].time, hours[1].ping, hours[1].loss),
            (7200, None, Some(100.0))
        );
    }

    #[test]
    fn spots_are_ranked_by_clarity_then_strength() {
        let store = Store::memory().unwrap();
        for (name, rsrp, sinr) in [("a", -90.0, 12.4), ("b", -80.0, 11.8), ("c", -70.0, 5.0)] {
            let spot = Spot {
                id: 0,
                time: 0,
                name: name.into(),
                antenna: Antenna::External,
                rsrp,
                sinr,
                samples: 20,
                bands: String::new(),
            };
            store.add_spot(&spot).unwrap();
        }
        let spots = store.spots().unwrap();
        assert_eq!(spots.iter().map(|s| s.name.as_str()).collect::<String>(), "bac");
        assert_eq!(spots[0].antenna, Antenna::External);
        assert!(store.remove_spot(spots[0].id).unwrap());
        assert_eq!(store.spots().unwrap().len(), 2);
    }

    #[test]
    fn settings_and_speeds_survive() {
        let store = Store::memory().unwrap();
        assert_eq!(store.settings().unwrap().quota_gb, 1000);
        let settings = Settings {
            quota_gb: 500,
            ..Default::default()
        };
        store.save_settings(&settings).unwrap();
        assert_eq!(store.settings().unwrap(), settings);
        let speed = Speed {
            time: 5,
            down: 40.0,
            ..Default::default()
        };
        store.add_speed(&speed).unwrap();
        assert_eq!(store.speeds(5).unwrap(), [speed]);
    }

    #[test]
    fn old_rows_are_pruned() {
        let store = Store::memory().unwrap();
        store.save_samples([(0, &signal(-80.0, 1))]).unwrap();
        store.add_event(0, &EventKind::RouterLost).unwrap();
        store.prune(KEEP + 1).unwrap();
        assert!(store.events(0, 10).unwrap().is_empty());
        assert!(store.history(60, 5).unwrap().points.is_empty());
    }
}
