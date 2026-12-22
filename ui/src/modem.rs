use leptos::ev;
use leptos::html::Dialog;
use leptos::prelude::*;
use leptos::task::spawn_local;
use shared::{Change, ChangeError, Mode, Modem, Outcome, Wifi};

use crate::net;
use crate::state::{Ui, use_ui};

const MODES: [Mode; 3] = [Mode::Auto, Mode::Lte, Mode::Wcdma];

#[derive(Clone, PartialEq)]
enum Asked {
    Write { from: Change, to: Change },
    Undo { from: Option<Change>, to: Change },
    Restart,
}

pub fn error_text(ui: Ui, error: &ChangeError) -> String {
    match error {
        ChangeError::SignedOut => ui.t("Şu an modeme bağlı değil.", "Not connected to the router right now."),
        ChangeError::Waiting => ui.t("Önce denemedeki ayarı sonuçlandır.", "Finish the setting being tried first."),
        ChangeError::Unreadable => ui.t(
            "Modem bu bilgiyi beklenen biçimde vermedi, bir şey yazılmadı.",
            "The router did not report this in the expected form, nothing was written.",
        ),
        ChangeError::Stale => ui.t(
            "Ayar bu arada değişmiş, bir şey yazılmadı. Şimdiki hale bakıp yeniden dene.",
            "The setting changed meanwhile, nothing was written. Check it and try again.",
        ),
        ChangeError::Same => ui.t("Modem zaten bu ayarda.", "The router already has this setting."),
        ChangeError::Invalid => ui.t(
            "Bu değer kabul edilmiyor. Ad en çok 32, şifre 8-63 karakter; Türkçe harf ve \" ' \\ & ; < > $ ` , olmaz.",
            "This value is not accepted. Name up to 32, password 8-63 characters, plain letters, without \" ' \\ & ; < > $ ` ,",
        ),
        ChangeError::Steering => ui.t(
            "2,4 ve 5 GHz birleşik çalışıyor, bu halde panelden değiştirilmiyor.",
            "2.4 and 5 GHz are combined, the panel does not change them in this state.",
        ),
        ChangeError::Refused => ui.t("Modem komutu reddetti.", "The router refused the command."),
        ChangeError::Router(detail) => {
            return format!("{} {detail}", ui.t("Modemden cevap alınamadı:", "No answer from the router:"));
        }
    }
    .into()
}

fn outcome_text(ui: Ui, outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Kept => ui.t("Yeni ayar kaldı.", "The new setting was kept."),
        Outcome::Reverted => ui.t("Eski ayara dönüldü.", "The old setting is back."),
        Outcome::TimedOut => ui.t(
            "Onay gelmedi, eski ayara dönüldü.",
            "Nobody confirmed, the old setting is back.",
        ),
        Outcome::NoConnection => ui.t(
            "İnternet geri gelmedi, eski ayara dönüldü.",
            "The internet did not come back, the old setting is back.",
        ),
        Outcome::NotApplied => ui.t(
            "Modem yeni ayarı uygulamadı, eski ayar geçerli.",
            "The router did not apply the new setting, the old one is in use.",
        ),
        Outcome::Interrupted => ui.t(
            "Program yarıda kapanmıştı, eski ayara dönüldü.",
            "The program had stopped midway, the old setting is back.",
        ),
    }
}

fn risk(ui: Ui, asked: &Asked) -> &'static str {
    match asked {
        Asked::Restart => ui.t(
            "İnternet ve Wi-Fi birkaç dakika kesilir. Modem kendiliğinden açılmazsa fişini çekip takman gerekir, evde değilsen yapma.",
            "Internet and Wi-Fi go down for a few minutes. If the router does not come back you must replug it, so do not do this while away.",
        ),
        Asked::Write { to, .. } | Asked::Undo { to, .. } if to.is_wifi() => ui.t(
            "Wi-Fi'daki cihazlar kopar. Bu bilgisayar da Wi-Fi'daysa panel modeme ulaşamaz ve eski ayara kendiliğinden dönemez. Kabloyla bağlıyken yap.",
            "Wi-Fi devices disconnect. If this computer is on Wi-Fi too, the panel loses the router and cannot revert by itself. Use a cable.",
        ),
        _ => ui.t(
            "İnternet kesilebilir. 90 saniye geri gelmezse ya da 3 dakikada onaylamazsan eski ayara dönülür. Evde değilsen yapma.",
            "The internet may drop. If it is gone for 90 seconds, or you do not confirm in 3 minutes, the old setting returns. Do not do this while away.",
        ),
    }
}

