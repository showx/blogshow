use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::{Local, NaiveDate};
use regex::Regex;
use serde_yaml::Value;
use std::sync::LazyLock;

use crate::config::Config;
use crate::util::{mtime_date, parse_date, safe_segment};

static IMAGE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[([^\]]*)\]\([^)]*\)").unwrap());
static LINK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\([^)]*\)").unwrap());

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    Post,
    Page,
}

#[derive(Clone)]
pub struct Document {
    pub kind: DocKind,
    pub title: String,
    pub slug: String,
    pub date: NaiveDate,
    pub updated: NaiveDate,
    pub category: String,
    pub category_slug: String,
    pub tags: Vec<String>,
    pub draft: bool,
    pub nav: bool,
    pub summary: String,
    pub cover_raw: String,
    pub cover_url: String,
    pub body: String,
    pub html: String,
    pub reading_minutes: u32,
    pub source_path: PathBuf,
    pub source_dir: PathBuf,
}

pub fn load_documents(root: &Path, config: &Config, kind: DocKind) -> Result<Vec<Document>> {
    let dir = root.join(match kind {
        DocKind::Post => &config.posts_dir,
        DocKind::Page => &config.pages_dir,
    });
    let mut files = Vec::new();
    collect_markdown(&dir, &mut files)?;
    files.sort();
    let mut docs = Vec::new();
    for path in files {
        docs.push(load_one(&path, kind).with_context(|| format!("解析 {}", path.display()))?);
    }
    dedup_slugs(&mut docs);
    Ok(docs)
}

fn collect_markdown(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    let mut entries = fs::read_dir(dir)
        .with_context(|| format!("无法读取 {}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            collect_markdown(&path, out)?;
        } else if name.ends_with(".md") || name.ends_with(".markdown") {
            out.push(path);
        }
    }
    Ok(())
}

fn load_one(path: &Path, kind: DocKind) -> Result<Document> {
    let raw = fs::read_to_string(path)?;
    let (matter, body) = split_front_matter(&raw)?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("post");
    let (file_date, file_slug) = split_dated_stem(stem);
    let title = matter
        .title
        .filter(|title| !title.trim().is_empty())
        .or_else(|| first_heading(&body))
        .unwrap_or_else(|| file_slug.clone());
    let slug_source = matter
        .slug
        .filter(|slug| !slug.trim().is_empty())
        .unwrap_or(file_slug);
    let date = matter
        .date
        .as_deref()
        .and_then(parse_date)
        .or(file_date)
        .or_else(|| mtime_date(path))
        .unwrap_or_else(|| Local::now().date_naive());
    let updated = matter
        .updated
        .as_deref()
        .and_then(parse_date)
        .unwrap_or(date);
    let category = matter.category.unwrap_or_default();
    let nav = matter.nav.unwrap_or(kind == DocKind::Page);
    let summary = summarize(&body, matter.summary);
    let reading_minutes = reading_minutes(&body);
    Ok(Document {
        kind,
        slug: safe_segment(&slug_source),
        title: title.trim().to_string(),
        date,
        updated,
        category_slug: if category.trim().is_empty() {
            String::new()
        } else {
            safe_segment(&category)
        },
        category: category.trim().to_string(),
        tags: matter.tags,
        draft: matter.draft,
        nav,
        summary,
        cover_raw: matter.cover.unwrap_or_default(),
        cover_url: String::new(),
        body,
        html: String::new(),
        reading_minutes,
        source_path: path.to_path_buf(),
        source_dir: path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(".")),
    })
}

fn dedup_slugs(docs: &mut [Document]) {
    let mut seen = std::collections::BTreeSet::new();
    for doc in docs.iter_mut() {
        let mut slug = doc.slug.clone();
        if slug.is_empty() {
            slug = "post".to_string();
        }
        if seen.contains(&slug) {
            let mut index = 2;
            while seen.contains(&format!("{slug}-{index}")) {
                index += 1;
            }
            slug = format!("{slug}-{index}");
        }
        seen.insert(slug.clone());
        doc.slug = slug;
    }
}

