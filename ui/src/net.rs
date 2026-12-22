use serde::Serialize;
use serde::de::DeserializeOwned;
use shared::{ChangeError, Snapshot};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{EventSource, MessageEvent, RequestInit, Response};

async fn fetch(path: &str, init: &RequestInit) -> Option<Response> {
    let reply = JsFuture::from(web_sys::window()?.fetch_with_str_and_init(path, init))
        .await
        .ok()?;
    reply.dyn_into::<Response>().ok().filter(Response::ok)
}

pub async fn allowed() -> bool {
    fetch("/api/allowed", &RequestInit::new()).await.is_some()
}

pub async fn get<T: DeserializeOwned>(path: &str) -> Option<T> {
    read(fetch(path, &RequestInit::new()).await).await
}

async fn read<T: DeserializeOwned>(reply: Option<Response>) -> Option<T> {
    let text = JsFuture::from(reply?.text().ok()?).await.ok()?.as_string()?;
    serde_json::from_str(&text).ok()
}

fn unanswered<T>() -> Result<T, ChangeError> {
    Err(ChangeError::Router("panel".into()))
}

pub async fn ask_get<T: DeserializeOwned>(path: &str) -> Result<T, ChangeError> {
    get(path).await.unwrap_or_else(unanswered)
}

pub async fn ask<B: Serialize, T: DeserializeOwned>(path: &str, body: &B) -> Result<T, ChangeError> {
    read(send(path, body).await).await.unwrap_or_else(unanswered)
}

pub async fn post<T: Serialize>(path: &str, body: &T) -> bool {
    send(path, body).await.is_some()
}

async fn send<T: Serialize>(path: &str, body: &T) -> Option<Response> {
    let body = serde_json::to_string(body).ok()?;
    let headers = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&headers, &"Content-Type".into(), &"application/json".into());
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_headers(&headers);
    init.set_body(&body.into());
    fetch(path, &init).await
}

pub fn listen(update: impl Fn(Option<Snapshot>) + Clone + 'static) {
    let Ok(source) = EventSource::new("/api/live") else {
        return;
    };
    let lost = update.clone();
    let message = Closure::<dyn Fn(MessageEvent)>::new(move |event: MessageEvent| {
        let text = event.data().as_string().unwrap_or_default();
        if let Ok(snapshot) = serde_json::from_str(&text) {
            update(Some(snapshot));
        }
    });
    let error = Closure::<dyn Fn()>::new(move || lost(None));
    source.set_onmessage(Some(message.as_ref().unchecked_ref()));
    source.set_onerror(Some(error.as_ref().unchecked_ref()));
    message.forget();
    error.forget();
}
