//! `dashboard.html`: read-only board over a `state.json`, read again every 30 seconds.

use crate::dom;
use crate::text::{encode, esc, field, items, minute, or, timestamp};
use serde_json::Value;

const POLL: i32 = 30_000;
const STALE: f64 = 14.0 * 24.0 * 3_600_000.0;

/// Release layers of an album and where the files of each one are.
const LAYERS: [(&str, &str); 12] = [
    ("Artist brand", "README.md"),
    ("Tracklist + lyrics", "lyrics"),
    ("Music tracks", "music"),
    ("Album cover + posters", "cover-art"),
    ("Spotify / DistroKid package", "spotify/SPOTIFY-DISTRIBUTION-PACKAGE.md"),
    ("EPK / Press kit", "press/PRESS-KIT.md"),
    ("Social rollout (60-day)", "social/SOCIAL-ROLLOUT-PLAN.md"),
    ("Tour + merch catalog", "merch/TOUR-AND-MERCH.md"),
    ("Music video concepts + storyboards", "videos/VIDEO-CONCEPTS.md"),
    ("Podcast / radio interview", "press/podcast-interview.mp3"),
    ("ID3 metadata embedding", "music/tag-manifest.json"),
    ("LRC synced lyrics", "lyrics-lrc"),
];

/// Where a state file may be, best first.
fn addresses(state: Option<String>, album: Option<String>) -> Vec<String> {
    let album = album.map(|slug| encode(&slug));
    let of = |base: &str| album.as_ref().map(|slug| format!("{base}music/{slug}/state.json"));
    [state, Some("./state.json".into()), of("../"), Some("../.meta/state.json".into()), of("./")]
        .into_iter()
        .flatten()
        .collect()
}

fn label(status: &str) -> String {
    status.replace('-', " ").to_uppercase()
}

fn layer(state: &Value, number: usize) -> Value {
    items(&state["layers"]).into_iter().find(|layer| layer["id"] == number).unwrap_or_default()
}

fn status(state: &Value, number: usize) -> String {
    or(field(&layer(state, number), "status"), "todo")
}

fn date(iso: &str) -> String {
    match minute(iso) {
        text if text == "—" => text,
        text => format!("{text} UTC"),
    }
}

fn title(state: &Value) -> String {
    let album = &state["album"];
    match or(field(album, "title"), &field(album, "slug")) {
        name if name.is_empty() => "Album Pipeline".into(),
        name => format!("{name} · pipeline"),
    }
}

fn subtitle(state: &Value) -> String {
    let parts: Vec<_> = ["artist", "genre", "scope"].map(|key| field(&state["album"], key)).into();
    let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    or(parts.join(" · "), "No active album state yet.")
}

fn board(state: &Value, source: &str) -> String {
    let album = &state["album"];
    let slug = [field(album, "slug"), field(state, "albumSlug"), "album".into()];
    let slug = encode(slug.iter().find(|slug| !slug.is_empty()).map_or("album", |slug| slug));
    let states: Vec<_> = (1..=12).map(|number| status(state, number)).collect();
    let count = |wanted: &str| states.iter().filter(|status| *status == wanted).count();
    let summary = format!(
        "{} of 12 layers complete · {} in progress · {} blocked · {} todo",
        count("done"),
        count("in-progress"),
        count("blocked"),
        count("todo"),
    );
    let facts: String = [("Artist", "artist"), ("Album", "title"), ("Scope", "scope"), ("Genre", "genre")]
        .iter()
        .map(|(name, key)| format!("<div><dt>{name}</dt><dd>{}</dd></div>", esc(&or(field(album, key), "—"))))
        .chain([("Slug", field(album, "slug")), ("Schema", field(state, "schemaVersion"))].map(
            |(name, value)| {
                format!("<div><dt>{name}</dt><dd><code>{}</code></dd></div>", esc(&or(value, "—")))
            },
        ))
        .collect();
    let segments: String = states
        .iter()
        .map(|status| {
            format!("<span class=\"seg {s}\" title=\"{}\"></span>", esc(&label(status)), s = esc(status))
        })
        .collect();
    let cards: String = LAYERS
        .iter()
        .zip(&states)
        .enumerate()
        .map(|(i, ((name, file), status))| {
            let updated = match field(&layer(state, i + 1), "updatedAt") {
                when if when.is_empty() => "no timestamp".into(),
                when => format!("updated {}", date(&when)),
            };
            format!(
                "<article class=\"layer-card\" data-status=\"{}\"><span class=\"num\">{:02}</span><h3>{}</h3>\
                 <span class=\"status-badge\">{}</span><div class=\"meta\">{updated}</div>\
                 <a class=\"open-link\" href=\"../music/{slug}/{file}\" target=\"_blank\" rel=\"noopener\">open layer →</a>\
                 </article>",
                esc(status),
                i + 1,
                esc(name),
                esc(&label(status)),
            )
        })
        .collect();
    let next = &state["nextAction"];
    let next = if next.is_object() {
        let link = field(next, "link");
        let link = if link.is_empty() { link } else { format!("<p><code>{}</code></p>", esc(&link)) };
        format!(
            "<div class=\"next-action\"><span class=\"arrow\" aria-hidden=\"true\">→</span><div class=\"body\">\
             <h2>NEXT ACTION · {}</h2><p>{}</p>{link}</div></div>",
            esc(&or(field(next, "for"), "user").to_uppercase()),
            esc(&field(next, "text")),
        )
    } else {
        String::new()
    };
    format!(
        "<section class=\"meta-bar\" aria-label=\"Album summary\"><dl>{facts}</dl></section>\
         <section class=\"progress-section\" aria-label=\"Pipeline progress\"><h2>PROGRESS</h2>\
         <div class=\"progress-bar\" role=\"img\" aria-label=\"{summary}\">{segments}</div>\
         <div class=\"progress-summary\">{summary}</div></section>{next}\
         <section aria-label=\"Pipeline layers\"><h2 class=\"layers-h2\">LAYERS</h2>\
         <div class=\"layers-grid\">{cards}</div></section>\
         <p class=\"source\">reading from <code>{}</code> · polling every {}s</p>",
        esc(source),
        POLL / 1000,
    )
}

