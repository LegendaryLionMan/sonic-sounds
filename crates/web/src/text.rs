//! Text helpers shared by every page. No browser access, so they are tested natively.

use serde_json::Value;

/// Escapes text for HTML content and quoted attributes.
pub fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Percent-encodes one path segment or query value, like `encodeURIComponent`.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => out.push(b as char),
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => out.push(b as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Field as text: strings as they are, numbers and booleans printed, anything else empty.
pub fn field(row: &Value, key: &str) -> String {
    match &row[key] {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => String::new(),
    }
}

/// First field with text.
pub fn first(row: &Value, keys: &[&str]) -> String {
    keys.iter().map(|key| field(row, key)).find(|text| !text.is_empty()).unwrap_or_default()
}

pub fn or(text: String, fallback: &str) -> String {
    if text.is_empty() { fallback.into() } else { text }
}

/// Accepts a bare list or `{items: [...]}`.
pub fn items(value: &Value) -> Vec<Value> {
    value.as_array().or_else(|| value["items"].as_array()).cloned().unwrap_or_default()
}

/// `m:ss`.
pub fn clock(seconds: f64) -> String {
    let total = if seconds.is_finite() { seconds.max(0.0) as u64 } else { 0 };
    format!("{}:{:02}", total / 60, total % 60)
}

pub fn duration(row: &Value, missing: &str) -> String {
    let seconds = row["duration_sec"].as_f64().or_else(|| row["duration_ms"].as_f64().map(|ms| ms / 1000.0));
    seconds.map_or_else(|| missing.into(), clock)
}

pub fn bytes(count: f64) -> String {
    const KB: f64 = 1024.0;
    if count < KB {
        format!("{count} B")
    } else if count < KB * KB {
        format!("{:.1} KB", count / KB)
    } else {
        format!("{:.2} MB", count / KB / KB)
    }
}

pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(40);
    out.trim_end_matches('-').into()
}

/// Milliseconds since 1970 of `YYYY-MM-DD[ T]HH:MM[:SS[.fff]][Z]`. The daemon stores UTC.
pub fn timestamp(text: &str) -> Option<f64> {
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days since 1970, counting years from March so the leap day comes last.
    let shifted = if month > 2 { year } else { year - 1 };
    let days = 365 * shifted + shifted.div_euclid(4) - shifted.div_euclid(100)
        + shifted.div_euclid(400)
        + (153 * ((month + 9) % 12) + 2) / 5
        + day
        - 1
        - 719_468;
    let (hour, minute) = (number(11, 13).unwrap_or(0), number(14, 16).unwrap_or(0));
    let seconds = number(17, 19).unwrap_or(0);
    Some((((days * 24 + hour) * 60 + minute) * 60 + seconds) as f64 * 1000.0)
}

/// `YYYY-MM-DD HH:MM`, or a dash when the text is not a date.
pub fn minute(iso: &str) -> String {
    match (timestamp(iso), iso.get(..16)) {
        (Some(_), Some(text)) => text.replace('T', " "),
        _ => "—".into(),
    }
}

pub fn ago(iso: &str, now: f64) -> String {
    let Some(then) = timestamp(iso) else { return "—".into() };
    let seconds = ((now - then) / 1000.0) as i64;
    match seconds {
        ..60 => "just now".into(),
        60..3600 => format!("{}m ago", seconds / 60),
        3600..86400 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86400),
    }
}

/// One or two capitals shown while an album has no cover.
pub fn initials(title: &str, count: usize) -> String {
    title.chars().take(count).collect::<String>().to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn markup_and_addresses_are_escaped() {
        assert_eq!(esc(r#"<b a="1">'&"#), "&lt;b a=&quot;1&quot;&gt;&#39;&amp;");
        assert_eq!(encode("half-light-hours:01"), "half-light-hours%3A01");
        assert_eq!(encode("cover art/é.png"), "cover%20art%2F%C3%A9.png");
    }

    #[test]
    fn times_and_sizes_read_well() {
        assert_eq!(clock(204.9), "3:24");
        assert_eq!(clock(f64::NAN), "0:00");
        assert_eq!(duration(&json!({"duration_ms": 61000}), "—"), "1:01");
        assert_eq!(duration(&json!({}), "—"), "—");
        assert_eq!([bytes(12.0), bytes(2048.0), bytes(3145728.0)], ["12 B", "2.0 KB", "3.00 MB"]);
    }

    #[test]
    fn dates_are_utc_with_either_separator() {
        assert_eq!(timestamp("1970-01-01 00:00:01"), Some(1000.0));
        assert_eq!(timestamp("2024-02-29T12:30:00Z"), Some(1_709_209_800_000.0));
        assert_eq!(timestamp("2026-12-24"), Some(1_798_070_400_000.0));
        assert_eq!(timestamp("soon"), None);
        assert_eq!(minute("2026-06-25T10:11:12.345Z"), "2026-06-25 10:11");
        let now = timestamp("2026-06-25 12:00:00").unwrap();
        assert_eq!(ago("2026-06-25 11:59:30", now), "just now");
        assert_eq!(ago("2026-06-25 09:00:00", now), "3h ago");
        assert_eq!(ago("2026-06-20 09:00:00", now), "5d ago");
        assert_eq!(ago("", now), "—");
    }

    #[test]
    fn slugs_stay_inside_forty_characters() {
        assert_eq!(slug("  Maren Sol — Half-Light Hours! "), "maren-sol-half-light-hours");
        assert_eq!(slug(&"ab ".repeat(30)).len(), 40);
        assert_eq!(slug("¿?"), "");
    }

    #[test]
    fn lists_may_be_bare_or_wrapped() {
        assert_eq!(items(&json!([1])).len(), 1);
        assert_eq!(items(&json!({"items": [1, 2]})).len(), 2);
        assert!(items(&json!(null)).is_empty());
    }
}
