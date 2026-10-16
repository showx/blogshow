use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Datelike, Local, NaiveDate};

pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn safe_segment(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        let blocked = ch.is_control()
            || ch.is_whitespace()
            || matches!(
                ch,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '#'
            );
        if blocked {
            if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
        } else {
            out.push(ch);
            prev_dash = false;
        }
    }
    let out = out.trim_matches('.').trim_matches('-').to_string();
    if out.is_empty() || out == "." || out == ".." {
        "post".to_string()
    } else {
        out
    }
}

pub fn encode_segment(input: &str) -> String {
    let mut out = String::new();
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn decode_percent(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(
                std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""),
                16,
            ) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn join_base(base: &str, rel: &str) -> String {
    let rel = rel.trim_start_matches('/');
    if rel.is_empty() {
        base.to_string()
    } else {
        format!("{base}{rel}")
    }
}

pub fn absolute_url(origin: &str, rooted: &str) -> String {
    if rooted.starts_with("http://") || rooted.starts_with("https://") {
        return rooted.to_string();
    }
    if rooted.starts_with('/') {
        format!("{origin}{rooted}")
    } else {
        format!("{origin}/{rooted}")
    }
}

pub fn parse_date(raw: &str) -> Option<NaiveDate> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let date_part = raw.split(['T', ' ']).next().unwrap_or(raw);
    for format in ["%Y-%m-%d", "%Y/%m/%d", "%Y.%m.%d"] {
        if let Ok(date) = NaiveDate::parse_from_str(date_part, format) {
            return Some(date);
        }
    }
    None
}

pub fn display_date(date: NaiveDate) -> String {
    format!("{}年{}月{}日", date.year(), date.month(), date.day())
}

pub fn mtime_date(path: &Path) -> Option<NaiveDate> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let local: DateTime<Local> = modified.into();
    Some(local.date_naive())
}

pub fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn is_remote_url(value: &str) -> bool {
    let value = value.trim();
    value.is_empty()
        || value.starts_with('#')
        || value.starts_with("//")
        || value.starts_with("data:")
        || value.starts_with("mailto:")
        || value.contains("://")
}

pub fn extension_of(src: &str) -> String {
    let path = src.split(['?', '#']).next().unwrap_or(src);
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn is_video_src(src: &str) -> bool {
    matches!(
        extension_of(src).as_str(),
        "mp4" | "webm" | "ogv" | "ogg" | "mov" | "m4v"
    )
}

pub fn is_image_src(src: &str) -> bool {
    matches!(
        extension_of(src).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif" | "bmp"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_keeps_chinese_and_drops_slashes() {
        assert_eq!(safe_segment("  diy之显示器灯  "), "diy之显示器灯");
        assert_eq!(safe_segment("a/b c"), "a-b-c");
        assert_eq!(safe_segment("../"), "post");
    }

    #[test]
    fn percent_roundtrip_for_chinese() {
        let encoded = encode_segment("服务端");
        assert_eq!(decode_percent(&encoded), "服务端");
        assert!(encoded.starts_with('%'));
    }
}
