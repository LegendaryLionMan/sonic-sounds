//! The six themes and their picker. The colours live in `site/themes.css`.

use crate::dom;
use crate::text::esc;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use web_sys::{Event, HtmlElement, KeyboardEvent};

const STORAGE: &str = "sonic-sounds:theme:v1";

pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub swatches: [&'static str; 3],
}

pub const THEMES: [Theme; 6] = [
    Theme {
        id: "mixtape85",
        name: "Mixtape '85",
        about: "Warm yellow + cyan on near-black. The sonic-sounds default.",
        swatches: ["#f0c53c", "#2dd8f0", "#fafafa"],
    },
    Theme {
        id: "tokyo-night",
        name: "Tokyo Night",
        about: "Calm nocturnal deep-blue. Soft pastel.",
        swatches: ["#7aa2f7", "#bb9af7", "#1a1b26"],
    },
    Theme {
        id: "catppuccin-latte",
        name: "Catppuccin Latte",
        about: "Warm pastel light. Daytime, reading-friendly.",
        swatches: ["#1e66f5", "#8839ef", "#fe640b"],
    },
    Theme {
        id: "gruvbox-dark",
        name: "Gruvbox",
        about: "Warm retro amber on warm-black. Den-studio vibes.",
        swatches: ["#fabd2f", "#83a598", "#fb4934"],
    },
    Theme {
        id: "everforest",
        name: "Everforest",
        about: "Forest greens + cream. Acoustic, organic, outdoors.",
        swatches: ["#7fbbb3", "#a7c080", "#d699b6"],
    },
    Theme {
        id: "kanagawa",
        name: "Kanagawa",
        about: "Sumi-e ink + wave blue. Zen, ink-on-paper.",
        swatches: ["#7fb4ca", "#b6927b", "#d27e99"],
    },
];

/// Theme with this id, or the default one.
pub fn theme(id: &str) -> &'static Theme {
    THEMES.iter().find(|theme| theme.id == id).unwrap_or(&THEMES[0])
}

/// Theme in a saved record. A damaged record gives the default.
pub fn chosen(saved: &str) -> &'static Theme {
    let saved: Value = serde_json::from_str(saved).unwrap_or_default();
    theme(saved["theme"].as_str().unwrap_or_default())
}

pub fn picker(current: &Theme) -> String {
    let row = |theme: &Theme| {
        let dots: String = theme
            .swatches
            .iter()
            .map(|colour| format!("<span class=\"tpr-swatch\" style=\"background:{colour}\"></span>"))
            .collect();
        format!(
            "<div class=\"theme-picker-row\" role=\"option\" tabindex=\"-1\" data-theme-id=\"{}\" \
             aria-selected=\"{}\"><span class=\"tpr-marker\"></span><span><span class=\"tpr-name\">{}{}</span>\
             <span class=\"tpr-desc\">{}</span></span><span class=\"tpr-swatches\">{dots}</span></div>",
            theme.id,
            theme.id == current.id,
            esc(theme.name),
            if theme.id == THEMES[0].id { " <small>· MAIN</small>" } else { "" },
            esc(theme.about),
        )
    };
    format!(
        "<button class=\"theme-picker-btn\" type=\"button\" aria-haspopup=\"listbox\" aria-expanded=\"false\" \
         aria-label=\"Theme: {name}\"><span class=\"tp-dot\"></span><span class=\"tp-name\">{name}</span>\
         <span aria-hidden=\"true\">▾</span></button><div class=\"theme-picker-menu\" role=\"listbox\" \
         aria-label=\"Theme\">{}</div>",
        THEMES.iter().map(row).collect::<String>(),
        name = esc(current.name),
    )
}

fn current() -> &'static Theme {
    theme(&dom::data(&dom::root(), "theme"))
}

fn apply(id: &str, animate: bool) -> &'static Theme {
    let theme = theme(id);
    let root = dom::root();
    if animate {
        dom::toggle(&root, "theme-transitioning", true);
        dom::after(380, || dom::toggle(&dom::root(), "theme-transitioning", false));
    }
    dom::set_attr(&root, "data-theme", theme.id);
    let document = dom::document();
    if let Some(head) = document.query_selector("head").ok().flatten() {
        let meta = dom::find::<web_sys::Element>(&head, "meta[name=theme-color]").or_else(|| {
            let meta = document.create_element("meta").ok()?;
            dom::set_attr(&meta, "name", "theme-color");
            head.append_child(&meta).ok()?;
            Some(meta)
        });
        let colour = dom::window().get_computed_style(&root).ok().flatten();
        let colour = colour.and_then(|style| style.get_property_value("--bg").ok()).unwrap_or_default();
        if let Some(meta) = meta {
            dom::set_attr(&meta, "content", colour.trim());
        }
    }
    dom::announce("theme:change", &json!({"theme": theme.id}));
    theme
}