fn detail(ui: Ui, change: &Change, new_password: bool) -> String {
    let mut text = change.value(ui.english.get());
    if new_password {
        text += ui.t(", yeni şifre", ", new password");
    }
    text
}

#[component]
pub fn PendingNote() -> impl IntoView {
    let ui = use_ui();
    let pending = ui.slice(|s| s.pending.clone());
    let failed = RwSignal::new(None::<ChangeError>);
    let send = move |path: &'static str| {
        spawn_local(async move {
            let _ = failed.try_set(net::ask::<_, ()>(path, &()).await.err());
        });
    };
    move || {
        pending.get().map(|pending| {
            let english = ui.english.get();
            let title = format!(
                "{}: {} → {}",
                pending.to.title(english),
                pending.from.value(english),
                pending.to.value(english)
            );
            let until = pending.until;
            let state = move || {
                if pending.reverting {
                    ui.t("Eski ayara dönülüyor.", "Going back to the old setting.").to_string()
                } else if pending.applied {
                    let left = (until - ui.now.get()).max(0);
                    let text = ui.t("sn içinde onaylamazsan eskisine döner.", "s left to confirm before it is reverted.");
                    format!("{left} {text}")
                } else {
                    ui.t("Modemin uygulaması bekleniyor.", "Waiting for the router to apply it.").to_string()
                }
            };
            view! {
                <div class="note" role="status">
                    <strong>{title}</strong>
                    <span aria-live="off">{state}</span>
                    <button class="btn" disabled=!pending.applied || pending.reverting on:click=move |_| send("/api/keep")>
                        {ui.t("Kalsın", "Keep")}
                    </button>
                    <button class="btn plain" disabled=pending.reverting on:click=move |_| send("/api/revert")>
                        {ui.t("Geri al", "Revert")}
                    </button>
                    {move || failed.get().map(|error| view! { <span class="bad">{error_text(ui, &error)}</span> })}
                </div>
            }
        })
    }
}

