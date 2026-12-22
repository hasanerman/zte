mod aim;
mod chart;
mod modem;
mod net;
mod pages;
mod panels;
mod settings;
mod sms;
mod speed;
mod state;
mod timeline;

use leptos::prelude::*;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
fn start() {
    mount_to_body(pages::App);
}
