use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use shared::Unlock;

use crate::net;
use crate::state::use_ui;

#[component]
pub fn SettingsPage() -> impl IntoView {
    let ui = use_ui();
    let settings = ui.slice(|s| s.settings.clone());
    let lan = ui.slice(|s| s.lan.clone());
    let quota = RwSignal::new(settings.get_untracked().quota_gb.to_string());
    let tried = RwSignal::new(None::<bool>);
    let save_quota = move |event: ev::SubmitEvent| {
        event.prevent_default();
        if let Ok(quota_gb) = quota.get_untracked().parse() {
            let mut changed = settings.get_untracked();
            changed.quota_gb = quota_gb;
            ui.save(changed);
        }
    };
    let notify = move |event| {
        let mut changed = settings.get_untracked();
        changed.notify = event_target_checked(&event);
        ui.save(changed);
    };
    let attempt = move |_| {
        spawn_local(async move {
            tried.set(Some(net::post("/api/notify", &()).await));
        });
    };
    let saved = move || quota.get() == settings.with(|s| s.quota_gb.to_string());
    view! {
        <div class="top"><h1>{move || ui.t("Ayarlar", "Settings")}</h1>
            <span class="muted">{move || ui.t("Yalnızca paneli etkiler, modeme bir şey yazılmaz.", "These only affect the panel, nothing is written to the router.")}</span>
        </div>
        <main class="stack narrow">
            <section class="panel">
                <div class="ph"><h2>{move || ui.t("Aylık kota", "Monthly quota")}</h2></div>
                <form class="rename" on:submit=save_quota>
                    <label>"GB" <input type="number" min="1" max="100000" required bind:value=quota /></label>
                    <button class="btn" disabled=saved>{move || ui.t("Kaydet", "Save")}</button>
                </form>
                <p class="muted key">{move || ui.t("%80, %95 ve %100'e gelince olay kaydına yazılır.", "Reaching 80%, 95% and 100% is written to the event log.")}</p>
            </section>
            <section class="panel">
                <div class="ph"><h2>{move || ui.t("Bildirimler", "Notifications")}</h2></div>
                <label class="check">
                    <input type="checkbox" prop:checked=move || settings.with(|s| s.notify) on:change=notify />
                    {move || ui.t("Bilgisayarda bildirim göster", "Show notifications on the computer")}
                </label>
                <p class="muted key">{move || ui.t("Kopma, geri gelme, yeni cihaz ve kota uyarıları. Program açık olduğu sürece çalışır.", "Drops, reconnects, new devices and quota warnings, while the program is running.")}</p>
                <div class="line">
                    <button class="btn plain" on:click=attempt>{move || ui.t("Deneme gönder", "Send a test")}</button>
                    <span class="muted" role="status">
                        {move || tried.get().map(|ok| if ok { ui.t("Gönderildi", "Sent") } else { ui.t("Gösterilemedi", "Could not be shown") })}
                    </span>
                </div>
            </section>
            <section class="panel">
                <div class="ph"><h2>{move || ui.t("Telefondan erişim", "Phone access")}</h2></div>
                {move || match lan.get() {
                    Some(address) => view! {
                        <p>{ui.t("Açık. Aynı ağdaki telefondan bu adrese gir:", "On. Open this address on a phone in the same network:")}</p>
                        <p><strong>{address}</strong></p>
                        <p class="muted key">{ui.t("Bağlantı şifrelenmez, yalnızca kendi ağında kullan.", "The connection is not encrypted, use it only on your own network.")}</p>
                    }.into_any(),
                    None => view! {
                        <p>{ui.t("Kapalı. Açmak için programı şöyle başlat:", "Off. To turn it on, start the program with:")}</p>
                        <p><code>"cargo run --release -- --lan"</code></p>
                    }.into_any(),
                }}
            </section>
            <section class="panel">
                <div class="ph"><h2>{move || ui.t("Tanılama raporu", "Diagnostic report")}</h2></div>
                <p class="muted">{move || ui.t("Sinyal, olaylar ve hız testleri. Hücre, IP, MAC ve cihaz adları çıkarılır.", "Signal, events and speed tests. Cell, IP, MAC and device names are left out.")}</p>
                <div class="line"><a class="btn plain" href="/api/report" download="superbox-report.json">{move || ui.t("Raporu indir", "Download report")}</a></div>
            </section>
        </main>
    }
}

#[component]
pub fn UnlockPage() -> impl IntoView {
    let ui = use_ui();
    let password = RwSignal::new(String::new());
    let wrong = RwSignal::new(false);
    let submit = move |event: ev::SubmitEvent| {
        event.prevent_default();
        let form = Unlock {
            password: password.get_untracked(),
        };
        password.set(String::new());
        spawn_local(async move {
            if net::post("/api/unlock", &form).await {
                let _ = window().location().reload();
            } else {
                wrong.set(true);
            }
        });
    };
    view! {
        <section class="panel login">
            <div class="ph"><h1>{move || ui.t("Panel şifresi", "Panel password")}</h1></div>
            <p class="muted">{move || ui.t("Programı başlatırken belirlediğin şifre, modem şifresi değil.", "The one you chose when starting the program, not the router's.")}</p>
            <form on:submit=submit>
                <label>
                    {move || ui.t("Şifre", "Password")}
                    <input type="password" autocomplete="current-password" required bind:value=password />
                </label>
                <button class="btn">{move || ui.t("Aç", "Open")}</button>
                <Show when=move || wrong.get()>
                    <p class="bad" role="alert">{move || ui.t("Açılmadı. 5 yanlıştan sonra 1 dakika beklenir.", "Not opened. After 5 wrong tries there is a 1 minute pause.")}</p>
                </Show>
            </form>
        </section>
    }
}
