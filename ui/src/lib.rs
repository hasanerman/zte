mod aim;
mod chart;
mod net;
mod pages;
mod panels;
mod settings;
mod speed;
mod state;
mod timeline;

use leptos::prelude::*;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
fn start() {
    mount_to_body(pages::App);
}
