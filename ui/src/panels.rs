use leptos::prelude::*;
use shared::{RSRP_STEPS, SINR_STEPS, band_frequency, quality};

use crate::chart;
use crate::state::{Page, Ui, date, use_ui};

const PING_SLOTS: usize = 60;

fn metric(
    ui: Ui,
    name: &'static str,
    about: &'static str,
    unit: &'static str,
    decimals: usize,
    steps: &'static [f32; 5],
    value: Option<f32>,
) -> impl IntoView {
    let level = value.map(|value| quality(value, steps));
    let (label, color) = level.map_or(("", ""), |level| ui.quality(level));
    let full = steps[4] - steps[0];
    let place = value.map(|value| ((value - steps[0]) / full * 100.0).clamp(0.0, 100.0));
    let parts = (0..4)
        .map(|i| {
            let on = level.is_some_and(|level| level as usize == i);
            view! { <i class:on=on style:flex=(steps[i + 1] - steps[i]).to_string()></i> }
        })
        .collect_view();
    let ends = (0..4)
        .map(|i| {
            let text = if i == 0 {
                ui.t("zayıf", "weak").to_string()
            } else {
                steps[i].to_string()
            };
            view! { <span style:flex=(steps[i + 1] - steps[i]).to_string()>{text}</span> }
        })
        .collect_view();
    view! {
        <div>
            <div class="m-top">
                <span class="m-name">{name} " " <span>{about}</span></span>
                <span class=format!("rate {color}")>{label}</span>
            </div>
            <div class="val">
                {value.map_or("—".into(), |value| ui.number(value.into(), decimals))} " " <small>{unit}</small>
            </div>
            <div class=format!("scale {color}") aria-hidden="true">
                {parts} {place.map(|place| view! { <b style:left=format!("{place}%")></b> })}
            </div>
            <div class="ends" aria-hidden="true">{ends}</div>
        </div>
    }
}

#[component]
pub fn SignalPanel() -> impl IntoView {
    let ui = use_ui();
    let signal = ui.slice(|s| s.signal.clone());
    let metrics = move || {
        let (rsrp, sinr) = signal.with(|s| s.as_ref().map_or((None, None), |s| (s.rsrp, s.sinr)));
        view! {
            {metric(ui, "RSRP", ui.t("sinyal gücü", "signal strength"), "dBm", 0, &RSRP_STEPS, rsrp)}
            {metric(ui, "SINR", ui.t("sinyal temizliği", "signal clarity"), "dB", 1, &SINR_STEPS, sinr)}
        }
    };
    let carriers =
        Memo::new(move |_| signal.with(|s| s.as_ref().map(|s| s.carriers.clone()).unwrap_or_default()));
    let title = move || {
        carriers.with(|carriers| {
            let total: f32 = carriers.iter().filter_map(|c| c.mhz).sum();
            match (carriers.len(), ui.english.get()) {
                (0, _) => ui.t("Bant bilgisi yok", "No band information").to_string(),
                (1, false) => format!("Tek taşıyıcı, {total} MHz"),
                (1, true) => format!("Single carrier, {total} MHz"),
                (n, false) => format!("{n} taşıyıcı birleşik, toplam {total} MHz"),
                (n, true) => format!("{n} carriers combined, {total} MHz in total"),
            }
        })
    };
    let blocks = move || {
        carriers
            .get()
            .into_iter()
            .enumerate()
            .map(|(i, carrier)| {
                let main = if i == 0 { ui.t(", ana", ", main") } else { "" };
                let frequency = band_frequency(carrier.band).map(|f| format!("{f} MHz{main}"));
                view! {
                    <div style:flex=format!("{} 0 0", carrier.mhz.unwrap_or(10.0))>
                        <strong>{format!("B{}", carrier.band)}</strong>
                        {frequency}
                        <span class="muted">
                            {carrier.mhz.map(|mhz| format!("{} {mhz} MHz", ui.t("genişlik", "width")))}
                        </span>
                    </div>
                }
            })
            .collect_view()
    };
    view! {
        <section class="panel" aria-label=move || ui.t("Anlık sinyal", "Live signal")>
            <div class="metrics">{metrics}</div>
            <div class="ca">
                <div class="ph"><h2>{title}</h2></div>
                <div class="spec">{blocks}</div>
            </div>
        </section>
    }
}

fn month_part(now: i64, reset_day: u8) -> (f64, i64) {
    let today = date(now);
    let at = |month: i32| {
        let year = today.get_full_year();
        let first = js_sys::Date::new_with_year_month(year, month);
        let days = js_sys::Date::new_with_year_month_day(year, month + 1, 0).get_date();
        first.set_date(u32::from(reset_day).min(days));
        (first.get_time() / 1000.0) as i64
    };
    let month = today.get_month() as i32;
    let (start, end) = if now < at(month) {
        (at(month - 1), at(month))
    } else {
        (at(month), at(month + 1))
    };
    let left = ((end - now) as f64 / 86_400.0).ceil() as i64;
    ((now - start) as f64 / (end - start) as f64, left)
}

