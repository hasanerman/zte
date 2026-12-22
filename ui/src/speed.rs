use leptos::prelude::*;
use leptos::task::spawn_local;
use shared::{Hour, Phase, Speed, TestError};

use crate::net;
use crate::state::{Ui, date, use_ui};

const DAYS: i64 = 7;
const SHADES: f32 = 5.0;

#[component]
pub fn SpeedPage() -> impl IntoView {
    let ui = use_ui();
    let testing = ui.slice(|s| s.testing.clone());
    let error = ui.slice(|s| s.test_error.clone());
    let settings = ui.slice(|s| s.settings.clone());
    let speeds = RwSignal::new(Vec::<Speed>::new());
    let busy = Memo::new(move |_| testing.with(Option::is_some));
    Effect::new(move |_| {
        busy.get();
        spawn_local(async move {
            if let Some(found) = net::get::<Vec<Speed>>("/api/speeds").await {
                let _ = speeds.try_set(found);
            }
        });
    });
    let start = move |_| {
        spawn_local(async {
            net::post("/api/speed", &()).await;
        });
    };
    let schedule = move |event| {
        let mut changed = settings.get_untracked();
        changed.speed_hours = event_target_value(&event).parse().unwrap_or(0);
        ui.save(changed);
    };
    let megabits = move |value: f32| ui.number(value.into(), if value < 10.0 { 1 } else { 0 });
    let milliseconds = move |value: Option<f32>| value.map_or("—".into(), |v| format!("{v:.0} ms"));
    let result = move || {
        if let Some(testing) = testing.get() {
            let phase = match testing.phase {
                Phase::Latency => ui.t("Gecikme ölçülüyor", "Measuring latency"),
                Phase::Download => ui.t("İndirme ölçülüyor", "Measuring download"),
                Phase::Upload => ui.t("Yükleme ölçülüyor", "Measuring upload"),
            };
            return view! {
                <p class="muted" role="status">{phase}</p>
                <div class="huge">{testing.mbps.map_or("—".into(), megabits)} " " <small>"Mb/s"</small></div>
            }
            .into_any();
        }
        let Some(last) = speeds.with(|speeds| speeds.first().cloned()) else {
            return view! { <p class="muted">{ui.t("Henüz test yapılmadı.", "No test yet.")}</p> }.into_any();
        };
        view! {
            <p class="muted">{format!("{}: {}", ui.t("Son test", "Last test"), ui.moment(last.time))}</p>
            <div class="metrics">
                <div>
                    <span class="m-name">{ui.t("İndirme", "Download")}</span>
                    <div class="huge">{megabits(last.down)} " " <small>"Mb/s"</small></div>
                </div>
                <div>
                    <span class="m-name">{ui.t("Yükleme", "Upload")}</span>
                    <div class="huge">{megabits(last.up)} " " <small>"Mb/s"</small></div>
                </div>
            </div>
            <div class="trio">
                <div><span>{ui.t("Boşta gecikme", "Idle latency")}</span><strong>{milliseconds(last.idle_ms)}</strong></div>
                <div><span>{ui.t("İndirirken", "While downloading")}</span><strong>{milliseconds(last.down_ms)}</strong></div>
                <div><span>{ui.t("Yüklerken", "While uploading")}</span><strong>{milliseconds(last.up_ms)}</strong></div>
            </div>
        }
        .into_any()
    };
    let problem = move || {
        error.get().map(|error| {
            let (text, detail) = match error {
                TestError::Limited => (
                    ui.t(
                        "Test sunucusu çok sık denendiği için reddetti. Biraz sonra yeniden dene.",
                        "The test server refused because of too many tests. Try again later.",
                    ),
                    None,
                ),
                TestError::Failed(detail) => (ui.t("Test tamamlanamadı.", "The test did not finish."), Some(detail)),
            };
            view! { <div class="note" role="alert"><span>{text}</span>{detail.map(|d| view! { <small>{d}</small> })}</div> }
        })
    };
    let average = move || {
        speeds.with(|speeds| {
            let total: u64 = speeds.iter().map(|speed| speed.used).sum();
            total.checked_div(speeds.len() as u64)
        })
    };
    let cost = move || {
        let hours = settings.with(|s| s.speed_hours);
        let each = average().unwrap_or(260_000_000);
        if hours == 0 {
            let limit = ui.t(
                "Bir test en çok yaklaşık 260 MB harcar.",
                "One test uses about 260 MB at most.",
            );
            return limit.to_string();
        }
        let monthly = ui.bytes(each as f64 * 720.0 / f64::from(hours));
        format!(
            "{} {monthly}",
            ui.t("Kotadan ayda yaklaşık:", "Monthly quota use, about:")
        )
    };
    let rows = move || {
        speeds
            .get()
            .into_iter()
            .map(|speed| {
                view! {
                    <tr>
                        <td>{ui.moment(speed.time)}</td>
                        <td>{megabits(speed.down)} " Mb/s"</td>
                        <td>{megabits(speed.up)} " Mb/s"</td>
                        <td>{milliseconds(speed.idle_ms)}</td>
                        <td>{milliseconds(speed.down_ms)}</td>
                        <td>{format!("{} MB", speed.used / 1_000_000)}</td>
                        <td>{if speed.scheduled { ui.t("otomatik", "scheduled") } else { ui.t("elle", "manual") }}</td>
                    </tr>
                }
            })
            .collect_view()
    };
    view! {
        <div class="top"><h1>{move || ui.t("Hız", "Speed")}</h1></div>
        {problem}
        <main class="stack">
            <section class="panel">
                {result}
                <div class="line">
                    <button class="btn" disabled=move || busy.get() on:click=start>{move || ui.t("Testi başlat", "Start test")}</button>
                    <label class="inline">
                        {move || ui.t("Otomatik", "Automatic")}
                        <select on:change=schedule prop:value=move || settings.with(|s| s.speed_hours.to_string())>
                            <option value="0">{move || ui.t("Kapalı", "Off")}</option>
                            <option value="6">{move || ui.t("6 saatte bir", "Every 6 hours")}</option>
                            <option value="12">{move || ui.t("12 saatte bir", "Every 12 hours")}</option>
                            <option value="24">{move || ui.t("Günde bir", "Once a day")}</option>
                        </select>
                    </label>
                    <span class="muted">{cost}</span>
                </div>
                <p class="muted key">
                    {move || ui.t("Cloudflare'in hız testi sunucusunu kullanır, test sırasında IP adresini görür.", "Uses Cloudflare's speed test server, which sees your IP address during a test.")}
                </p>
            </section>
            <Heat />
            <Show when=move || speeds.with(|speeds| !speeds.is_empty())>
                <section class="panel">
                    <div class="ph"><h2>{move || ui.t("Önceki testler", "Earlier tests")}</h2></div>
                    <div class="scroll">
                        <table>
                            <thead>
                                <tr>
                                    <th>{move || ui.t("Zaman", "Time")}</th>
                                    <th>{move || ui.t("İndirme", "Download")}</th>
                                    <th>{move || ui.t("Yükleme", "Upload")}</th>
                                    <th>{move || ui.t("Boşta", "Idle")}</th>
                                    <th>{move || ui.t("İndirirken", "Loaded")}</th>
                                    <th>{move || ui.t("Harcanan", "Used")}</th>
                                    <th></th>
                                </tr>
                            </thead>
                            <tbody>{rows}</tbody>
                        </table>
                    </div>
                </section>
            </Show>
        </main>
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Metric {
    Ping,
    Loss,
    Sinr,
}

impl Metric {
    fn value(self, hour: &Hour) -> Option<f32> {
        match self {
            Metric::Ping => hour.ping,
            Metric::Loss => hour.loss,
            Metric::Sinr => hour.sinr,
        }
    }

    fn show(self, ui: Ui, value: f32) -> String {
        match self {
            Metric::Ping => format!("{value:.0} ms"),
            Metric::Loss => ui.percent(value.into(), 1),
            Metric::Sinr => format!("{} dB", ui.number(value.into(), 1)),
        }
    }

    fn floor(self) -> f32 {
        match self {
            Metric::Ping => 20.0,
            Metric::Loss => 1.0,
            Metric::Sinr => 5.0,
        }
    }
}

#[component]
fn Heat() -> impl IntoView {
    let ui = use_ui();
    let metric = RwSignal::new(Metric::Ping);
    let hours = RwSignal::new(Vec::<Hour>::new());
    let chosen = RwSignal::new(None::<String>);
    let refresh = Memo::new(move |_| ui.now.get() / 300);
    Effect::new(move |_| {
        refresh.get();
        spawn_local(async move {
            if let Some(found) = net::get::<Vec<Hour>>(&format!("/api/hours?minutes={}", DAYS * 1440)).await {
                let _ = hours.try_set(found);
            }
        });
    });
    let range = Memo::new(move |_| {
        hours.with(|hours| {
            let values = || hours.iter().filter_map(|hour| metric.get().value(hour));
            let low = values().reduce(f32::min)?;
            Some((low, values().reduce(f32::max)?.max(low + metric.get().floor())))
        })
    });
    let body = move || {
        let today = ui.now.get_untracked();
        (0..DAYS)
            .map(|back| {
                let day = date(today - back * 86_400);
                let key = day.to_date_string();
                let title = ui.day(today - back * 86_400);
                let found: Vec<(u32, f32)> = hours.with(|hours| {
                    let same = hours
                        .iter()
                        .filter(|hour| date(hour.time).to_date_string() == key);
                    same.filter_map(|hour| Some((date(hour.time).get_hours(), metric.get().value(hour)?)))
                        .collect()
                });
                let cells = (0..24)
                    .map(|hour| {
                        let value = found.iter().find(|(at, _)| *at == hour).map(|(_, value)| *value);
                        let shade = value.zip(range.get()).map(|(value, (low, high))| {
                            1.0 + ((value - low) / (high - low) * (SHADES - 1.0)).round()
                        });
                        let shown = value.map_or("—".into(), |value| metric.get().show(ui, value));
                        let text = format!("{title} {hour:02}:00, {shown}");
                        let label = text.clone();
                        view! {
                            <td
                                class=shade.map(|shade| format!("h{shade}"))
                                aria-label=label
                                on:pointerenter=move |_| chosen.set(Some(text.clone()))
                            ></td>
                        }
                    })
                    .collect_view();
                view! { <tr><th scope="row">{title.clone()}</th>{cells}</tr> }
            })
            .collect_view()
    };
    let reading = move || {
        chosen.get().or_else(|| {
            let (low, high) = range.get()?;
            let metric = metric.get();
            Some(format!(
                "{} {}, {} {}",
                ui.t("En düşük", "Lowest"),
                metric.show(ui, low),
                ui.t("en yüksek", "highest"),
                metric.show(ui, high)
            ))
        })
    };
    let button = move |value: Metric, turkish: &'static str, english: &'static str| {
        view! {
            <button
                aria-pressed=move || (metric.get() == value).to_string()
                on:click=move |_| {
                    chosen.set(None);
                    metric.set(value);
                }
            >
                {move || ui.t(turkish, english)}
            </button>
        }
    };
    view! {
        <section class="panel">
            <div class="ph">
                <h2>{move || ui.t("Saatlere göre", "By hour of day")}</h2>
                <div class="seg" role="group" aria-label=move || ui.t("Değer", "Value")>
                    {button(Metric::Ping, "Ping", "Ping")} {button(Metric::Loss, "Kayıp", "Loss")}
                    {button(Metric::Sinr, "SINR", "SINR")}
                </div>
            </div>
            <Show
                when=move || range.get().is_some()
                fallback=move || view! { <p class="muted">{move || ui.t("Henüz kayıt yok, panel açık kaldıkça dolar.", "Nothing recorded yet, it fills while the panel runs.")}</p> }
            >
                <div class="read">{reading}</div>
                <table class="heat" on:pointerleave=move |_| chosen.set(None)>
                    <tbody>{body}</tbody>
                    <tfoot>
                        <tr>
                            <th></th>
                            {[0, 6, 12, 18].map(|hour| view! { <td colspan="6">{format!("{hour:02}")}</td> }).collect_view()}
                        </tr>
                    </tfoot>
                </table>
                <p class="legend muted" aria-hidden="true">
                    {move || ui.t("düşük", "low")} <i class="h1"></i> <i class="h2"></i> <i class="h3"></i> <i class="h4"></i>
                    <i class="h5"></i> {move || ui.t("yüksek", "high")}
                </p>
            </Show>
        </section>
    }
}