pub fn set(id: &str) -> &'static Theme {
    let theme = apply(id, true);
    dom::store(STORAGE, &json!({"v": 1, "theme": theme.id, "appliedAt": dom::now()}).to_string());
    for host in dom::all("[data-theme-picker]") {
        dom::set_attr(&host, "data-theme", theme.id);
        for row in dom::all_in(&host, ".theme-picker-row") {
            dom::set_attr(&row, "aria-selected", &(dom::data(&row, "theme-id") == theme.id).to_string());
        }
        if let Some(button) = dom::find::<HtmlElement>(&host, ".theme-picker-btn") {
            dom::set_attr(&button, "aria-label", &format!("Theme: {}", theme.name));
        }
        if let Some(name) = dom::find::<HtmlElement>(&host, ".tp-name") {
            name.set_text_content(Some(theme.name));
        }
    }
    theme
}

/// Places the menu inside the window. `button` and `menu` are left, top, width and height.
/// `free` is the width of the window and the part of its height below the header player.
/// Returns the left edge, whether it opens above the button, and the height it may have.
fn placement(button: [f64; 4], menu: [f64; 2], free: [f64; 3]) -> (f64, bool, f64) {
    const GAP: f64 = 12.0;
    let [left, top, width, height] = button;
    let (room_above, room_below) = (top - free[1] - GAP, free[2] - top - height - GAP);
    let above = menu[1] > room_below && room_above > room_below;
    let edge = (left + width - menu[0]).min(free[0] - menu[0] - GAP).max(GAP);
    (edge, above, if above { room_above } else { room_below }.max(160.0))
}

fn window_size() -> [f64; 2] {
    let size = |value: Result<wasm_bindgen::JsValue, _>| value.ok().and_then(|size| size.as_f64());
    let window = dom::window();
    [size(window.inner_width()).unwrap_or(0.0), size(window.inner_height()).unwrap_or(0.0)]
}

fn place(host: &HtmlElement) {
    let Some(menu) = dom::find::<HtmlElement>(host, ".theme-picker-menu") else { return };
    let place = host.get_bounding_client_rect();
    let bar = dom::all(".header-player").first().map_or(0.0, |bar| bar.get_bounding_client_rect().bottom());
    let [width, height] = window_size();
    let (left, above, room) = placement(
        [place.left(), place.top(), place.width(), place.height()],
        [menu.offset_width().into(), menu.scroll_height().into()],
        [width, bar, height],
    );
    dom::toggle(host, "opens-up", above);
    dom::style(&menu, "left", &format!("{}px", left - place.left()));
    dom::style(&menu, "max-height", &format!("{room}px"));
}

/// Places the open menu again when the window changes or late content moves the button.
fn follow(host: HtmlElement, before: Option<([f64; 2], [f64; 2])>) {
    if !host.class_list().contains("is-open") {
        return;
    }
    let (spot, window) = (host.get_bounding_client_rect(), dom::window());
    // The place in the page: scrolling must not resize the menu under the pointer.
    let scrolled = [window.scroll_x(), window.scroll_y()].map(Result::unwrap_or_default);
    let now = ([(spot.left() + scrolled[0]).round(), (spot.top() + scrolled[1]).round()], window_size());
    if before != Some(now) {
        place(&host);
    }
    dom::next_frame(move || follow(host, Some(now)));
}

fn open(host: &HtmlElement, open: bool) {
    let was_open = host.class_list().contains("is-open");
    dom::toggle(host, "is-open", open);
    if open && !was_open {
        follow(host.clone(), None);
    }
    if let Some(button) = dom::find::<HtmlElement>(host, ".theme-picker-btn") {
        dom::set_attr(&button, "aria-expanded", &open.to_string());
    }
}

