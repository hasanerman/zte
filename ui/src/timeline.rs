use std::time::Duration;

use leptos::ev;
use leptos::html::Div;
use leptos::prelude::*;
use leptos::task::spawn_local;
use shared::History;

use crate::chart;
use crate::net;
use crate::state::use_ui;

const RANGES: [(i64, &str, &str); 4] = [
    (60, "1 sa", "1 h"),
    (360, "6 sa", "6 h"),
    (1440, "24 sa", "24 h"),
    (10080, "7 gün", "7 d"),
];
const REFRESH: Duration = Duration::from_secs(15);

#[component]
pub fn Timeline(#[prop(optional)] export: bool) -> impl IntoView {
    let ui = use_ui();
    let minutes = RwSignal::new(360_i64);
    let history = RwSignal::new(None::<History>);
    let marked = RwSignal::new(None::<i64>);
    let width = RwSignal::new(0.0_f64);
    let area = NodeRef::<Div>::new();

    let load = move || {
        let wanted = minutes.get_untracked();
        spawn_local(async move {
            let found = net::get::<History>(&format!("/api/history?minutes={wanted}")).await;
            if let Some(found) = found
                && minutes.try_get_untracked() == Some(wanted)
            {
                history.set(Some(found));
            }
        });
    };
    let measure = move || {
        if let Some(area) = area.get_untracked() {
            width.set(area.client_width().into());
        }
    };
    Effect::new(move |_| {
        minutes.track();
        load();
    });
    Effect::new(move |_| {
        area.track();
        measure();
    });
    let resize = window_event_listener(ev::resize, move |_| measure());
    let timer = set_interval_with_handle(load, REFRESH).ok();
    on_cleanup(move || {
        resize.remove();
        if let Some(timer) = timer {
            timer.clear();
        }
    });

    let index = move |history: &History| {
        marked
            .get()
            .and_then(|time| chart::nearest(&history.points, time))
    };
    let drawing = move || {
        let width = width.get();
        history.with(|history| match history {
            Some(history) if width > 0.0 => chart::timeline(ui, history, width, index(history)),
            _ => String::new(),
        })
    };
    let reading = move || {
        history.with(|history| {
            let history = history.as_ref()?;
            let chosen = index(history);
            let Some(point) = chosen.or(history.points.len().checked_sub(1)).map(|i| &history.points[i]) else {
                return Some(
                    view! { <span class="muted">{ui.t("Bu aralıkta kayıt yok", "Nothing recorded in this range")}</span> }
                        .into_any(),
                );
            };
            let when = match chosen {
                Some(_) => ui.moment(point.time),
                None => ui.t("Son kayıt", "Latest").into(),
            };
            let value = |value: Option<f32>, decimals, unit| {
                value.map_or("—".to_string(), |v| format!("{} {unit}", ui.number(v.into(), decimals)))
            };
            let pci = point.pci.map(|pci| format!(", PCI {pci}")).unwrap_or_default();
            Some(
                view! {
                    <strong>{when}</strong>
                    <span>{format!("RSRP {}", value(point.rsrp, 0, "dBm"))}</span>
                    <span>{format!("SINR {}", value(point.sinr, 1, "dB"))}</span>
                    <span class="muted">{format!("{}{pci}", point.bands)}</span>
                }
                .into_any(),
            )
        })
    };
    let follow = move |event: ev::PointerEvent| {
        let Some(area) = area.get_untracked() else {
            return;
        };
        let x = f64::from(event.client_x()) - area.get_bounding_client_rect().left();
        history.with_untracked(|history| {
            if let Some(history) = history {
                marked.set(Some(chart::time_at(history, width.get_untracked(), x)));
            }
        });
    };

    view! {
        <section class="panel">
            <div class="ph">
                <h2>{move || ui.t("Zaman çizgisi", "Timeline")}</h2>
                <Show when=move || export>
                    <a href=move || format!("/api/history.csv?minutes={}", minutes.get()) download="signal.csv">
                        {move || ui.t("CSV indir", "Download CSV")}
                    </a>
                </Show>
                <div class="seg" role="group" aria-label=move || ui.t("Zaman aralığı", "Time range")>
                    {RANGES
                        .map(|(value, turkish, english)| {
                            view! {
                                <button
                                    aria-pressed=move || (minutes.get() == value).to_string()
                                    on:click=move |_| minutes.set(value)
                                >
                                    {move || ui.t(turkish, english)}
                                </button>
                            }
                        })
                        .collect_view()}
                </div>
            </div>
            <div class="read">{reading}</div>
            <div
                class="chart"
                node_ref=area
                role="img"
                aria-label=move || ui.t("RSRP, SINR, bant ve hücre geçmişi", "RSRP, SINR, band and cell history")
                on:pointermove=follow
                on:pointerdown=follow
                on:pointerleave=move |_| marked.set(None)
                inner_html=drawing
            ></div>
        </section>
    }
}
