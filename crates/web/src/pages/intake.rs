//! `intake.html`: the questions before an album, saved while typing and exported as JSON.

use crate::dom;
use crate::text::slug;
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlAnchorElement, HtmlElement, HtmlFormElement};

const PREFIX: &str = "sonic-sounds.intake.";
const PAUSE: i32 = 800;
const FORM_VERSION: &str = "2026-08-03-v2hardening";
const ROWS: usize = 12;

/// Every question and the fields of the form that answer it.
const MANDATORY: [(&str, &str); 9] = [
    ("M01_concept", "M01_concept"),
    ("M02_scope", "M02_scope"),
    ("M03_genre", "M03_genre"),
    ("M04_references", "M04_ref1"),
    ("M05_vocal", "M05_approach"),
    ("M06_language", "M06_languages"),
    ("M07_runtime", "M07_runtime"),
    ("M08_artist", "M08_artist"),
    ("M09_sonicDNA", "M09_sonicDNA"),
];
const RECOMMENDED: [&str; 6] =
    ["R09_title", "R10_tracklist", "R11_motif", "R12_production", "R13_lyricalSource", "R14_distribution"];
const EXTRA: [&str; 7] = [
    "E15_arc",
    "E16_influences",
    "E17_coverArt",
    "E18_anchor",
    "E19_pressScope",
    "E20_musicVideos",
    "E21_deadline",
];

/// Values of the form by field name.
type Form = Map<String, Value>;

fn text<'a>(form: &'a Form, name: &str) -> &'a str {
    form.get(name).and_then(Value::as_str).unwrap_or_default().trim()
}

fn answered(form: &Form, question: &str) -> bool {
    match question {
        "R10_tracklist" => (1..=ROWS).any(|row| !text(form, &format!("R10_t{row}_title")).is_empty()),
        question => !text(form, question).is_empty(),
    }
}

/// Answered questions of each tier.
fn resolved(form: &Form) -> [usize; 3] {
    [
        MANDATORY.iter().filter(|(_, field)| !text(form, field).is_empty()).count(),
        RECOMMENDED.iter().filter(|question| answered(form, question)).count(),
        EXTRA.iter().filter(|question| answered(form, question)).count(),
    ]
}

/// M09 is never typed: it repeats the answers that define the sound.
fn sonic_dna(form: &Form, now: &str) -> String {
    let [genre, approach, character, runtime, production] =
        ["M03_genre", "M05_approach", "M05_character", "M07_runtime", "R12_production"]
            .map(|name| text(form, name));
    if genre.is_empty() && approach.is_empty() && runtime.is_empty() {
        return String::new();
    }
    json!({
        "genre": genre,
        "vocal": {"approach": approach, "character": character},
        "runtime": runtime,
        "production": production,
        "derived_at": now,
    })
    .to_string()
}

fn key(form: &Form, now: &str) -> String {
    let artist = slug(text(form, "M08_artist"));
    format!("{PREFIX}{}-{}", if artist.is_empty() { "untitled" } else { &artist }, &now[..10])
}

/// The exported file.
fn brief(form: &Form, now: &str) -> Value {
    let title = text(form, "R09_title");
    let name =
        slug(&format!("{}-{}", text(form, "M08_artist"), if title.is_empty() { "untitled" } else { title }));
    let mut tracks = Vec::new();
    for row in 1..=ROWS {
        let title = text(form, &format!("R10_t{row}_title"));
        let theme = text(form, &format!("R10_t{row}_theme"));
        if !title.is_empty() {
            let mut track = json!({"index": tracks.len() + 1, "title": title});
            if !theme.is_empty() {
                track["theme"] = theme.into();
            }
            tracks.push(track);
        }
    }
    let artists: Vec<_> = (1..=3)
        .map(|n| text(form, &format!("M04_ref{n}")))
        .filter(|name| !name.is_empty())
        .map(|name| json!({"name": name}))
        .collect();
    let languages: Vec<_> =
        text(form, "M06_languages").split(',').map(str::trim).filter(|name| !name.is_empty()).collect();

    let mut answers = Map::new();
    for (question, field) in MANDATORY.into_iter().filter(|(question, _)| *question != "M09_sonicDNA") {
        let answer = match question {
            "M04_references" => json!({"artists": artists}),
            "M05_vocal" => json!({"approach": text(form, field), "character": text(form, "M05_character")}),
            "M06_language" => json!({"languages": languages}),
            _ => json!({"value": text(form, field)}),
        };
        answers.insert(question.into(), answer);
    }
    for question in RECOMMENDED.into_iter().chain(EXTRA) {
        let answer = match question {
            "R10_tracklist" => json!({"tracks": tracks}),
            question => json!({"value": text(form, question)}),
        };
        answers.insert(question.into(), answer);
    }
    let skipped: Vec<_> =
        RECOMMENDED.into_iter().chain(EXTRA).filter(|question| !answered(form, question)).collect();
    json!({
        "schemaVersion": "2.2",
        "albumSlug": if name.is_empty() { "untitled-album" } else { &name },
        "submittedAt": now,
        "intakeFormVersion": FORM_VERSION,
        "answers": answers,
        "skipped": skipped,
    })
}