fn mount_picker(host: HtmlElement) {
    dom::toggle(&host, "theme-picker", true);
    dom::set_attr(&host, "data-theme-picker", "");
    // The attribute also gives the picker the colours of the page.
    dom::set_attr(&host, "data-theme", current().id);
    host.set_inner_html(&picker(current()));

    let owner = host.clone();
    dom::on(&host, "click", move |event: Event| {
        if let Some(row) = dom::closest(&event, ".theme-picker-row") {
            set(&dom::data(&row, "theme-id"));
            open(&owner, false);
        } else if dom::closest(&event, ".theme-picker-btn").is_some() {
            open(&owner, !owner.class_list().contains("is-open"));
        }
    });
    let owner = host.clone();
    dom::on(&host, "keydown", move |event: KeyboardEvent| {
        let is_open = owner.class_list().contains("is-open");
        let rows = dom::all_in(&owner, ".theme-picker-row");
        let active = dom::document().active_element();
        let place = rows.iter().position(|row| Some(row.unchecked_ref()) == active.as_ref());
        match event.key().as_str() {
            "ArrowDown" | "ArrowUp" => {
                let selected = rows.iter().position(|row| dom::data(row, "theme-id") == current().id);
                let next = match (place, event.key() == "ArrowDown") {
                    (None, _) => selected.unwrap_or(0),
                    (Some(place), true) => (place + 1) % rows.len(),
                    (Some(place), false) => (place + rows.len() - 1) % rows.len(),
                };
                open(&owner, true);
                dom::focus(&rows[next]);
            }
            "Enter" | " " if place.is_some() => {
                set(&dom::data(&rows[place.unwrap_or(0)], "theme-id"));
                open(&owner, false);
                focus_button(&owner);
            }
            "Escape" if is_open => {
                open(&owner, false);
                focus_button(&owner);
            }
            _ => return,
        }
        event.prevent_default();
    });
    dom::on_capture(&dom::document(), "click", move |event| {
        let target = event.target().and_then(|target| target.dyn_into::<web_sys::Node>().ok());
        if !host.contains(target.as_ref()) {
            open(&host, false);
        }
    });
}

fn focus_button(host: &HtmlElement) {
    if let Some(button) = dom::find::<HtmlElement>(host, ".theme-picker-btn") {
        dom::focus(&button);
    }
}

/// `site/boot.js` already put the saved theme on the page. This checks it and adds the pickers.
pub fn start() {
    apply(chosen(&dom::load(STORAGE).unwrap_or_default()).id, false);
    dom::all("[data-theme-mount]").into_iter().for_each(mount_picker);
    export();
}

/// `window.Themes`, kept for scripts and tests written against the JavaScript version.
fn export() {
    let api = js_sys::Object::new();
    let put = |name: &str, value: JsValue| {
        let _ = js_sys::Reflect::set(&api, &name.into(), &value);
    };
    let list: Vec<_> = THEMES
        .iter()
        .map(|t| json!({"id": t.id, "name": t.name, "desc": t.about, "swatches": t.swatches}))
        .collect();
    let list = Value::from(list);
    put("THEMES", dom::to_js(&list));
    put("list", Closure::<dyn Fn() -> JsValue>::new(move || dom::to_js(&list)).into_js_value());
    put("current", Closure::<dyn Fn() -> String>::new(|| current().id.into()).into_js_value());
    put("set", Closure::<dyn Fn(String) -> String>::new(|id: String| set(&id).id.into()).into_js_value());
    let _ = js_sys::Reflect::set(&dom::window(), &"Themes".into(), &api);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_theme_is_kept_and_a_damaged_record_gives_the_default() {
        assert_eq!(chosen(r#"{"v":1,"theme":"kanagawa","appliedAt":1}"#).id, "kanagawa");
        for saved in ["", "null", "{", r#"{"theme":"neon"}"#] {
            assert_eq!(chosen(saved).id, "mixtape85", "{saved}");
        }
    }

    #[test]
    fn every_theme_of_the_picker_has_colours_in_the_stylesheet() {
        let css = include_str!("../../../site/themes.css");
        for theme in &THEMES {
            assert!(css.contains(&format!("[data-theme=\"{}\"]", theme.id)), "{}", theme.id);
        }
    }

    #[test]
    fn the_menu_opens_where_there_is_room() {
        let menu = [320.0, 380.0];
        let wide = placement([1200.0, 90.0, 140.0, 44.0], menu, [1440.0, 76.0, 900.0]);
        assert_eq!(wide, (1020.0, false, 754.0));
        // At the bottom left of a rail: it stays inside and opens above.
        let rail = placement([14.0, 640.0, 140.0, 44.0], menu, [390.0, 152.0, 900.0]);
        assert_eq!(rail, (12.0, true, 476.0));
        // Too tall for both sides: the larger one, and the menu scrolls.
        let low = placement([150.0, 290.0, 140.0, 44.0], menu, [390.0, 152.0, 660.0]);
        assert_eq!(low, (12.0, false, 314.0));
    }

    #[test]
    fn the_picker_marks_one_theme() {
        let html = picker(theme("everforest"));
        assert_eq!(html.matches("aria-selected=\"true\"").count(), 1);
        assert_eq!(html.matches("role=\"option\"").count(), 6);
        assert!(html.contains("Mixtape &#39;85"));
    }
}
