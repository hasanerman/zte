use std::time::Duration;

use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use shared::{Event, Login, Notice, Quality, RSRP_STEPS, Rename, SINR_STEPS, Session, Snapshot, quality};

use crate::aim::AimPage;
use crate::modem::{ModemPage, PendingNote};
use crate::net;
use crate::panels::{CellPanel, DevicesPanel, EventsPanel, PingPanel, SignalPanel, UsagePanel, event_rows};
use crate::settings::{SettingsPage, UnlockPage};
use crate::sms::SmsPage;
use crate::speed::SpeedPage;
use crate::state::{Page, Ui, now, use_ui};
use crate::timeline::Timeline;

impl Page {
    pub fn hash(self) -> &'static str {
        match self {
            Page::Overview => "#overview",
            Page::Aim => "#spot",
            Page::Speed => "#speed",
            Page::History => "#history",
            Page::Devices => "#devices",
            Page::Sms => "#sms",
            Page::Modem => "#router",
            Page::Settings => "#settings",
        }
    }

    fn current() -> Self {
        let hash = window().location().hash().unwrap_or_default();
        [
            Page::Aim,
            Page::Speed,
            Page::History,
            Page::Devices,
            Page::Sms,
            Page::Modem,
            Page::Settings,
        ]
        .into_iter()
        .find(|page| page.hash() == hash)
        .unwrap_or(Page::Overview)
    }
}

fn is_here() -> bool {
    let host = window().location().hostname().unwrap_or_default();
    host == "127.0.0.1" || host == "localhost"
}

fn saved(key: &str) -> Option<String> {
    window().local_storage().ok()??.get_item(key).ok()?
}

fn save(key: &str, value: &str) {
    if let Ok(Some(storage)) = window().local_storage() {
        let _ = storage.set_item(key, value);
    }
}

fn prefers_dark() -> bool {
    window()
        .match_media("(prefers-color-scheme: dark)")
        .ok()
        .flatten()
        .is_some_and(|query| query.matches())
}

#[component]
pub fn App() -> impl IntoView {
    let ui = Ui {
        english: RwSignal::new(saved("language").is_none_or(|language| language == "en")),
        dark: RwSignal::new(saved("theme").map_or_else(prefers_dark, |theme| theme == "dark")),
        page: RwSignal::new(Page::current()),
        live: RwSignal::new(Snapshot::default()),
        loaded: RwSignal::new(false),
        offline: RwSignal::new(false),
        locked: RwSignal::new(false),
        now: RwSignal::new(now()),
    };
    provide_context(ui);

    let listen = move || {
        net::listen(move |snapshot| {
            ui.offline.set(snapshot.is_none());
            if let Some(snapshot) = snapshot {
                ui.live.set(snapshot);
                ui.loaded.set(true);
            }
        });
    };
    if is_here() {
        listen();
    } else {
        spawn_local(async move {
            if net::allowed().await {
                listen()
            } else {
                ui.locked.set(true)
            }
        });
    }
    set_interval(move || ui.now.set(now()), Duration::from_secs(1));
    let _ = window_event_listener(ev::hashchange, move |_| ui.page.set(Page::current()));
    Effect::new(move |_| {
        if let Some(root) = document().document_element() {
            let _ = root.set_attribute("data-theme", if ui.dark.get() { "dark" } else { "light" });
            let _ = root.set_attribute("lang", if ui.english.get() { "en" } else { "tr" });
        }
    });

    // don't rebuild the page on every update
    let loaded = Memo::new(move |_| ui.loaded.get());
    // notifications follow the page language
    Effect::new(move |_| {
        let english = ui.english.get();
        if is_here() && loaded.get() {
            let settings = ui.live.with_untracked(|s| s.settings.clone());
            if settings.english != english {
                ui.save(settings);
            }
        }
    });

    let signed_out = ui.slice(|s| s.session == Session::SignedOut);
    let content = move || {
        if ui.locked.get() {
            return view! { <UnlockPage /> }.into_any();
        }
        if !loaded.get() {
            return view! { <p class="muted">{ui.t("Açılıyor", "Loading")}</p> }.into_any();
        }
        if signed_out.get() {
            return view! { <LoginPage /> }.into_any();
        }
        match ui.page.get() {
            Page::Overview => view! { <Overview /> }.into_any(),
            Page::Aim => view! { <AimPage /> }.into_any(),
            Page::Speed => view! { <SpeedPage /> }.into_any(),
            Page::Sms | Page::Modem if !is_here() => view! {
                <p>{ui.t("Bu bölüm yalnızca panelin çalıştığı bilgisayardan açılır.", "This section only opens on the computer running the panel.")}</p>
            }
            .into_any(),
            Page::Sms => view! { <SmsPage /> }.into_any(),
            Page::Modem => view! { <ModemPage /> }.into_any(),
            Page::Settings => view! { <SettingsPage /> }.into_any(),
            Page::History => view! { <HistoryPage /> }.into_any(),
            Page::Devices => view! { <DevicesPage /> }.into_any(),
        }
    };

    view! {
        <div class="app">
            <Sidebar />
            <div class="page">
                <Notices />
                {is_here().then(|| view! { <PendingNote /> })}
                {content}
                <div class="phone"><Preferences /></div>
            </div>
        </div>
    }
}

