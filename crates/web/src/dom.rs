//! Thin layer over the browser: elements, events, timers, storage and requests.

use crate::text::field;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use wasm_bindgen::convert::FromWasmAbi;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Document, Element, Event, EventTarget, HtmlElement, Storage, Window};

/// Numbers the times a page loads its data. An answer that arrives after a newer load has
/// started is old, and must not be shown.
#[derive(Default)]
pub struct Loads(std::cell::Cell<u32>);

impl Loads {
    pub fn begin(&self) -> u32 {
        self.0.set(self.0.get().wrapping_add(1));
        self.0.get()
    }

    pub fn is_old(&self, load: u32) -> bool {
        self.0.get() != load
    }
}

pub fn window() -> Window {
    web_sys::window().expect("runs in a page")
}

pub fn document() -> Document {
    window().document().expect("runs in a page")
}

pub fn body() -> HtmlElement {
    document().body().expect("the page has a body")
}

pub fn root() -> HtmlElement {
    document().document_element().expect("the page has a root").unchecked_into()
}

/// Element of a page with this id, as `T`. Missing elements are skipped by the callers.
pub fn id<T: JsCast>(id: &str) -> Option<T> {
    document().get_element_by_id(id)?.dyn_into().ok()
}

pub fn find<T: JsCast>(within: &Element, selector: &str) -> Option<T> {
    within.query_selector(selector).ok()??.dyn_into().ok()
}

pub fn all(selector: &str) -> Vec<HtmlElement> {
    all_in(&root(), selector)
}

pub fn all_in(within: &Element, selector: &str) -> Vec<HtmlElement> {
    let Ok(list) = within.query_selector_all(selector) else { return Vec::new() };
    (0..list.length()).filter_map(|i| list.get(i)?.dyn_into().ok()).collect()
}

thread_local! {
    /// Last markup written to each element, so a poll that brings nothing new changes nothing.
    static RENDERED: RefCell<HashMap<String, String>> = RefCell::default();
}

pub fn set_text(name: &str, text: &str) {
    if let Some(element) = id::<Element>(name) {
        RENDERED.with_borrow_mut(|rendered| rendered.remove(name));
        element.set_text_content(Some(text));
    }
}

/// `html` must already be escaped.
pub fn set_html(name: &str, html: &str) {
    let Some(element) = id::<Element>(name) else { return };
    let old = RENDERED.with_borrow_mut(|rendered| rendered.insert(name.into(), html.into()));
    if old.as_deref() != Some(html) {
        replace(&element, html);
    }
}

/// Changes the content of an element. Keyboard focus inside it goes to the control in the same place.
pub fn replace(element: &Element, html: &str) {
    const CONTROLS: &str = "a[href], button, input, select, textarea, [tabindex]";
    let active = document().active_element().filter(|active| element.contains(Some(active)));
    let place = active.and_then(|active| {
        all_in(element, CONTROLS).iter().position(|control| js_sys::Object::is(control, &active))
    });
    element.set_inner_html(html);
    if let Some(control) = place.and_then(|place| all_in(element, CONTROLS).into_iter().nth(place)) {
        focus(&control);
    }
}

pub fn focus(element: &HtmlElement) {
    let _ = element.focus();
}

pub fn set_attr(element: &Element, name: &str, value: &str) {
    let _ = element.set_attribute(name, value);
}

pub fn style(element: &HtmlElement, name: &str, value: &str) {
    let _ = element.style().set_property(name, value);
}

pub fn toggle(element: &Element, class: &str, on: bool) {
    let _ = element.class_list().toggle_with_force(class, on);
}

pub fn disable(name: &str, off: bool) {
    if let Some(element) = id::<Element>(name) {
        let _ = element.toggle_attribute_with_force("disabled", off);
    }
}

/// `data-…` attribute.
pub fn data(element: &Element, name: &str) -> String {
    element.get_attribute(&format!("data-{name}")).unwrap_or_default()
}

/// Value of a text box, list or text area.
pub fn value(name: &str) -> String {
    id::<Element>(name).map(|element| value_of(&element)).unwrap_or_default()
}

pub fn value_of(element: &Element) -> String {
    js_sys::Reflect::get(element, &"value".into())
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default()
}

pub fn set_value(element: &Element, value: &str) {
    let _ = js_sys::Reflect::set(element, &"value".into(), &value.into());
}

/// Listens for as long as the page is open.
pub fn on<E: FromWasmAbi + 'static>(target: &EventTarget, name: &str, action: impl FnMut(E) + 'static) {
    let action = Closure::<dyn FnMut(E)>::new(action).into_js_value();
    let _ = target.add_event_listener_with_callback(name, action.unchecked_ref());
}

/// Listens on the way down, for events that do not bubble.
pub fn on_capture(target: &EventTarget, name: &str, action: impl FnMut(Event) + 'static) {
    let action = Closure::<dyn FnMut(Event)>::new(action).into_js_value();
    let _ = target.add_event_listener_with_callback_and_bool(name, action.unchecked_ref(), true);
}

pub fn on_click(name: &str, mut action: impl FnMut() + 'static) {
    if let Some(element) = id::<HtmlElement>(name) {
        on(&element, "click", move |_: Event| action());
    }
}

/// Nearest element around the origin of an event.
pub fn closest(event: &Event, selector: &str) -> Option<HtmlElement> {
    event.target()?.dyn_into::<Element>().ok()?.closest(selector).ok()??.dyn_into().ok()
}