struct FrontMatter {
    title: Option<String>,
    slug: Option<String>,
    date: Option<String>,
    updated: Option<String>,
    category: Option<String>,
    tags: Vec<String>,
    draft: bool,
    summary: Option<String>,
    cover: Option<String>,
    nav: Option<bool>,
}

fn split_front_matter(input: &str) -> Result<(FrontMatter, String)> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let input = input.replace("\r\n", "\n");
    if !input.starts_with("---\n") {
        return Ok((empty_matter(), input));
    }
    let rest = &input[4..];
    let mut yaml = Vec::new();
    let mut closed = false;
    let mut body = Vec::new();
    for (index, line) in rest.lines().enumerate() {
        if !closed {
            if line.trim() == "---" {
                closed = true;
                continue;
            }
            if index == 0 && line.trim().is_empty() {
                continue;
            }
            yaml.push(line);
        } else {
            body.push(line);
        }
    }
    if !closed {
        bail!("前言缺少结束标记 ---");
    }
    let matter = parse_matter(&yaml.join("\n"))?;
    Ok((matter, body.join("\n")))
}

fn empty_matter() -> FrontMatter {
    FrontMatter {
        title: None,
        slug: None,
        date: None,
        updated: None,
        category: None,
        tags: Vec::new(),
        draft: false,
        summary: None,
        cover: None,
        nav: None,
    }
}

fn parse_matter(yaml: &str) -> Result<FrontMatter> {
    if yaml.trim().is_empty() {
        return Ok(empty_matter());
    }
    let value: Value = serde_yaml::from_str(yaml).context("前言不是合法的 YAML")?;
    let Some(map) = value.as_mapping() else {
        bail!("前言需要写成键值");
    };
    let mut matter = empty_matter();
    matter.title = optional_string(map, "title");
    matter.slug = optional_string(map, "slug");
    matter.date = optional_string(map, "date");
    matter.updated = optional_string(map, "updated");
    matter.category = optional_string(map, "category");
    matter.summary = optional_string(map, "summary");
    matter.cover = optional_string(map, "cover");
    matter.draft = optional_bool(map, "draft").unwrap_or(false);
    matter.nav = optional_bool(map, "nav");
    if let Some(tags) = map.get(Value::String("tags".into())) {
        matter.tags = tags_from(tags);
    }
    Ok(matter)
}

fn optional_string(map: &serde_yaml::Mapping, key: &str) -> Option<String> {
    map.get(Value::String(key.into()))
        .and_then(scalar_string)
        .filter(|value| !value.is_empty())
}

fn optional_bool(map: &serde_yaml::Mapping, key: &str) -> Option<bool> {
    let value = map.get(Value::String(key.into()))?;
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => Some(true),
            "false" | "no" | "0" => Some(false),
            _ => None,
        },
        Value::Number(number) => number.as_i64().map(|number| number != 0),
        _ => None,
    }
}

fn scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().to_string()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn tags_from(value: &Value) -> Vec<String> {
    match value {
        Value::Sequence(items) => items
            .iter()
            .filter_map(scalar_string)
            .filter(|tag| !tag.is_empty())
            .collect(),
        Value::String(text) => text
            .split([',', '，'])
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn first_heading(body: &str) -> Option<String> {
    for line in body.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("# ") {
            let rest = rest.trim();
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
        }
    }
    None
}

fn split_dated_stem(stem: &str) -> (Option<NaiveDate>, String) {
    if stem.len() >= 11 {
        let (date_part, rest) = stem.split_at(10);
        if matches!(rest.chars().next(), Some('-' | '_')) {
            if let Some(date) = parse_date(date_part) {
                let slug = rest.trim_start_matches(['-', '_']).to_string();
                if !slug.is_empty() {
                    return (Some(date), slug);
                }
            }
        }
    }
    (None, stem.to_string())
}

fn summarize(body: &str, explicit: Option<String>) -> String {
    if let Some(summary) = explicit {
        let summary = summary.trim();
        if !summary.is_empty() {
            return truncate(summary, 200);
        }
    }
    let mut text = String::new();
    let mut in_code = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        text.push_str(trimmed);
        text.push(' ');
        if text.chars().count() > 220 {
            break;
        }
    }
    let text = IMAGE_RE.replace_all(&text, " ");
    let text = LINK_RE.replace_all(&text, "$1");
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate(&collapsed, 120)
}

