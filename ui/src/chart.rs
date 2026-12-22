use std::fmt::Write;

use shared::{EventKind, History, Point};

use crate::state::{Ui, date};

pub const LEFT: f64 = 40.0;
const RIGHT: f64 = 6.0;
const HEIGHT: f64 = 316.0;
const TOP: f64 = 16.0;
const BOTTOM: f64 = 284.0;

struct Lane {
    title: &'static str,
    top: f64,
    height: f64,
    value: fn(&Point) -> Option<f32>,
}

fn limits(points: &[Point], value: fn(&Point) -> Option<f32>) -> Option<(f64, f64)> {
    let values = || points.iter().filter_map(value).map(f64::from);
    let low = values().reduce(f64::min)?;
    let high = values().reduce(f64::max)?;
    let low = ((low - 2.0) / 10.0).floor() * 10.0;
    Some((low, (((high + 2.0) / 10.0).ceil() * 10.0).max(low + 20.0)))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

pub fn time_at(history: &History, width: f64, x: f64) -> i64 {
    let part = ((x - LEFT) / (width - LEFT - RIGHT)).clamp(0.0, 1.0);
    history.from + ((history.to - history.from) as f64 * part) as i64
}

pub fn nearest(points: &[Point], time: i64) -> Option<usize> {
    let after = points.partition_point(|p| p.time < time);
    [after.checked_sub(1), Some(after)]
        .into_iter()
        .flatten()
        .filter(|i| *i < points.len())
        .min_by_key(|i| (points[*i].time - time).abs())
}

fn strip(
    out: &mut String,
    history: &History,
    x: &dyn Fn(i64) -> f64,
    y: f64,
    name: &str,
    value: &dyn Fn(&Point) -> String,
) {
    let _ = write!(
        out,
        r#"<text x="{}" y="{}" text-anchor="end">{name}</text>"#,
        LEFT - 7.0,
        y + 15.0
    );
    let gap = history.step * 3 + 15;
    let latest = history.points.last().map(value).unwrap_or_default();
    let mut runs: Vec<(i64, i64, String)> = Vec::new();
    for point in &history.points {
        let label = value(point);
        match runs.last_mut() {
            Some((_, end, current)) if *current == label && point.time - *end <= gap => *end = point.time,
            Some((_, end, _)) if point.time - *end <= gap => {
                *end = point.time;
                runs.push((point.time, point.time, label));
            }
            _ => runs.push((point.time, point.time, label)),
        }
    }
    for (start, end, label) in runs.iter().filter(|(_, _, label)| !label.is_empty()) {
        let (a, b) = (x(*start), x(*end));
        let fill = if *label == latest {
            "--accent-soft"
        } else {
            "--track"
        };
        let _ = write!(
            out,
            r#"<rect x="{a:.1}" y="{y}" width="{:.1}" height="22" fill="var({fill})"/>"#,
            (b - a - 1.0).max(1.0)
        );
        if b - a > label.chars().count() as f64 * 7.0 + 14.0 {
            let _ = write!(
                out,
                r#"<text class="t" x="{:.1}" y="{}">{}</text>"#,
                a + 7.0,
                y + 15.0,
                escape(label)
            );
        }
    }
}

fn ticks(ui: Ui, history: &History, width: f64) -> Vec<(i64, String)> {
    let minutes = (history.to - history.from) / 60;
    let step = match minutes {
        0..=60 => 600,
        61..=360 => 3600,
        361..=1440 => 4 * 3600,
        _ => 86_400,
    };
    let every = if width < 520.0 && minutes != 1440 { 2 } else { 1 };
    let offset = date(history.to).get_timezone_offset() as i64 * 60;
    let first = (history.from - offset).div_euclid(step) + 1;
    (first..)
        .map(|n| (n, n * step + offset))
        .take_while(|(_, time)| *time < history.to)
        .filter(|(n, _)| n % every == 0)
        .map(|(_, time)| {
            (
                time,
                if step == 86_400 {
                    ui.day(time)
                } else {
                    ui.clock(time)
                },
            )
        })
        .collect()
}

pub fn timeline(ui: Ui, history: &History, width: f64, marked: Option<usize>) -> String {
    let span = (history.to - history.from).max(1) as f64;
    let end = width - RIGHT;
    let x = |time: i64| LEFT + (time - history.from) as f64 / span * (end - LEFT);
    let gap = history.step * 3 + 15;
    let lanes = [
        Lane {
            title: "RSRP, dBm",
            top: 24.0,
            height: 86.0,
            value: |p| p.rsrp,
        },
        Lane {
            title: "SINR, dB",
            top: 142.0,
            height: 76.0,
            value: |p| p.sinr,
        },
    ];
    let mut out = format!(r#"<svg viewBox="0 0 {width} {HEIGHT}" aria-hidden="true">"#);
    let focus = marked
        .or(history.points.len().checked_sub(1))
        .and_then(|i| history.points.get(i));

    for lane in &lanes {
        let Some((low, high)) = limits(&history.points, lane.value) else {
            continue;
        };
        let y = |value: f64| lane.top + (high - value) / (high - low) * lane.height;
        let _ = write!(
            out,
            r#"<text class="t" x="{LEFT}" y="{}">{}</text>"#,
            lane.top - 8.0,
            lane.title
        );
        for value in [low, (low + high) / 2.0, high] {
            let _ = write!(
                out,
                r#"<line x1="{LEFT}" x2="{end}" y1="{0:.1}" y2="{0:.1}" stroke="var(--line)"/><text x="{1}" y="{2:.1}" text-anchor="end">{value}</text>"#,
                y(value),
                LEFT - 7.0,
                y(value) + 4.0,
            );
        }
        let mut path = String::new();
        let mut previous: Option<i64> = None;
        for point in &history.points {
            match (lane.value)(point) {
                Some(value) => {
                    let joined = previous.is_some_and(|time| point.time - time <= gap);
                    let pen = if joined { 'L' } else { 'M' };
                    let _ = write!(path, "{pen}{:.1} {:.1}", x(point.time), y(value.into()));
                    previous = Some(point.time);
                }
                None => previous = None,
            }
        }
        let _ = write!(
            out,
            r#"<path d="{path}" fill="none" stroke="var(--accent)" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/>"#
        );
        if let Some((point, value)) = focus.and_then(|p| Some((p, (lane.value)(p)?))) {
            let _ = write!(
                out,
                r#"<circle cx="{:.1}" cy="{:.1}" r="4" fill="var(--accent)" stroke="var(--panel)" stroke-width="2"/>"#,
                x(point.time),
                y(value.into())
            );
        }
    }

    strip(&mut out, history, &x, 236.0, ui.t("Bant", "Band"), &|p| {
        p.bands.clone()
    });
    strip(&mut out, history, &x, 262.0, "PCI", &|p| {
        p.pci.map(|pci| pci.to_string()).unwrap_or_default()
    });

    for event in history
        .events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::Disconnected | EventKind::RouterLost))
    {
        let at = x(event.time);
        let _ = write!(
            out,
            r#"<line x1="{at:.1}" x2="{at:.1}" y1="{TOP}" y2="{BOTTOM}" stroke="var(--bad)" stroke-width="1.5" stroke-dasharray="3 3"/>"#
        );
    }
    for (time, label) in ticks(ui, history, width) {
        let at = x(time);
        if at > LEFT + 14.0 && at < end - 50.0 {
            let _ = write!(
                out,
                r#"<text x="{at:.1}" y="306" text-anchor="middle">{label}</text>"#
            );
        }
    }
    let _ = write!(
        out,
        r#"<text x="{end}" y="306" text-anchor="end">{}</text>"#,
        ui.t("şimdi", "now")
    );
    if let Some(point) = marked.and_then(|i| history.points.get(i)) {
        let at = x(point.time);
        let _ = write!(
            out,
            r#"<line x1="{at:.1}" x2="{at:.1}" y1="{TOP}" y2="{BOTTOM}" stroke="var(--text)"/>"#
        );
    }
    out + "</svg>"
}

pub fn pings(samples: &[Option<f32>], slots: usize) -> String {
    let highest = samples.iter().flatten().copied().fold(50.0, f32::max);
    let first = slots.saturating_sub(samples.len());
    let mut out = format!(
        r#"<svg class="pings" viewBox="0 0 {} 46" preserveAspectRatio="none" aria-hidden="true">"#,
        slots * 5
    );
    for (i, sample) in samples.iter().enumerate() {
        let (height, fill) = match sample {
            Some(ms) => ((ms / highest * 46.0).max(2.0), "--accent"),
            None => (46.0, "--bad"),
        };
        let _ = write!(
            out,
            r#"<rect x="{}" y="{:.1}" width="3.4" height="{height:.1}" fill="var({fill})"/>"#,
            (first + i) * 5,
            46.0 - height
        );
    }
    out + "</svg>"
}