#[component]
pub fn ModemPage() -> impl IntoView {
    let ui = use_ui();
    let modem = ui.slice(|s| s.modem.clone());
    let undo = ui.slice(|s| s.undo.clone());
    let outcome = ui.slice(|s| s.outcome);
    let busy = ui.slice(|s| s.pending.is_some());
    let asked = RwSignal::new(None::<Asked>);
    let failed = RwSignal::new(None::<ChangeError>);
    let sending = RwSignal::new(false);
    let dialog = NodeRef::<Dialog>::new();

    Effect::new(move |_| {
        let Some(dialog) = dialog.get() else { return };
        match asked.with(Option::is_some) {
            true if !dialog.open() => drop(dialog.show_modal()),
            false if dialog.open() => dialog.close(),
            _ => {}
        }
    });
    let confirm = move |_| {
        let Some(action) = asked.get_untracked() else {
            return;
        };
        sending.set(true);
        spawn_local(async move {
            let done = match &action {
                Asked::Write { to, .. } => net::ask::<_, ()>("/api/change", to).await,
                Asked::Undo { .. } => net::ask("/api/undo", &()).await,
                Asked::Restart => net::ask("/api/restart", &()).await,
            };
            let _ = failed.try_set(done.err());
            let _ = sending.try_set(false);
            let _ = asked.try_set(None);
        });
    };
    let ask_undo = move |to: Change| {
        let from = modem.get_untracked().and_then(|modem| current(&modem, &to));
        asked.set(Some(Asked::Undo { from, to }));
    };

    view! {
        <div class="top"><h1>{move || ui.t("Modem", "Router")}</h1>
            <span class="muted">{move || ui.t("Buradaki düğmeler modeme yazar.", "The buttons here write to the router.")}</span>
        </div>
        <p class="note">{move || ui.t(
            "Komutlar modemin kendi arayüz kodundan alındı ama bu modemde henüz denenmedi. İlk denemeyi modemin yanındayken yap.",
            "The commands come from the router's own page code but have not been tried on this router yet. Be next to it the first time.",
        )}</p>
        <div role="status">
            {move || failed.get().map(|error| view! { <p class="note bad">{error_text(ui, &error)}</p> })}
            {move || outcome.get().filter(|_| failed.with(Option::is_none)).map(|outcome| view! { <p class="note">{outcome_text(ui, outcome)}</p> })}
        </div>
        <main class="stack narrow">
            {move || match modem.get() {
                None => view! { <p class="muted">{ui.t("Modem ayarları okunuyor.", "Reading the router settings.")}</p> }.into_any(),
                Some(modem) => {
                    let wifi = modem.wifi.clone();
                    view! {
                        <ModePanel mode=modem.mode asked busy />
                        <BandsPanel modem=modem.clone() asked busy />
                        {if modem.steering {
                            view! { <WifiNote text=error_text(ui, &ChangeError::Steering) /> }.into_any()
                        } else if wifi.is_empty() {
                            view! { <WifiNote text=ui.t("Modem Wi-Fi ayarlarını bildirmedi.", "The router did not report its Wi-Fi settings.").to_string() /> }.into_any()
                        } else {
                            wifi.into_iter().map(|wifi| view! { <WifiPanel wifi asked busy /> }).collect_view().into_any()
                        }}
                    }.into_any()
                }
            }}
            {move || undo.get().map(|change| {
                let english = ui.english.get();
                let text = format!("{}: {}", change.title(english), change.value(english));
                view! {
                    <section class="panel">
                        <div class="ph"><h2>{ui.t("Önceki ayar", "Previous setting")}</h2></div>
                        <p>{text}</p>
                        <div class="line">
                            <button class="btn plain" disabled=move || busy.get() on:click=move |_| ask_undo(change.clone())>
                                {ui.t("Buna geri dön", "Go back to this")}
                            </button>
                        </div>
                    </section>
                }
            })}
            <section class="panel">
                <div class="ph"><h2>{move || ui.t("Yeniden başlat", "Restart")}</h2></div>
                <p class="muted">{move || ui.t("İnternet ve Wi-Fi birkaç dakika kesilir.", "Internet and Wi-Fi go down for a few minutes.")}</p>
                <div class="line">
                    <button class="btn plain" disabled=move || busy.get() on:click=move |_| asked.set(Some(Asked::Restart))>
                        {move || ui.t("Modemi yeniden başlat", "Restart the router")}
                    </button>
                </div>
            </section>
        </main>
        <dialog node_ref=dialog aria-labelledby="question" on:close=move |_| asked.set(None)>
            {move || asked.get().map(|action| {
                let english = ui.english.get();
                let title = match &action {
                    Asked::Write { to, .. } | Asked::Undo { to, .. } => to.title(english),
                    Asked::Restart => ui.t("Modem yeniden başlatılsın mı?", "Restart the router?"),
                };
                let rows = match &action {
                    Asked::Write { from, to } => {
                        let password = matches!(to, Change::Wifi { password: Some(_), .. });
                        Some((detail(ui, from, false), detail(ui, to, password)))
                    }
                    Asked::Undo { from, to } => {
                        let from = from.as_ref().map_or_else(|| "—".to_string(), |from| detail(ui, from, false));
                        let old_password = if matches!(to, Change::Wifi { .. }) {
                            ui.t(", önceki şifre", ", previous password")
                        } else {
                            ""
                        };
                        Some((from, detail(ui, to, false) + old_password))
                    }
                    Asked::Restart => None,
                };
                view! {
                    <h2 id="question">{title}</h2>
                    {rows.map(|(from, to)| view! {
                        <dl>
                            <div><dt>{ui.t("Şimdi", "Now")}</dt><dd>{from}</dd></div>
                            <div><dt>{ui.t("Yeni", "New")}</dt><dd>{to}</dd></div>
                        </dl>
                    })}
                    <p class="warn">{risk(ui, &action)}</p>
                    <div class="line">
                        <button class="btn plain" autofocus on:click=move |_| asked.set(None)>{ui.t("Vazgeç", "Cancel")}</button>
                        <button class="btn" disabled=move || sending.get() on:click=confirm>
                            {match action {
                                Asked::Restart => ui.t("Yeniden başlat", "Restart"),
                                _ => ui.t("Modeme yaz", "Write to router"),
                            }}
                        </button>
                    </div>
                }
            })}
        </dialog>
    }
}