/// True while the user types, so single keys must not act as shortcuts.
pub fn typing(event: &Event) -> bool {
    let Some(target) = event.target().and_then(|target| target.dyn_into::<HtmlElement>().ok()) else {
        return false;
    };
    matches!(target.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT") || target.is_content_editable()
}

pub fn every(milliseconds: i32, action: impl FnMut() + 'static) {
    let action = Closure::<dyn FnMut()>::new(action).into_js_value();
    let _ =
        window().set_interval_with_callback_and_timeout_and_arguments_0(action.unchecked_ref(), milliseconds);
}

/// Returns the handle for [`cancel`].
pub fn after(milliseconds: i32, action: impl FnOnce() + 'static) -> i32 {
    let action = Closure::once_into_js(action);
    window()
        .set_timeout_with_callback_and_timeout_and_arguments_0(action.unchecked_ref(), milliseconds)
        .unwrap_or_default()
}

pub fn cancel(timer: i32) {
    window().clear_timeout_with_handle(timer);
}

pub fn next_frame(action: impl FnOnce() + 'static) {
    let action = Closure::once_into_js(action);
    let _ = window().request_animation_frame(action.unchecked_ref());
}

pub fn spawn(action: impl Future<Output = ()> + 'static) {
    spawn_local(action);
}

pub fn now() -> f64 {
    js_sys::Date::now()
}

/// `2026-06-25T10:11:12.345Z`.
pub fn now_iso() -> String {
    js_sys::Date::new_0().to_iso_string().into()
}

pub fn storage() -> Option<Storage> {
    window().local_storage().ok()?
}

pub fn load(key: &str) -> Option<String> {
    storage()?.get_item(key).ok()?
}

/// Private windows may refuse storage; the page works without it.
pub fn store(key: &str, value: &str) {
    if let Some(storage) = storage() {
        let _ = storage.set_item(key, value);
    }
}

pub fn forget(key: &str) {
    if let Some(storage) = storage() {
        let _ = storage.remove_item(key);
    }
}

pub fn query(name: &str) -> Option<String> {
    web_sys::UrlSearchParams::new_with_str(&window().location().search().ok()?).ok()?.get(name)
}

pub fn go(address: &str) {
    let _ = window().location().set_href(address);
}

pub fn open_tab(address: &str) {
    let _ = window().open_with_url_and_target(address, "_blank");
}

pub fn alert(message: &str) {
    let _ = window().alert_with_message(message);
}

pub fn confirm(message: &str) -> bool {
    window().confirm_with_message(message).unwrap_or(false)
}

pub fn warn(message: &str) {
    web_sys::console::warn_1(&message.into());
}

pub fn scroll_to(element: &Element) {
    let options = web_sys::ScrollIntoViewOptions::new();
    let calm = window().match_media("(prefers-reduced-motion: reduce)").ok().flatten();
    if !calm.is_some_and(|calm| calm.matches()) {
        options.set_behavior(web_sys::ScrollBehavior::Smooth);
    }
    options.set_block(web_sys::ScrollLogicalPosition::Center);
    element.scroll_into_view_with_scroll_into_view_options(&options);
}

pub fn to_js(value: &Value) -> JsValue {
    js_sys::JSON::parse(&value.to_string()).unwrap_or(JsValue::NULL)
}

pub fn from_js(value: &JsValue) -> Value {
    let text = js_sys::JSON::stringify(value).ok().and_then(|text| text.as_string());
    text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

pub fn announce(name: &str, detail: &Value) {
    let options = web_sys::CustomEventInit::new();
    options.set_detail(&to_js(detail));
    if let Ok(event) = web_sys::CustomEvent::new_with_event_init_dict(name, &options) {
        let _ = window().dispatch_event(&event);
    }
}

fn reason(error: JsValue) -> String {
    let message = js_sys::Reflect::get(&error, &"message".into()).ok().and_then(|text| text.as_string());
    message.unwrap_or_else(|| "request failed".into())
}

pub async fn wait(promise: js_sys::Promise) -> Result<JsValue, String> {
    JsFuture::from(promise).await.map_err(reason)
}

/// Sends one request. Errors carry the message of the daemon when it sent one.
pub async fn send(method: &str, address: &str, body: Option<&Value>) -> Result<String, String> {
    let options = web_sys::RequestInit::new();
    options.set_method(method);
    let headers = web_sys::Headers::new().map_err(reason)?;
    headers.set("Accept", "application/json").map_err(reason)?;
    if let Some(body) = body {
        headers.set("Content-Type", "application/json").map_err(reason)?;
        options.set_body(&body.to_string().into());
    }
    options.set_headers(&headers);
    let response = wait(window().fetch_with_str_and_init(address, &options)).await?;
    let response: web_sys::Response = response.unchecked_into();
    let text = wait(response.text().map_err(reason)?).await?.as_string().unwrap_or_default();
    if response.ok() {
        return Ok(text);
    }
    let said = serde_json::from_str::<Value>(&text).map(|body| field(&body, "error")).unwrap_or_default();
    Err(if said.is_empty() { format!("{} {}", response.status(), response.status_text()) } else { said })
}

pub async fn get(address: &str) -> Result<Value, String> {
    serde_json::from_str(&send("GET", address, None).await?).map_err(|error| error.to_string())
}

pub async fn post(address: &str, body: &Value) -> Result<Value, String> {
    let text = send("POST", address, Some(body)).await?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_load_is_shown() {
        let loads = Loads::default();
        let first = loads.begin();
        assert!(!loads.is_old(first));
        let second = loads.begin();
        assert!(loads.is_old(first) && !loads.is_old(second));
    }
}