fn track_inputs() -> String {
    (1..=ROWS)
        .map(|row| {
            format!(
                "<div class=\"num\">{row:02}</div><input type=\"text\" name=\"R10_t{row}_title\" autocomplete=\"off\" \
                 placeholder=\"Track {row} — title\" aria-label=\"Track {row} title\">\
                 <input type=\"text\" name=\"R10_t{row}_theme\" autocomplete=\"off\" placeholder=\"theme (optional)\" \
                 aria-label=\"Track {row} theme (optional)\">"
            )
        })
        .collect()
}

#[derive(Default)]
struct Page {
    /// Storage key of the answers on the screen.
    key: Option<String>,
    timer: Option<i32>,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::default();
}

fn form() -> Option<HtmlFormElement> {
    dom::id("intakeForm")
}

fn fields() -> Vec<HtmlElement> {
    form().map(|form| dom::all_in(&form, "[name]")).unwrap_or_default()
}

fn read() -> Form {
    let entry = |field: HtmlElement| Some((field.get_attribute("name")?, dom::value_of(&field).into()));
    fields().into_iter().filter_map(entry).collect()
}

fn say(message: &str, waiting: bool) {
    if let Some(label) = dom::id::<Element>("savedLabel") {
        dom::toggle(&label, "is-dirty", waiting);
        if let Some(text) = dom::find::<Element>(&label, ".text") {
            text.set_text_content(Some(message));
        }
    }
}

fn refresh() {
    if let Some(field) = dom::id::<HtmlElement>("M09_sonicDNA") {
        dom::set_value(&field, &sonic_dna(&read(), &dom::now_iso()));
    }
    let [mandatory, recommended, extra] = resolved(&read());
    let count = |done: usize, all: usize| format!("resolved {done} of {all}");
    dom::set_text("mandatoryResolved", &count(mandatory, MANDATORY.len()));
    dom::set_text("recommendedResolved", &count(recommended, RECOMMENDED.len()));
    dom::set_text("extraResolved", &count(extra, EXTRA.len()));
    let ready = mandatory == MANDATORY.len();
    dom::disable("generateBtn", !ready);
    if let Some(button) = dom::id::<Element>("generateBtn") {
        dom::set_attr(&button, "aria-disabled", &(!ready).to_string());
        dom::set_attr(&button, "data-state", if ready { "ready" } else { "pending" });
    }
    let rest = if ready { "mandatory ✓" } else { "mandatory required" };
    dom::set_text("generateBtn", &format!("Generate CONCEPT-BRIEF · {mandatory}/{} {rest}", MANDATORY.len()));
}

fn save() {
    let (form, now) = (read(), dom::now_iso());
    let key = key(&form, &now);
    let record = json!({"savedAt": now, "formVersion": FORM_VERSION, "data": form});
    dom::store(&key, &record.to_string());
    say(&format!("SAVED {} UTC · {}", &now[11..19], &key[PREFIX.len()..]), false);
    PAGE.set(Page { key: Some(key), timer: None });
}

fn typed() {
    refresh();
    say("TYPING…", true);
    let timer = dom::after(PAUSE, save);
    if let Some(old) = PAGE.with_borrow_mut(|page| page.timer.replace(timer)) {
        dom::cancel(old);
    }
}

fn forget_save() {
    let page = PAGE.take();
    if let Some(timer) = page.timer {
        dom::cancel(timer);
    }
    if let Some(key) = page.key {
        dom::forget(&key);
    }
}

fn export() {
    let form = read();
    if resolved(&form)[0] < MANDATORY.len() {
        return;
    }
    let brief = brief(&form, &dom::now_iso());
    let name = format!("{}.json", crate::text::field(&brief, "albumSlug"));
    let content = serde_json::to_string_pretty(&brief).unwrap_or_default();
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("application/json");
    let parts = js_sys::Array::of1(&content.into());
    let address = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)
        .and_then(|blob| web_sys::Url::create_object_url_with_blob(&blob));
    let Ok(address) = address else { return say("The browser refused to create the file.", true) };
    if let Ok(link) = dom::document().create_element("a") {
        let link: HtmlAnchorElement = link.unchecked_into();
        link.set_href(&address);
        link.set_download(&name);
        let _ = dom::body().append_child(&link);
        link.click();
        link.remove();
    }
    dom::after(1500, move || drop(web_sys::Url::revoke_object_url(&address)));
    dom::set_text("downloadFileName", &format!("intake-data/{name}"));
    forget_save();
    say("EXPORTED · local save cleared", false);
    if let Some(card) = dom::id::<Element>("confirmationCard") {
        dom::toggle(&card, "is-shown", true);
        dom::scroll_to(&card);
    }
}

/// Newest saved record.
fn latest() -> Option<(String, Value)> {
    let storage = dom::storage()?;
    let keys = (0..storage.length().ok()?).filter_map(|i| storage.key(i).ok()?);
    keys.filter(|key| key.starts_with(PREFIX))
        .filter_map(|key| Some((key.clone(), serde_json::from_str::<Value>(&dom::load(&key)?).ok()?)))
        .max_by_key(|(_, record)| crate::text::field(record, "savedAt"))
}

