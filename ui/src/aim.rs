use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use shared::{Antenna, Measure, RSRP_STEPS, Remove, SINR_STEPS, Spot, quality};
use web_sys::{AudioContext, OscillatorType};

use crate::net;
use crate::state::{Ui, use_ui};

const RECENT: usize = 20;

fn beep(audio: &AudioContext, sinr: f32) -> Option<()> {
    let part = ((sinr + 10.0) / 40.0).clamp(0.0, 1.0);
    let end = audio.current_time() + 0.18;
    let (tone, volume) = (audio.create_oscillator().ok()?, audio.create_gain().ok()?);
    tone.set_type(OscillatorType::Sine);
    tone.frequency().set_value(250.0 + part * 950.0);
    volume.gain().set_value(0.15);
    volume.gain().linear_ramp_to_value_at_time(0.0, end).ok()?;
    tone.connect_with_audio_node(&volume).ok()?;
    volume.connect_with_audio_node(&audio.destination()).ok()?;
    tone.start().ok()?;
    tone.stop_with_when(end).ok()
}

fn antenna(ui: Ui, antenna: Antenna) -> &'static str {
    match antenna {
        Antenna::Unspecified => "—",
        Antenna::Internal => ui.t("Dahili", "Internal"),
        Antenna::External => ui.t("Harici", "External"),
    }
}