fn current(modem: &Modem, change: &Change) -> Option<Change> {
    let wifi = |chip: u8| modem.wifi.iter().find(|wifi| wifi.chip == chip);
    match change {
        Change::Mode(_) => modem.mode.map(Change::Mode),
        Change::Bands(_) => Some(Change::Bands(modem.bands.clone())),
        Change::Wifi { chip, .. } => wifi(*chip).map(shown),
        Change::WifiPower { chip, .. } => wifi(*chip).map(|wifi| Change::WifiPower {
            chip: *chip,
            on: wifi.on,
        }),
    }
}

fn shown(wifi: &Wifi) -> Change {
    Change::Wifi {
        chip: wifi.chip,
        name: wifi.name.clone(),
        hidden: wifi.hidden,
        password: None,
    }
}

#[component]
fn ModePanel(mode: Option<Mode>, asked: RwSignal<Option<Asked>>, busy: Memo<bool>) -> impl IntoView {
    let ui = use_ui();
    let picked = RwSignal::new(mode);
    let submit = move |_| {
        if let (Some(from), Some(to)) = (mode, picked.get_untracked()) {
            asked.set(Some(Asked::Write {
                from: Change::Mode(from),
                to: Change::Mode(to),
            }));
        }
    };
    let choices = move || {
        MODES.map(|choice| {
            view! {
                <button aria-pressed=move || (picked.get() == Some(choice)).to_string() on:click=move |_| picked.set(Some(choice))>
                    {Change::Mode(choice).value(ui.english.get())}
                </button>
            }
        })
    };
    view! {
        <section class="panel">
            <div class="ph"><h2>{ui.t("Şebeke modu", "Network mode")}</h2></div>
            {if mode.is_some() {
                view! {
                    <div class="seg" role="group" aria-label=ui.t("Şebeke modu", "Network mode")>{choices}</div>
                    <p class="muted key">{ui.t("Yalnızca 4G'de sesli arama çalışmayabilir.", "Voice calls may not work with 4G only.")}</p>
                    <div class="line">
                        <button class="btn" disabled=move || busy.get() || picked.get() == mode on:click=submit>
                            {ui.t("Değiştir", "Change")}
                        </button>
                    </div>
                }.into_any()
            } else {
                view! { <p class="muted">{ui.t("Modem tanınan bir mod bildirmedi, buradan değiştirilmiyor.", "The router did not report a known mode, so it is not changed here.")}</p> }.into_any()
            }}
        </section>
    }
}

