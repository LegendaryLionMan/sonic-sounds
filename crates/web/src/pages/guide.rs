//! Four-step guide of the studio. It opens once, and again from the Help button.

use crate::{dom, player};
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement};

const SEEN: &str = "studio-guide-seen";

struct Step {
    title: &'static str,
    text: &'static str,
    target: &'static str,
    /// True as soon as the user has done what the step asks for.
    done: fn() -> bool,
}

const STEPS: [Step; 4] = [
    Step {
        title: "Run your first pipeline layer",
        text: "The pipeline has 12 layers. Click [INVOKE] on layer 01 (Brief) to run it. The events panel shows \
               when the build starts and ends.",
        target: ".pipe-invoke[data-layer=\"1\"]",
        done: || text(".pipe-invoke[data-layer=\"1\"]").contains("done"),
    },
    Step {
        title: "Play a track",
        text: "Click the [▷] button next to a track. It plays in the cassette at the top, straight from your disk.",
        target: ".t-play",
        done: || player::public()["isPlaying"] == true,
    },
    Step {
        title: "Pause your session",
        text: "Click [⏸ PAUSE] in the sidebar. The status changes to “paused” and the resume button wakes up.",
        target: "#btn-pause",
        done: || text("#status-text") == "paused",
    },
    Step {
        title: "Lock a concept decision",
        text: "Decisions locked with the API or by an agent (POST /api/decisions with code, tier, answer, album_id \
               and session_id) appear in this panel.",
        target: "#decision-list",
        done: || !dom::all(".decision-card").is_empty(),
    },
];

#[derive(Default)]
struct Guide {
    step: usize,
    overlay: Option<HtmlElement>,
    marked: Option<HtmlElement>,
}

thread_local! {
    static GUIDE: RefCell<Guide> = RefCell::default();
}

fn text(selector: &str) -> String {
    dom::all(selector).first().and_then(|element| element.text_content()).unwrap_or_default()
}

fn wanted(parameter: Option<&str>, seen: bool) -> bool {
    match parameter {
        Some("on") => true,
        Some("off") => false,
        _ => !seen,
    }
}

fn markup(step: usize) -> String {
    let Step { title, text, .. } = STEPS[step];
    let next = if step + 1 < STEPS.len() { "Mark done →" } else { "Finish ✓" };
    format!(
        "<div class=\"guide-head\"><span>user guide · step {}/{}</span>\
         <button type=\"button\" id=\"guide-close\" data-guide=\"close\" aria-label=\"Close the guide\">×</button></div>\
         <h3 id=\"guide-title\">{title}</h3><p id=\"guide-body\">{text}</p><div class=\"guide-actions\">\
         <button type=\"button\" id=\"guide-skip\" data-guide=\"close\">Skip tutorial</button>\
         <button type=\"button\" id=\"guide-next\" data-guide=\"next\">{next}</button></div>",
        step + 1,
        STEPS.len(),
    )
}

fn show(step: usize) {
    if step >= STEPS.len() {
        return close();
    }
    let target = dom::all(STEPS[step].target).into_iter().next();
    GUIDE.with_borrow_mut(|guide| {
        guide.step = step;
        if let Some(overlay) = &guide.overlay {
            dom::replace(overlay, &markup(step));
        }
        if let Some(old) = std::mem::replace(&mut guide.marked, target) {
            dom::toggle(&old, "guide-highlight", false);
        }
        if let Some(target) = &guide.marked {
            dom::toggle(target, "guide-highlight", true);
            dom::scroll_to(target);
        }
    });
}

fn close() {
    let guide = GUIDE.take();
    if let Some(overlay) = guide.overlay {
        overlay.remove();
    }
    if let Some(marked) = guide.marked {
        dom::toggle(&marked, "guide-highlight", false);
    }
    dom::store(SEEN, "1");
}

fn open() {
    if GUIDE.with_borrow(|guide| guide.overlay.is_some()) {
        return;
    }
    let Ok(overlay) = dom::document().create_element("div") else { return };
    let overlay: HtmlElement = overlay.unchecked_into();
    overlay.set_id("guide-overlay");
    dom::set_attr(&overlay, "role", "region");
    dom::set_attr(&overlay, "aria-label", "User guide");
    let _ = dom::body().append_child(&overlay);
    dom::on(&overlay, "click", |event: Event| {
        match dom::closest(&event, "[data-guide]").map(|button| dom::data(&button, "guide")).as_deref() {
            Some("close") => close(),
            Some("next") => show(GUIDE.with_borrow(|guide| guide.step) + 1),
            _ => {}
        }
    });
    GUIDE.with_borrow_mut(|guide| guide.overlay = Some(overlay));
    show(0);
}

pub fn start() {
    dom::on_click("help-btn", || {
        dom::forget(SEEN);
        open();
    });
    dom::on(&dom::window(), "studio:show-guide", |_: Event| open());
    dom::every(500, || {
        let step = GUIDE.with_borrow(|guide| guide.overlay.is_some().then_some(guide.step));
        if let Some(step) = step.filter(|step| (STEPS[*step].done)()) {
            show(step + 1);
        }
    });
    if wanted(dom::query("guide").as_deref(), dom::load(SEEN).is_some()) {
        // The first step points at the pipeline, which is drawn after the first answers.
        dom::after(200, open);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_opens_once_unless_asked() {
        assert!(wanted(None, false) && !wanted(None, true));
        assert!(wanted(Some("on"), true) && !wanted(Some("off"), false));
    }

    #[test]
    fn the_last_step_ends_the_guide() {
        assert!(markup(0).contains("step 1/4") && markup(0).contains("Mark done"));
        assert!(markup(3).contains("Finish"));
    }
}