fn nothing(reason: &str) -> String {
    format!(
        "<section class=\"empty-state\"><h2>No active album yet</h2><p>{}</p>\
         <a class=\"button\" href=\"./intake.html\">Open intake form →</a></section>",
        esc(reason)
    )
}

async fn load() {
    let mark = |class: &str, on: bool| {
        if let Some(label) = dom::id::<web_sys::Element>("updateLabel") {
            dom::toggle(&label, class, on);
        }
    };
    for address in addresses(dom::query("state"), dom::query("album")) {
        let Ok(state) = dom::get(&address).await else { continue };
        let updated = field(&state, "updatedAt");
        let old = timestamp(&updated).is_some_and(|then| dom::now() - then > STALE);
        dom::set_text("dashTitle", &title(&state));
        dom::set_text("dashSubtitle", &subtitle(&state));
        dom::set_text("updateText", &format!("LAST UPDATE {}", date(&updated)));
        dom::set_html("body", &board(&state, &address));
        mark("is-error", false);
        return mark("is-stale", old);
    }
    dom::set_text("dashTitle", "Album Pipeline · empty");
    dom::set_text("dashSubtitle", "No active album state yet.");
    dom::set_text("updateText", "— · —");
    dom::set_html(
        "body",
        &nothing(
            "Open the intake form to start a new project. The dashboard shows it once it has a state.json.",
        ),
    );
    mark("is-stale", false);
    mark("is-error", true);
}

pub fn start() {
    dom::spawn(load());
    dom::every(POLL, || dom::spawn(load()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_board_counts_and_dates_the_layers() {
        let state = json!({
            "schemaVersion": "1", "updatedAt": "2026-06-25T10:11:12Z",
            "album": {"title": "Harbor <Lights>", "slug": "harbor lights", "artist": "Maren Sol"},
            "layers": [{"id": 1, "status": "done", "updatedAt": "2026-06-24T09:00:00Z"}, {"id": 2, "status": "in-progress"}],
            "nextAction": {"for": "agent", "text": "Write"},
        });
        let html = board(&state, "./state.json");
        assert!(html.contains("1 of 12 layers complete · 1 in progress · 0 blocked · 10 todo"));
        assert_eq!(html.matches("layer-card").count(), 12);
        assert!(html.contains("updated 2026-06-24 09:00 UTC") && html.contains("IN PROGRESS"));
        assert!(html.contains("NEXT ACTION · AGENT") && html.contains("../music/harbor%20lights/lyrics-lrc"));
        assert_eq!(title(&state), "Harbor <Lights> · pipeline");
        assert_eq!(subtitle(&state), "Maren Sol");
    }

    #[test]
    fn an_empty_state_is_a_board_with_nothing_done() {
        let state = json!({"albums": {}, "schema": "v1"});
        assert!(board(&state, "x").contains("0 of 12 layers complete"));
        assert_eq!(title(&state), "Album Pipeline");
        assert_eq!(date(""), "—");
    }

    #[test]
    fn a_state_in_the_address_wins() {
        let found = addresses(Some("/x.json".into()), Some("a b".into()));
        assert_eq!(
            found,
            [
                "/x.json",
                "./state.json",
                "../music/a%20b/state.json",
                "../.meta/state.json",
                "./music/a%20b/state.json"
            ]
        );
        assert_eq!(addresses(None, None).len(), 2);
    }
}