#[component]
pub fn AimPage() -> impl IntoView {
    let ui = use_ui();
    let updated = ui.slice(|s| s.updated);
    let measuring = ui.slice(|s| s.measuring.clone());
    let seen = RwSignal::new(Vec::<(f32, f32)>::new());
    let best = RwSignal::new(None::<(f32, f32)>);
    let sound = RwSignal::new(false);
    let audio = StoredValue::new_local(None::<AudioContext>);
    let spots = RwSignal::new(Vec::<Spot>::new());
    let name = RwSignal::new(String::new());
    let kind = RwSignal::new("0".to_string());

    let load = move || {
        spawn_local(async move {
            if let Some(found) = net::get::<Vec<Spot>>("/api/spots").await {
                let _ = spots.try_set(found);
            }
        });
    };
    let busy = Memo::new(move |_| measuring.with(Option::is_some));
    Effect::new(move |_| {
        busy.get();
        load();
    });
    Effect::new(move |_| {
        updated.get();
        let Some((rsrp, sinr)) = ui
            .live
            .with_untracked(|s| s.signal.as_ref().and_then(|s| Some((s.rsrp?, s.sinr?))))
        else {
            return;
        };
        seen.update(|seen| {
            if seen.len() >= RECENT {
                seen.remove(0);
            }
            seen.push((rsrp, sinr));
        });
        best.update(|best| {
            let (a, b) = best.unwrap_or((rsrp, sinr));
            *best = Some((a.max(rsrp), b.max(sinr)));
        });
        if sound.get_untracked() {
            audio.with_value(|audio| audio.as_ref().and_then(|audio| beep(audio, sinr)));
        }
    });
    on_cleanup(move || {
        audio.with_value(|audio| {
            if let Some(audio) = audio {
                let _ = audio.close();
            }
        });
    });

    let toggle = move |_| {
        if audio.with_value(Option::is_none) {
            audio.set_value(AudioContext::new().ok());
        }
        sound.update(|sound| *sound = !*sound);
    };
    let measure = move |event: ev::SubmitEvent| {
        event.prevent_default();
        let antenna = match kind.get_untracked().as_str() {
            "1" => Antenna::Internal,
            "2" => Antenna::External,
            _ => Antenna::Unspecified,
        };
        let form = Measure {
            name: name.get_untracked(),
            antenna,
        };
        spawn_local(async move {
            net::post("/api/measure", &form).await;
        });
    };
    let cancel = move |_| {
        spawn_local(async {
            net::post("/api/measure/cancel", &()).await;
        });
    };

    let big = move |title: &'static str,
                    unit: &'static str,
                    decimals: usize,
                    steps: &'static [f32; 5],
                    pick: fn(&(f32, f32)) -> f32| {
        let value = move || seen.with(|seen| seen.last().map(pick));
        let label = move || value().map(|value| ui.quality(quality(value, steps)));
        let number = move |value: Option<f32>| value.map_or("—".into(), |v| ui.number(v.into(), decimals));
        view! {
            <div class="big">
                <div class="m-top">
                    <span class="m-name">{title}</span>
                    <span class=move || format!("rate {}", label().map_or("", |l| l.1))>{move || label().map(|l| l.0)}</span>
                </div>
                <div class="huge">{move || number(value())} " " <small>{unit}</small></div>
                <div inner_html=move || seen.with(|seen| trace(seen, pick, steps))></div>
                <p class="muted">
                    {move || ui.t("En iyi", "Best")} " " {move || number(best.with(|best| best.as_ref().map(pick)))}
                </p>
            </div>
        }
    };
    let form = move || {
        match measuring.get() {
        Some(now) => view! {
            <div class="stack">
                <p>
                    <strong>{now.name.clone()}</strong> " "
                    {ui.t("ölçülüyor, modemi oynatma.", "is being measured, keep the router still.")}
                </p>
                <div class="meter flat">
                    <i style:width=format!("{}%", now.seconds * 100 / now.total.max(1))></i>
                </div>
                <div class="line">
                    <span class="muted">{format!("{} / {} {}", now.seconds, now.total, ui.t("sn", "s"))}</span>
                    <button class="btn plain" on:click=cancel>{ui.t("İptal", "Cancel")}</button>
                </div>
            </div>
        }
        .into_any(),
        None => view! {
            <form class="rename" on:submit=measure>
                <label>
                    {ui.t("Konum adı", "Position name")}
                    <input required maxlength="40" placeholder=ui.t("örnek: salon pencere", "e.g. living room window") bind:value=name />
                </label>
                <label>
                    {ui.t("Anten", "Antenna")}
                    <select bind:value=kind>
                        <option value="0">{ui.t("Belirtme", "Not set")}</option>
                        <option value="1">{ui.t("Dahili", "Internal")}</option>
                        <option value="2">{ui.t("Harici", "External")}</option>
                    </select>
                </label>
                <button class="btn">{ui.t("60 sn ölç", "Measure 60 s")}</button>
            </form>
        }
        .into_any(),
    }
    };
    let remove = move |id: i64| {
        spawn_local(async move {
            net::post("/api/spots/remove", &Remove { id }).await;
            load();
        });
    };
    let rows = move || {
        spots
            .get()
            .into_iter()
            .enumerate()
            .map(|(i, spot)| {
                let id = spot.id;
                view! {
                    <tr>
                        <td>{i + 1}</td>
                        <td>{spot.name}</td>
                        <td>{antenna(ui, spot.antenna)}</td>
                        <td>{ui.number(spot.sinr.into(), 1)} " dB"</td>
                        <td>{ui.number(spot.rsrp.into(), 0)} " dBm"</td>
                        <td>{spot.bands}</td>
                        <td>{ui.moment(spot.time)}</td>
                        <td><button class="link" on:click=move |_| remove(id)>{ui.t("Sil", "Delete")}</button></td>
                    </tr>
                }
            })
            .collect_view()
    };
    let comparison = move || {
        let latest = |wanted: Antenna, name: Option<&str>| {
            spots.with(|spots| {
                let matching = spots
                    .iter()
                    .filter(|s| s.antenna == wanted && name.is_none_or(|n| n == s.name));
                matching.max_by_key(|s| s.time).cloned()
            })
        };
        let outside = latest(Antenna::External, None);
        let inside = outside
            .as_ref()
            .and_then(|spot| latest(Antenna::Internal, Some(&spot.name)))
            .or_else(|| latest(Antenna::Internal, None));
        let (Some(inside), Some(outside)) = (inside, outside) else {
            return view! {
                <p class="muted">
                    {ui.t(
                        "Önce anten takılı değilken \"Dahili\", sonra takıp \"Harici\" seçerek birer ölçüm yap. Fark burada görünür.",
                        "Measure once as \"Internal\" without the antenna, then once as \"External\" with it. The difference shows up here.",
                    )}
                </p>
            }
            .into_any();
        };
        let gain = outside.sinr - inside.sinr;
        let verdict = match gain {
            g if g >= 1.0 => ui.t(
                "Harici anten daha temiz sinyal alıyor.",
                "The external antenna gets a cleaner signal.",
            ),
            g if g <= -1.0 => ui.t(
                "Dahili anten daha temiz sinyal alıyor.",
                "The internal antenna gets a cleaner signal.",
            ),
            _ => ui.t("Belirgin fark yok.", "No clear difference."),
        };
        let elsewhere = (inside.name != outside.name).then(|| {
            let warning = ui.t(
                "Bu iki ölçüm farklı konumlarda yapılmış, aynı yerde ölçersen fark antenden gelir.",
                "These were measured in different positions, use the same one to see the antenna's effect.",
            );
            view! { <p class="warn">{warning}</p> }
        });
        let row = |title: &'static str, before: f32, after: f32, decimals: usize, unit: &'static str| {
            let show = |value: f32| ui.number(value.into(), decimals);
            let sign = if after > before { "+" } else { "" };
            view! {
                <tr>
                    <td>{title}</td>
                    <td>{show(before)}</td>
                    <td>{show(after)}</td>
                    <td>{format!("{sign}{} {unit}", show(after - before))}</td>
                </tr>
            }
        };
        view! {
            <p>{verdict}</p>
            {elsewhere}
            <table>
                <thead>
                    <tr>
                        <th></th>
                        <th>{format!("{}: {}", ui.t("Dahili", "Internal"), inside.name)}</th>
                        <th>{format!("{}: {}", ui.t("Harici", "External"), outside.name)}</th>
                        <th>{ui.t("Fark", "Difference")}</th>
                    </tr>
                </thead>
                <tbody>
                    {row("SINR", inside.sinr, outside.sinr, 1, "dB")}
                    {row("RSRP", inside.rsrp, outside.rsrp, 0, "dB")}
                </tbody>
            </table>
            <p class="muted key">
                {ui.t(
                    "Modem iki anten girişini ayrı ayrı bildirmiyor, kabloların ikisinin de çalıştığı buradan anlaşılmaz.",
                    "The router does not report the two antenna ports separately, so this cannot confirm both cables work.",
                )}
            </p>
        }
        .into_any()
    };

    view! {
        <div class="top">
            <h1>{move || ui.t("Yer bul", "Find a spot")}</h1>
            <span class="muted">{move || ui.t("Değer 3 saniyede bir yenilenir. Modemi oynat, birkaç ölçüm bekle.", "Refreshes every 3 seconds. Move the router, then wait for a few readings.")}</span>
        </div>
        <main class="stack">
            <section class="panel">
                <div class="metrics">
                    {big("SINR", "dB", 1, &SINR_STEPS, |v| v.1)} {big("RSRP", "dBm", 0, &RSRP_STEPS, |v| v.0)}
                </div>
                <div class="line">
                    <button class="btn plain" aria-pressed=move || sound.get().to_string() on:click=toggle>
                        {move || if sound.get() { ui.t("Sesi kapat", "Sound off") } else { ui.t("Sesle bildir", "Sound on") }}
                    </button>
                    <button class="btn plain" on:click=move |_| best.set(None)>{move || ui.t("En iyiyi sıfırla", "Reset best")}</button>
                    <span class="muted">{move || ui.t("Ses tizleştikçe SINR yükseliyor.", "A higher tone means a higher SINR.")}</span>
                </div>
            </section>
            <section class="panel">
                <div class="ph"><h2>{move || ui.t("Konumları karşılaştır", "Compare positions")}</h2></div>
                {form}
                <Show when=move || spots.with(|spots| !spots.is_empty())>
                    <div class="scroll">
                        <table>
                            <thead>
                                <tr>
                                    <th>{move || ui.t("Sıra", "Rank")}</th>
                                    <th>{move || ui.t("Konum", "Position")}</th>
                                    <th>{move || ui.t("Anten", "Antenna")}</th>
                                    <th>"SINR"</th>
                                    <th>"RSRP"</th>
                                    <th>{move || ui.t("Bantlar", "Bands")}</th>
                                    <th>{move || ui.t("Zaman", "Time")}</th>
                                    <th></th>
                                </tr>
                            </thead>
                            <tbody>{rows}</tbody>
                        </table>
                    </div>
                    <p class="muted key">
                        {move || ui.t("Önce SINR'a, 1 dB'den yakınsa RSRP'ye göre sıralanır.", "Ranked by SINR, then by RSRP when SINR is within about 1 dB.")}
                    </p>
                </Show>
            </section>
            <section class="panel">
                <div class="ph"><h2>{move || ui.t("Harici anten farkı", "External antenna difference")}</h2></div>
                <div class="scroll">{comparison}</div>
            </section>
        </main>
    }
}

fn trace(seen: &[(f32, f32)], pick: fn(&(f32, f32)) -> f32, steps: &[f32; 5]) -> String {
    let y = |value: f32| 38.0 - ((value - steps[0]) / (steps[4] - steps[0])).clamp(0.0, 1.0) * 36.0;
    let first = RECENT.saturating_sub(seen.len());
    let points: Vec<_> = seen
        .iter()
        .enumerate()
        .map(|(i, value)| format!("{},{:.1}", (first + i) * 10 + 5, y(pick(value))))
        .collect();
    format!(
        r#"<svg class="trace" viewBox="0 0 {} 40" preserveAspectRatio="none" aria-hidden="true"><polyline points="{}" fill="none" stroke="var(--accent)" stroke-width="2" vector-effect="non-scaling-stroke"/></svg>"#,
        RECENT * 10,
        points.join(" ")
    )
}