fn truncate(input: &str, limit: usize) -> String {
    let count = input.chars().count();
    if count <= limit {
        input.to_string()
    } else {
        let truncated: String = input.chars().take(limit).collect();
        format!("{truncated}…")
    }
}

fn reading_minutes(body: &str) -> u32 {
    let chars = body.chars().filter(|ch| !ch.is_whitespace()).count();
    ((chars / 400).max(1)) as u32
}

#[derive(Clone)]
pub struct MarkdownDraft {
    pub title: String,
    pub date: String,
    pub category: String,
    pub tags: Vec<String>,
    pub draft: bool,
    pub summary: String,
    pub body: String,
    pub is_page: bool,
    pub nav: bool,
}

pub fn save_document(path: &Path, draft: &MarkdownDraft) -> Result<()> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let mut map = yaml_map_from(&existing);
    put_string(&mut map, "title", draft.title.trim());
    put_string(&mut map, "date", draft.date.trim());
    if draft.category.trim().is_empty() {
        map.remove(Value::String("category".into()));
    } else {
        put_string(&mut map, "category", draft.category.trim());
    }
    if draft.tags.is_empty() {
        map.remove(Value::String("tags".into()));
    } else {
        map.insert(
            Value::String("tags".into()),
            Value::Sequence(draft.tags.iter().cloned().map(Value::String).collect()),
        );
    }
    map.insert(Value::String("draft".into()), Value::Bool(draft.draft));
    if draft.summary.trim().is_empty() {
        map.remove(Value::String("summary".into()));
    } else {
        put_string(&mut map, "summary", draft.summary.trim());
    }
    if draft.is_page {
        map.insert(Value::String("nav".into()), Value::Bool(draft.nav));
    }
    let mut yaml = serde_yaml::to_string(&map).context("无法写出文章前言")?;
    if let Some(rest) = yaml.strip_prefix("---\n") {
        yaml = rest.to_string();
    }
    if !yaml.ends_with('\n') {
        yaml.push('\n');
    }
    let body = draft.body.trim_end_matches(['\n', '\r']);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, format!("---\n{yaml}---\n\n{body}\n"))?;
    Ok(())
}

fn put_string(map: &mut serde_yaml::Mapping, key: &str, value: &str) {
    map.insert(
        Value::String(key.into()),
        Value::String(value.to_string()),
    );
}

fn yaml_map_from(input: &str) -> serde_yaml::Mapping {
    let input = input
        .strip_prefix('\u{feff}')
        .unwrap_or(input)
        .replace("\r\n", "\n");
    if !input.starts_with("---\n") {
        return serde_yaml::Mapping::new();
    }
    let mut lines = Vec::new();
    for line in input[4..].lines() {
        if line.trim() == "---" {
            break;
        }
        lines.push(line);
    }
    serde_yaml::from_str::<Value>(&lines.join("\n"))
        .ok()
        .and_then(|value| match value {
            Value::Mapping(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_front_matter_and_summary() {
        let (matter, body) = split_front_matter(
            "---\ntitle: 灯\ndate: 2022-12-20\ntags: [生活, diy]\ndraft: false\n---\nhello\n",
        )
        .unwrap();
        assert_eq!(matter.title.as_deref(), Some("灯"));
        assert_eq!(matter.tags, vec!["生活".to_string(), "diy".to_string()]);
        assert!(body.starts_with("hello"));
        assert_eq!(summarize("段落一\n\n段落二", None), "段落一 段落二");
    }

    #[test]
    fn save_keeps_body_and_title() {
        let path = std::env::temp_dir().join(format!(
            "blogshow-draft-{}.md",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        save_document(
            &path,
            &MarkdownDraft {
                title: "显示器灯".into(),
                date: "2026-10-16".into(),
                category: "生活".into(),
                tags: vec!["diy".into()],
                draft: false,
                summary: "摘要".into(),
                body: "正文 ![图](../media/a.jpg)".into(),
                is_page: false,
                nav: false,
            },
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("显示器灯"));
        assert!(text.contains("正文"));
        assert!(text.contains("../media/a.jpg"));
        let _ = fs::remove_file(path);
    }
}
