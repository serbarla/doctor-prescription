use wasm_bindgen::prelude::*;

pub(crate) fn is_online() -> bool {
    web_sys::window().is_some_and(|window| window.navigator().on_line())
}

#[wasm_bindgen(module = "/src/browser.js")]
extern "C" {
    pub(crate) async fn wait_for_connection_change(was_online: bool);
    pub(crate) async fn probe_server() -> bool;
    #[wasm_bindgen(catch)]
    pub(crate) async fn fetch_portal_pdf(path: &str) -> Result<JsValue, JsValue>;
    pub(crate) fn download_blob(blob: &JsValue, filename: &str) -> bool;
    pub(crate) async fn download_patient_export(id: &str) -> bool;
}