fn restore() {
    let Some((key, record)) = latest() else { return say("NO PRIOR SAVE FOUND", true) };
    for field in fields() {
        let name = field.get_attribute("name").unwrap_or_default();
        if let Some(value) = record["data"][&name].as_str() {
            dom::set_value(&field, value);
        }
    }
    let saved = crate::text::field(&record, "savedAt");
    say(&format!("RESTORED {} UTC · {}", saved.get(11..19).unwrap_or("?"), &key[PREFIX.len()..]), false);
    PAGE.with_borrow_mut(|page| page.key = Some(key));
    refresh();
}

pub fn start() {
    dom::set_html("tracklistGrid", &track_inputs());
    let Some(form) = form() else { return };
    dom::on(&form, "input", |_: Event| typed());
    dom::on(&form, "submit", |event: Event| {
        event.prevent_default();
        export();
    });
    dom::on_click("hydrateBtn", restore);
    dom::on_click("resetBtn", move || {
        if dom::confirm("Reset the entire form? Local autosave will be cleared too.") {
            form.reset();
            forget_save();
            refresh();
            say("RESET · no local save yet", false);
        }
    });
    refresh();
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-08-04T10:11:12.345Z";

    fn filled() -> Form {
        let form = json!({
            "M01_concept": "Night trams", "M02_scope": "album", "M03_genre": "dream-folk", "M04_ref1": "Ana",
            "M04_ref2": "", "M04_ref3": " Rui ", "M05_approach": "solo", "M05_character": "low",
            "M06_languages": "English, , Português", "M07_runtime": "standard", "M08_artist": "Maren Sol",
            "R09_title": "Half-Light Hours", "R10_t1_title": "", "R10_t2_title": "Dusk", "R10_t2_theme": "rain",
            "R10_t5_title": "Static", "E21_deadline": "2026-09-01",
        });
        let Value::Object(mut form) = form else { unreachable!() };
        let dna = sonic_dna(&form, NOW);
        form.insert("M09_sonicDNA".into(), dna.into());
        form
    }

    #[test]
    fn the_gate_opens_with_nine_mandatory_answers() {
        assert_eq!(resolved(&Form::new()), [0, 0, 0]);
        let mut form = filled();
        assert_eq!(resolved(&form), [9, 2, 1]);
        form.insert("M01_concept".into(), "  ".into());
        assert_eq!(resolved(&form)[0], 8);
    }

    #[test]
    fn every_question_of_the_form_is_counted() {
        let page = include_str!("../../../../site/intake.html");
        let questions = page.matches("data-qid=").count();
        assert_eq!(questions, MANDATORY.len() + RECOMMENDED.len() + EXTRA.len());
        for (question, field) in MANDATORY.into_iter().chain(EXTRA.map(|question| (question, question))) {
            assert!(page.contains(&format!("data-qid=\"{question}\"")), "{question}");
            assert!(page.contains(&format!("name=\"{field}\"")), "{field}");
        }
    }

    #[test]
    fn the_exported_brief_keeps_its_format() {
        let brief = brief(&filled(), NOW);
        assert_eq!(brief["schemaVersion"], "2.2");
        assert_eq!(brief["albumSlug"], "maren-sol-half-light-hours");
        let answers = &brief["answers"];
        assert_eq!(answers["M04_references"], json!({"artists": [{"name": "Ana"}, {"name": "Rui"}]}));
        assert_eq!(answers["M05_vocal"], json!({"approach": "solo", "character": "low"}));
        assert_eq!(answers["M06_language"], json!({"languages": ["English", "Português"]}));
        assert_eq!(
            answers["R10_tracklist"],
            json!({"tracks": [{"index": 1, "title": "Dusk", "theme": "rain"}, {"index": 2, "title": "Static"}]})
        );
        assert_eq!(answers["E21_deadline"], json!({"value": "2026-09-01"}));
        assert_eq!(answers.as_object().unwrap().len(), 21);
        let skipped = brief["skipped"].as_array().unwrap();
        assert!(skipped.contains(&"R11_motif".into()) && !skipped.contains(&"R09_title".into()));
    }

    #[test]
    fn the_sound_is_derived_from_the_other_answers() {
        assert_eq!(sonic_dna(&Form::new(), NOW), "");
        let dna: Value = serde_json::from_str(&sonic_dna(&filled(), NOW)).unwrap();
        assert_eq!(dna["genre"], "dream-folk");
        assert_eq!(dna["vocal"]["character"], "low");
    }

    #[test]
    fn records_are_kept_per_artist_and_day() {
        assert_eq!(key(&filled(), NOW), "sonic-sounds.intake.maren-sol-2026-08-04");
        assert_eq!(key(&Form::new(), NOW), "sonic-sounds.intake.untitled-2026-08-04");
        assert_eq!(track_inputs().matches("<input").count(), 24);
    }
}
