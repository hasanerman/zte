use leptos::prelude::*;
use leptos::task::spawn_local;
use shared::{ChangeError, Message};

use crate::modem::error_text;
use crate::net;
use crate::state::use_ui;

#[component]
pub fn SmsPage() -> impl IntoView {
    let ui = use_ui();
    let found = RwSignal::new(None::<Result<Vec<Message>, ChangeError>>);
    let load = move || {
        found.set(None);
        spawn_local(async move {
            let _ = found.try_set(Some(net::ask_get("/api/messages").await));
        });
    };
    load();
    let list = move || {
        match found.get() {
        None => view! { <p class="muted">{ui.t("Okunuyor", "Reading")}</p> }.into_any(),
        Some(Err(error)) => view! { <p class="bad">{error_text(ui, &error)}</p> }.into_any(),
        Some(Ok(messages)) if messages.is_empty() => {
            view! { <p class="muted">{ui.t("Modemde gelen mesaj yok.", "There are no received messages on the router.")}</p> }.into_any()
        }
        Some(Ok(messages)) => view! {
            <ul class="rows sms">
                {messages.into_iter().map(|message| view! {
                    <li>
                        <div class="ph">
                            <strong>{message.number}{message.unread.then(|| view! { <span class="tag">{ui.t("Yeni", "New")}</span> })}</strong>
                            <span class="muted">{message.time}</span>
                        </div>
                        <p>{message.text.unwrap_or_else(|| ui.t("Bu mesajın içeriği çözülemedi.", "This message could not be decoded.").into())}</p>
                    </li>
                }).collect_view()}
            </ul>
        }.into_any(),
    }
    };
    view! {
        <div class="top"><h1>{move || ui.t("Mesajlar", "Messages")}</h1>
            <span class="muted">{move || ui.t("En yeni 100 mesaj. Okundu yapılmaz, silinmez, bilgisayara kaydedilmez.", "Newest 100 messages. Not marked as read, not deleted, not saved on the computer.")}</span>
        </div>
        <main class="stack narrow">
            <section class="panel" aria-live="polite">{list}</section>
            <div><button class="btn plain" on:click=move |_| load()>{move || ui.t("Yenile", "Refresh")}</button></div>
        </main>
    }
}
