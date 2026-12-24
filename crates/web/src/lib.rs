//! Interface of Sonic Sounds, compiled to WebAssembly.
//!
//! `site/boot.js` loads this module on every page. The page says which one it is in
//! `<body data-page="…">`. Text, markup and decisions are plain functions, tested natively;
//! only `dom.rs` and the functions that call it need a browser.

mod dom;
pub mod pages;
pub mod player;
pub mod text;
pub mod themes;

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    themes::start();
    player::mount();
    let page = dom::data(&dom::body(), "page");
    match page.as_str() {
        "workspace" => pages::workspace::start(),
        "studio" => pages::studio::start(),
        "library" => pages::library::start(),
        "albums" => pages::albums::start(),
        "album" => pages::album::start(),
        "intake" => pages::intake::start(),
        "dashboard" => pages::dashboard::start(),
        _ => {}
    }
    // Tests wait for this before they touch the page.
    dom::set_attr(&dom::root(), "data-ready", "true");
}