#[component]
pub fn UsagePanel() -> impl IntoView {
    let ui = use_ui();
    let usage = ui.slice(|s| s.usage.clone().map(|u| (u.received, u.sent, u.reset_day)));
    let quota = ui.slice(|s| s.settings.quota_gb);
    let minute = Memo::new(move |_| ui.now.get() / 60 * 60);
    let body = move || {
        let Some((received, sent, reset_day)) = usage.get() else {
            return view! {
                <div class="ph"><h2>{ui.t("Bu ay", "This month")}</h2></div>
                <p class="muted">{ui.t("Modem veri kullanımını bildirmedi", "The router reported no usage")}</p>
            }
            .into_any();
        };
        let total = (received + sent) as f64;
        let part = total / (f64::from(quota.get()) * 1e9) * 100.0;
        let month = reset_day.map(|day| month_part(minute.get(), day));
        let forecast = month
            .filter(|(passed, _)| *passed > 0.03)
            .map(|(passed, _)| total / passed);
        let limit = match quota.get() {
            gb if gb % 1000 == 0 => format!("/ {} TB", gb / 1000),
            gb => format!("/ {gb} GB"),
        };
        view! {
            <div class="ph">
                <h2>{ui.t("Bu ay", "This month")}</h2>
                <span class="muted">
                    {month.map(|(_, left)| format!("{left} {}", ui.t("gün kaldı", "days left")))}
                </span>
            </div>
            <div class="total">{ui.bytes(total)} " " <small>{limit}</small></div>
            <div
                class="meter"
                role="meter"
                aria-label=ui.t("Kota kullanımı", "Quota used")
                aria-valuemin="0"
                aria-valuemax="100"
                aria-valuenow=format!("{:.0}", part.min(100.0))
            >
                <i style:width=format!("{:.1}%", part.min(100.0))></i>
                {month
                    .map(|(passed, _)| {
                        let left = format!("{:.1}%", passed * 100.0);
                        let label = format!("{:.1}%", (passed * 100.0).clamp(8.0, 92.0));
                        view! {
                            <b style:left=left></b>
                            <span style:left=label>{ui.t("bugün", "today")}</span>
                        }
                    })}
            </div>
            <dl>
                <div><dt>{ui.t("İndirme", "Download")}</dt><dd>{ui.bytes(received as f64)}</dd></div>
                <div><dt>{ui.t("Yükleme", "Upload")}</dt><dd>{ui.bytes(sent as f64)}</dd></div>
                {forecast
                    .map(|bytes| {
                        view! { <div><dt>{ui.t("Ay sonu tahmini", "End of month estimate")}</dt><dd>{ui.bytes(bytes)}</dd></div> }
                    })}
            </dl>
        }
        .into_any()
    };
    view! { <section class="panel">{body}</section> }
}

#[component]
pub fn PingPanel() -> impl IntoView {
    let ui = use_ui();
    let pings = ui.slice(|s| s.pings.clone());
    let target = ui.slice(|s| s.ping_target.clone());
    let facts = move || {
        pings.with(|pings| {
            let answered: Vec<f32> = pings.iter().flatten().copied().collect();
            let lost = pings.len() - answered.len();
            let milliseconds = |value: Option<f32>| value.map_or("—".into(), |v| format!("{v:.0} ms"));
            let average =
                (!answered.is_empty()).then(|| answered.iter().sum::<f32>() / answered.len() as f32);
            let highest = answered.iter().copied().reduce(f32::max);
            let loss = ui.percent(lost as f64 * 100.0 / pings.len().max(1) as f64, 1);
            view! {
                <div><span>{ui.t("Ortalama", "Average")}</span><strong>{milliseconds(average)}</strong></div>
                <div><span>{ui.t("En yüksek", "Highest")}</span><strong>{milliseconds(highest)}</strong></div>
                <div><span>{ui.t("Kayıp", "Loss")}</span><strong>{loss}</strong></div>
            }
        })
    };
    view! {
        <Show when=move || target.with(Option::is_some)>
            <section class="panel">
                <div class="ph">
                    <h2>"Ping"</h2>
                    <span class="muted">{move || target.get()} ", " {move || ui.t("son 5 dk", "last 5 min")}</span>
                </div>
                <div inner_html=move || pings.with(|pings| chart::pings(pings, PING_SLOTS))></div>
                <div class="trio">{facts}</div>
            </section>
        </Show>
    }
}