#[component]
fn Preferences() -> impl IntoView {
    let ui = use_ui();
    let theme = move |_| {
        ui.dark.update(|dark| *dark = !*dark);
        save("theme", if ui.dark.get_untracked() { "dark" } else { "light" });
    };
    let language = move |_| {
        ui.english.update(|english| *english = !*english);
        save("language", if ui.english.get_untracked() { "en" } else { "tr" });
    };
    let label = move || match ui.dark.get() {
        true => ui.t("Açık tema", "Light theme"),
        false => ui.t("Koyu tema", "Dark theme"),
    };
    view! {
        <div class="prefs">
            <button on:click=theme>{label}</button>
            <button on:click=language>{move || ui.t("English", "Türkçe")}</button>
        </div>
    }
}

#[component]
fn Sidebar() -> impl IntoView {
    let ui = use_ui();
    let link = move |page: Page, icon: &'static str, turkish: &'static str, english: &'static str| {
        view! {
            <a href=page.hash() aria-current=move || (ui.page.get() == page).then_some("page")>
                <svg viewBox="0 0 20 20" aria-hidden="true" inner_html=icon></svg>
                {move || ui.t(turkish, english)}
            </a>
        }
    };
    view! {
        <aside class="side">
            <div class="brand">"Superbox"</div>
            <div class="model">"ZTE MF297D"</div>
            <nav aria-label=move || ui.t("Bölümler", "Sections")>
                {link(Page::Overview, r#"<path d="M3 17v-4M8 17V9M13 17V6M18 17V3"/>"#, "Genel", "Overview")}
                {link(Page::Aim, r#"<circle cx="10" cy="10" r="7"/><circle cx="10" cy="10" r="2.5"/><path d="M10 1v3M10 16v3M1 10h3M16 10h3"/>"#, "Yer bul", "Find spot")}
                {link(Page::Speed, r#"<path d="M3 15a8 8 0 1 1 14 0M10 11l4-4"/>"#, "Hız", "Speed")}
                {link(Page::History, r#"<path d="M2 13l4-5 4 3 7-8M2 17h16"/>"#, "Geçmiş", "History")}
                {link(
                    Page::Devices,
                    r#"<rect x="2" y="4" width="11" height="9" rx="1"/><path d="M5 17h5"/><rect x="15" y="8" width="4" height="9" rx="1"/>"#,
                    "Cihazlar",
                    "Devices",
                )}
                {is_here().then(|| link(Page::Sms, r#"<path d="M3 4h14v10H8l-4 3v-3H3z"/>"#, "SMS", "SMS"))}
                {is_here().then(|| link(Page::Modem, r#"<rect x="2" y="10" width="16" height="6" rx="1"/><path d="M5 13h1M9 13h1M14 10V3"/>"#, "Modem", "Router"))}
                {link(Page::Settings, r#"<path d="M2 5h9M15 5h3M2 15h3M9 15h9"/><circle cx="13" cy="5" r="2"/><circle cx="7" cy="15" r="2"/>"#, "Ayarlar", "Settings")}
            </nav>
            <div class="foot"><Preferences /></div>
        </aside>
    }
}

#[component]
fn Notices() -> impl IntoView {
    let ui = use_ui();
    let demo = ui.slice(|s| s.demo);
    let notice = ui.slice(|s| s.notice.clone());
    let retry = move |_| {
        spawn_local(async {
            net::post("/api/retry", &()).await;
        });
    };
    let shown = move || {
        if ui.offline.get() {
            return Some(
                view! {
                    <div class="note" role="status">
                        {ui.t("Panel programı kapalı, yeniden bağlanmaya çalışıyor.", "The panel program is not running, trying to reconnect.")}
                    </div>
                }
                .into_any(),
            );
        }
        let (text, detail, button) = match notice.get()? {
            Notice::WrongPassword => (
                ui.t(
                    "Kullanıcı adı ya da şifre yanlış.",
                    "Wrong user name or password.",
                ),
                None,
                false,
            ),
            Notice::LoginFailed => (
                ui.t("Modem girişi kabul etmedi.", "The router refused the login."),
                None,
                false,
            ),
            Notice::Locked(detail) => (
                ui.t(
                    "Modem kilitlenmesin diye giriş denenmedi.",
                    "Login was not tried, to avoid a lockout.",
                ),
                Some(detail),
                false,
            ),
            Notice::Busy => (
                ui.t(
                    "Modemde başka bir oturum açık. 5 dakika sonra yeniden denenecek.",
                    "Another session is open on the router. Trying again in 5 minutes.",
                ),
                None,
                true,
            ),
            Notice::SessionClosed => (
                ui.t(
                    "Modem oturumu kapattı, kendi arayüzü açılmış olabilir. Birazdan yeniden bağlanılacak.",
                    "The router closed the session, its own page may be open. Reconnecting shortly.",
                ),
                None,
                true,
            ),
            Notice::Restarting => (
                ui.t(
                    "Modem yeniden başlıyor, birkaç dakika sürebilir.",
                    "The router is restarting, this can take a few minutes.",
                ),
                None,
                true,
            ),
            Notice::Router(detail) => (
                ui.t(
                    "Modeme ulaşılamıyor, yeniden deneniyor.",
                    "Cannot reach the router, retrying.",
                ),
                Some(detail),
                true,
            ),
        };
        Some(
            view! {
                <div class="note" role="status">
                    <span>{text}</span>
                    {detail.map(|detail| view! { <small>{detail}</small> })}
                    {button
                        .then(|| {
                            view! { <button class="btn plain" on:click=retry>{ui.t("Şimdi dene", "Try now")}</button> }
                        })}
                </div>
            }
            .into_any(),
        )
    };
    view! {
        <Show when=move || demo.get()>
            <p class="demo">
                {move || ui.t("Demo: ekrandaki bütün değerler örnektir, modemden gelmiyor.", "Demo: every value on screen is made up, none come from the router.")}
            </p>
        </Show>
        {shown}
    }
}

#[component]
fn LoginPage() -> impl IntoView {
    let ui = use_ui();
    if is_here() {
        view! { <LoginForm /> }.into_any()
    } else {
        view! {
            <p>{move || ui.t("Modeme giriş yapılmamış. Şifreyi panelin çalıştığı bilgisayardan gir.", "Not signed in to the router. Enter the password on the computer running the panel.")}</p>
        }
        .into_any()
    }
}

#[component]
fn LoginForm() -> impl IntoView {
    let ui = use_ui();
    let user = RwSignal::new("admin".to_string());
    let password = RwSignal::new(String::new());
    let submit = move |event: ev::SubmitEvent| {
        event.prevent_default();
        let form = Login {
            user: user.get_untracked(),
            password: password.get_untracked(),
        };
        password.set(String::new());
        spawn_local(async move {
            net::post("/api/login", &form).await;
        });
    };
    view! {
        <section class="panel login">
            <div class="ph"><h1>{move || ui.t("Modeme bağlan", "Connect to the router")}</h1></div>
            <p class="muted">
                {move || {
                    ui.t(
                        "Modemin kendi arayüzünde kullandığın bilgiler. Şifre yalnızca program açıkken bellekte durur, diske yazılmaz.",
                        "The same details as the router's own page. The password stays in memory while the program runs and is never written to disk.",
                    )
                }}
            </p>
            <form on:submit=submit>
                <label>
                    {move || ui.t("Kullanıcı adı", "User name")}
                    <input autocomplete="username" required bind:value=user />
                </label>
                <label>
                    {move || ui.t("Şifre", "Password")}
                    <input type="password" autocomplete="current-password" required bind:value=password />
                </label>
                <button class="btn">{move || ui.t("Bağlan", "Connect")}</button>
            </form>
        </section>
    }
}

fn headline(ui: Ui, snapshot: &Snapshot) -> String {
    let Some(signal) = &snapshot.signal else {
        return ui.t("Modemden veri bekleniyor", "Waiting for the router").into();
    };
    let Some(strength) = signal.rsrp.map(|v| quality(v, &RSRP_STEPS)) else {
        return ui.t("Sinyal bilgisi yok", "No signal information").into();
    };
    let strength = match strength {
        Quality::Great | Quality::Good => ui.t("Sinyal güçlü", "Strong signal"),
        Quality::Fair => ui.t("Sinyal gücü orta", "Fair signal"),
        Quality::Weak => ui.t("Sinyal zayıf", "Weak signal"),
    };
    let clarity = signal.sinr.map(|v| match quality(v, &SINR_STEPS) {
        Quality::Great | Quality::Good => ui.t(", temizliği iyi", ", good clarity"),
        Quality::Fair => ui.t(", temizliği orta", ", fair clarity"),
        Quality::Weak => ui.t(", çok gürültülü", ", very noisy"),
    });
    format!("{strength}{}", clarity.unwrap_or_default())
}

#[component]
fn Overview() -> impl IntoView {
    let ui = use_ui();
    let title = Memo::new(move |_| ui.live.with(|s| headline(ui, s)));
    let network = ui.slice(|s| {
        s.signal
            .as_ref()
            .map(|s| (format!("{} {}", s.operator, s.network), s.connected))
    });
    let rates = ui.slice(|s| s.usage.as_ref().map(|u| (u.receive_rate, u.send_rate)));
    let updated = ui.slice(|s| s.updated);
    let connection = move || {
        network.get().map(|(name, connected)| {
            let (text, color) = if connected {
                (ui.t("bağlı", "connected"), "good")
            } else {
                (ui.t("bağlı değil", "not connected"), "bad")
            };
            view! { <span>{name} ", " <span class=color>{text}</span></span> }
        })
    };
    let speed = move || {
        rates.get().map(|(down, up)| {
            let (d, u) = (ui.t("indirme", "down"), ui.t("yükleme", "up"));
            view! { <span class="muted">{format!("{d} {}, {u} {}", ui.rate(down), ui.rate(up))}</span> }
        })
    };
    let age = move || {
        updated.get().map(|time| {
            let age = ui.duration((ui.now.get() - time).max(0));
            if ui.english.get() {
                format!("updated {age} ago")
            } else {
                format!("{age} önce güncellendi")
            }
        })
    };
    view! {
        <div class="top"><h1>{title}</h1>{connection}{speed}<span class="muted upd">{age}</span></div>
        <main class="grid">
            <div class="col"><SignalPanel /><Timeline /></div>
            <div class="col"><UsagePanel /><PingPanel /><CellPanel /></div>
            <div class="two"><DevicesPanel /><EventsPanel /></div>
        </main>
    }
}

#[component]
fn HistoryPage() -> impl IntoView {
    let ui = use_ui();
    let events = RwSignal::new(None::<Vec<Event>>);
    let recent = ui.slice(|s| s.events.clone());
    Effect::new(move |_| {
        recent.get();
        spawn_local(async move {
            let found = net::get::<Vec<Event>>("/api/events").await;
            let _ = events.try_set(Some(found.unwrap_or_default()));
        });
    });
    view! {
        <div class="top"><h1>{move || ui.t("Geçmiş", "History")}</h1></div>
        <main class="stack">
            <Timeline export=true />
            <section class="panel">
                <div class="ph">
                    <h2>{move || ui.t("Olaylar", "Events")}</h2>
                    <span class="muted">{move || ui.t("90 gün saklanır", "kept for 90 days")}</span>
                </div>
                <ul class="rows ev wide">{move || events.get().map(|events| event_rows(ui, events))}</ul>
            </section>
        </main>
    }
}

#[component]
fn DevicesPage() -> impl IntoView {
    let ui = use_ui();
    let devices = ui.slice(|s| s.devices.clone().unwrap_or_default());
    let editing = RwSignal::new(None::<(String, String)>);
    let name = RwSignal::new(String::new());
    let submit = move |event: ev::SubmitEvent| {
        event.prevent_default();
        if let Some((mac, _)) = editing.get_untracked() {
            let form = Rename {
                mac,
                name: name.get_untracked(),
            };
            spawn_local(async move {
                net::post("/api/rename", &form).await;
            });
        }
        editing.set(None);
    };
    let form = move || {
        editing.get().map(|(_, old)| {
            view! {
                <form class="rename" on:submit=submit>
                    <label>
                        {format!("{}: {old}", ui.t("Yeni ad", "New name"))} <input maxlength="40" autofocus bind:value=name />
                    </label>
                    <button class="btn">{ui.t("Kaydet", "Save")}</button>
                    <button type="button" class="btn plain" on:click=move |_| editing.set(None)>
                        {ui.t("Vazgeç", "Cancel")}
                    </button>
                </form>
            }
        })
    };
    let rows = move || {
        devices
            .get()
            .into_iter()
            .map(|device| {
                let shown = ui.device_name(&device.name);
                let edit = {
                    let (mac, shown, current) = (device.mac.clone(), shown.clone(), device.name.clone());
                    move |_| {
                        name.set(current.clone());
                        editing.set(Some((mac.clone(), shown.clone())));
                    }
                };
                view! {
                    <tr>
                        <td>
                            {shown}
                            {device.new.then(|| view! { <span class="tag">{ui.t("Yeni", "New")}</span> })}
                        </td>
                        <td>{ui.link(device.link)}</td>
                        <td>{device.ip}</td>
                        <td>{device.mac}</td>
                        <td>{device.seconds.map(|s| ui.duration(s as i64))}</td>
                        <td><button class="link" on:click=edit>{ui.t("Adlandır", "Rename")}</button></td>
                    </tr>
                }
            })
            .collect_view()
    };
    view! {
        <div class="top"><h1>{move || ui.t("Cihazlar", "Devices")}</h1>
            <span class="muted">{move || format!("{} {}", devices.with(Vec::len), ui.t("bağlı", "connected"))}</span>
        </div>
        <main class="panel">
            {form}
            <div class="scroll">
                <table>
                    <thead>
                        <tr>
                            <th>{move || ui.t("Ad", "Name")}</th>
                            <th>{move || ui.t("Bağlantı", "Connection")}</th>
                            <th>"IP"</th>
                            <th>"MAC"</th>
                            <th>{move || ui.t("Süre", "Time")}</th>
                            <th></th>
                        </tr>
                    </thead>
                    <tbody>{rows}</tbody>
                </table>
            </div>
        </main>
    }
}