#[component]
fn BandsPanel(modem: Modem, asked: RwSignal<Option<Asked>>, busy: Memo<bool>) -> impl IntoView {
    let ui = use_ui();
    let used = StoredValue::new(modem.bands.clone());
    let allowed = StoredValue::new(modem.allowed_bands);
    let picked = RwSignal::new(modem.bands);
    let toggle = move |band: u16| {
        picked.update(|picked| {
            if picked.contains(&band) {
                picked.retain(|known| *known != band);
            } else {
                picked.push(band);
                picked.sort_unstable();
            }
        });
    };
    let submit = move |_| {
        asked.set(Some(Asked::Write {
            from: Change::Bands(used.get_value()),
            to: Change::Bands(picked.get_untracked()),
        }));
    };
    let unusable =
        move || busy.get() || picked.with(|picked| picked.is_empty() || *picked == used.get_value());
    view! {
        <section class="panel">
            <div class="ph"><h2>{ui.t("Bant seçimi", "Band selection")}</h2></div>
            {if allowed.with_value(Vec::is_empty) {
                view! { <p class="muted">{ui.t("Modem bant listesini bildirmedi.", "The router did not report its bands.")}</p> }.into_any()
            } else {
                view! {
                    <div class="picks">
                        {allowed.get_value().into_iter().map(|band| view! {
                            <label class="check">
                                <input type="checkbox" prop:checked=move || picked.with(|picked| picked.contains(&band)) on:change=move |_| toggle(band) />
                                {format!("B{band}")}
                            </label>
                        }).collect_view()}
                    </div>
                    <p class="muted key">{ui.t(
                        "Modemin arayüzünde bant sayfası yok, komut yalnızca kodunda duruyor; çalışmayabilir. Bandı kapatmak hızı düşürebilir ya da bağlantıyı kesebilir.",
                        "The router's pages have no band screen, the command only exists in their code and may not work. Turning a band off can lower speed or cut the connection.",
                    )}</p>
                    <div class="line">
                        <button class="btn" disabled=unusable on:click=submit>{ui.t("Değiştir", "Change")}</button>
                        <button class="btn plain" on:click=move |_| picked.set(allowed.get_value())>{ui.t("Hepsini seç", "Select all")}</button>
                    </div>
                }.into_any()
            }}
        </section>
    }
}

#[component]
fn WifiNote(text: String) -> impl IntoView {
    view! {
        <section class="panel">
            <div class="ph"><h2>"Wi-Fi"</h2></div>
            <p class="muted">{text}</p>
        </section>
    }
}

#[component]
fn WifiPanel(wifi: Wifi, asked: RwSignal<Option<Asked>>, busy: Memo<bool>) -> impl IntoView {
    let ui = use_ui();
    let (chip, on, protected) = (wifi.chip, wifi.on, wifi.protected);
    let name = RwSignal::new(wifi.name.clone());
    let password = RwSignal::new(String::new());
    let hidden = RwSignal::new(wifi.hidden);
    let from = StoredValue::new(shown(&wifi));
    let wanted = move || Change::Wifi {
        chip,
        name: name.get(),
        hidden: hidden.get(),
        password: Some(password.get()).filter(|password| !password.is_empty()),
    };
    let submit = move |event: ev::SubmitEvent| {
        event.prevent_default();
        asked.set(Some(Asked::Write {
            from: from.get_value(),
            to: untrack(wanted),
        }));
    };
    let power = move |_| {
        asked.set(Some(Asked::Write {
            from: Change::WifiPower { chip, on },
            to: Change::WifiPower { chip, on: !on },
        }));
    };
    let title = from.with_value(|from| from.title(ui.english.get()));
    view! {
        <section class="panel">
            <div class="ph">
                <h2>{title}</h2>
                <span class="muted">{if on { ui.t("Açık", "On") } else { ui.t("Kapalı", "Off") }}</span>
            </div>
            {on.then(|| view! {
                <form class="wifi" on:submit=submit>
                    <label>{ui.t("Ağ adı", "Network name")} <input required maxlength="32" autocomplete="off" bind:value=name /></label>
                    {protected.then(|| view! {
                        <label>
                            {ui.t("Yeni şifre (boş bırakırsan değişmez)", "New password (leave empty to keep)")}
                            <input type="password" minlength="8" maxlength="63" autocomplete="new-password" bind:value=password />
                        </label>
                    })}
                    <label class="check">
                        <input type="checkbox" prop:checked=move || hidden.get() on:change=move |event| hidden.set(event_target_checked(&event)) />
                        {ui.t("Ağ adını gizle", "Hide the network name")}
                    </label>
                    <div class="line">
                        <button class="btn" disabled=move || busy.get() || wanted() == from.get_value()>{ui.t("Değiştir", "Change")}</button>
                        <button type="button" class="btn plain" disabled=move || busy.get() on:click=power>{ui.t("Bu ağı kapat", "Turn this network off")}</button>
                    </div>
                </form>
            })}
            {(!on).then(|| view! {
                <button class="btn plain" disabled=move || busy.get() on:click=power>{ui.t("Bu ağı aç", "Turn this network on")}</button>
            })}
        </section>
    }
}