#[component]
pub fn CellPanel() -> impl IntoView {
    let ui = use_ui();
    let signal = ui.slice(|s| s.signal.clone().map(|s| (s.cell, s.carriers, s.operator)));
    let bands = ui.slice(|s| s.open_bands.clone());
    let facts = move || {
        let (cell, carriers, _) = signal.get().unwrap_or_default();
        let row = |name: &'static str, value: Option<u32>| {
            view! { <div><dt>{name}</dt><dd>{value.map_or("—".into(), |v| v.to_string())}</dd></div> }
        };
        let main = carriers.first();
        view! {
            {row("eNB", cell.map(|cell| cell >> 8))}
            {row(ui.t("Sektör", "Sector"), cell.map(|cell| cell & 0xFF))}
            {row("PCI", main.and_then(|c| c.pci).map(u32::from))}
            {row("EARFCN", main.and_then(|c| c.earfcn))}
        }
    };
    let map = move || {
        let turkcell = signal.with(|s| s.as_ref().is_some_and(|(_, _, name)| name.contains("Turkcell")));
        if turkcell {
            "https://www.cellmapper.net/map?MCC=286&MNC=1&type=LTE"
        } else {
            "https://www.cellmapper.net/map"
        }
    };
    let chips = move || {
        let used: Vec<u16> = signal.with(|s| {
            s.iter()
                .flat_map(|(_, carriers, _)| carriers.iter().map(|c| c.band))
                .collect()
        });
        bands
            .get()
            .into_iter()
            .map(|band| view! { <li class:use=used.contains(&band)>{format!("B{band}")}</li> })
            .collect_view()
    };
    view! {
        <section class="panel">
            <div class="ph">
                <h2>{move || ui.t("Baz istasyonu", "Cell tower")}</h2>
                <a href=map target="_blank" rel="noreferrer" title=move || ui.t("Haritada eNB numarasını ara", "Search the map for the eNB number")>
                    "CellMapper"
                </a>
            </div>
            <dl>{facts}</dl>
            <Show when=move || bands.with(|bands| !bands.is_empty())>
                <p class="sub">{move || ui.t("Açık bantlar", "Enabled bands")}</p>
                <ul class="chips">{chips}</ul>
                <p class="muted key">{move || ui.t("Dolu olanlar şu an kullanılıyor.", "Filled ones are in use now.")}</p>
            </Show>
        </section>
    }
}

#[component]
pub fn DevicesPanel() -> impl IntoView {
    let ui = use_ui();
    let devices = ui.slice(|s| s.devices.clone());
    let rows = move || {
        match devices.get() {
        None => view! { <li class="muted">{ui.t("Okunuyor", "Reading")}</li> }.into_any(),
        Some(devices) if devices.is_empty() => {
            view! { <li class="muted">{ui.t("Bağlı cihaz yok", "No connected devices")}</li> }.into_any()
        }
        Some(devices) => devices
            .into_iter()
            .take(5)
            .map(|device| {
                let time = device.seconds.map(|s| ui.duration(s as i64));
                let last = if device.new {
                    view! { <span class="rate">{ui.t("Yeni", "New")}</span> }.into_any()
                } else {
                    view! { <span class="muted">{time}</span> }.into_any()
                };
                view! {
                    <li><span>{ui.device_name(&device.name)}</span><span class="muted">{ui.link(device.link)}</span>{last}</li>
                }
            })
            .collect_view()
            .into_any(),
    }
    };
    let count = move || devices.with(|d| d.as_ref().map_or(0, Vec::len));
    view! {
        <section class="panel">
            <div class="ph">
                <h2>{move || ui.t("Bağlı cihazlar", "Connected devices")}</h2>
                <a href=Page::Devices.hash()>{move || format!("{} ({})", ui.t("Tümü", "All"), count())}</a>
            </div>
            <ul class="rows dev">{rows}</ul>
        </section>
    }
}

pub fn event_rows(ui: Ui, events: Vec<shared::Event>) -> AnyView {
    if events.is_empty() {
        return view! { <li class="plain muted">{ui.t("Henüz olay yok", "No events yet")}</li> }.into_any();
    }
    events
        .into_iter()
        .map(|event| {
            let (text, bad) = (event.kind.text(ui.english.get()), event.kind.is_bad());
            view! { <li><span class="muted">{ui.moment(event.time)}</span><span class:bad=bad class:rate=bad>{text}</span></li> }
        })
        .collect_view()
        .into_any()
}

#[component]
pub fn EventsPanel() -> impl IntoView {
    let ui = use_ui();
    let events = ui.slice(|s| s.events.clone());
    view! {
        <section class="panel">
            <div class="ph">
                <h2>{move || ui.t("Son olaylar", "Recent events")}</h2>
                <a href=Page::History.hash()>{move || ui.t("Tümü", "All")}</a>
            </div>
            <ul class="rows ev">{move || event_rows(ui, events.get())}</ul>
        </section>
    }
}
