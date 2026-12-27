use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{bail, Context, Result};
use chrono::{Local, NaiveDate};
use regex::Regex;
use serde_yaml::{Mapping, Value};
use tempfile::NamedTempFile;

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
    pub summary_raw: String,
    pub summary: String,
    pub cover_raw: String,
    pub cover_url: String,
    pub body: String,
    pub html: String,
    pub reading_minutes: u32,
    pub source: Option<String>,
    pub source_path: PathBuf,
    pub source_dir: PathBuf,
}

pub(crate) fn document_dir(root: &Path, config: &Config, kind: DocKind) -> Result<PathBuf> {
    let name = match kind {
        DocKind::Post => &config.posts_dir,
        DocKind::Page => &config.pages_dir,
    };
    let mut dir = root.to_path_buf();
    for part in Path::new(name).components() {
        match part {
            Component::CurDir => continue,
            Component::Normal(part) => dir.push(part),
            _ => bail!("文库目录必须位于博客目录内：{name}"),
        }
        if dir.is_symlink() {
            bail!("文库目录不能经过符号链接：{}", dir.display());
        }
    }
    Ok(dir)
}

pub fn load_documents(root: &Path, config: &Config, kind: DocKind) -> Result<Vec<Document>> {
    let dir = document_dir(root, config, kind)?;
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

/// Read a single source without scanning and parsing the rest of the library.
pub fn load_document(root: &Path, config: &Config, path: &Path) -> Result<Document> {
    if !is_markdown(path) {
        bail!("只能打开 Markdown 文件");
    }
    for kind in [DocKind::Post, DocKind::Page] {
        let mut dir = document_dir(root, config, kind)?;
        let Ok(rel) = path.strip_prefix(&dir) else {
            continue;
        };
        for part in rel.components() {
            let Component::Normal(part) = part else {
                bail!("文档路径无效");
            };
            dir.push(part);
            if part.to_string_lossy().starts_with('.') || dir.is_symlink() {
                bail!("文档路径无效");
            }
        }
        if dir.is_file() {
            return load_one(path, kind).with_context(|| format!("解析 {}", path.display()));
        }
    }
    bail!("文库中找不到 {}", path.display())
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

pub(crate) fn collect_markdown(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.try_exists()? {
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
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect_markdown(&path, out)?;
        } else if kind.is_file() && is_markdown(&path) {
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
    let summary_raw = matter.summary.unwrap_or_default();
    let summary = summarize(&body, &summary_raw);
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
        summary_raw,
        summary,
        cover_raw: matter.cover.unwrap_or_default(),
        cover_url: String::new(),
        body,
        html: String::new(),
        reading_minutes,
        source: matter.source,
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
    source: Option<String>,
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
    let (map, body) = split_markdown(input)?;
    let matter = FrontMatter {
        source: optional_string(&map, "source"),
        title: optional_string(&map, "title"),
        slug: optional_string(&map, "slug"),
        date: optional_string(&map, "date"),
        updated: optional_string(&map, "updated"),
        category: optional_string(&map, "category"),
        summary: optional_string(&map, "summary"),
        cover: optional_string(&map, "cover"),
        draft: optional_bool(&map, "draft").unwrap_or(false),
        nav: optional_bool(&map, "nav"),
        tags: map.get("tags").map(tags_from).unwrap_or_default(),
    };
    Ok((matter, body.replace("\r\n", "\n")))
}

// Both read and save must agree on where the YAML ends. An indented "---" can
// be part of a YAML block scalar. Only the first empty line is a separator.
pub(crate) fn split_markdown(input: &str) -> Result<(Mapping, &str)> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let Some(rest) = input
        .strip_prefix("---\n")
        .or_else(|| input.strip_prefix("---\r\n"))
    else {
        return Ok((Mapping::new(), input));
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            let map = serde_yaml::from_str::<Option<Mapping>>(&rest[..offset])
                .context("文章开头需要使用 YAML 键值对")?
                .unwrap_or_default();
            let body = &rest[offset + line.len()..];
            let body = body
                .strip_prefix("\r\n")
                .or_else(|| body.strip_prefix('\n'))
                .unwrap_or(body);
            return Ok((map, body));
        }
        offset += line.len();
    }
    bail!("前言缺少结束标记 ---")
}

fn optional_string(map: &Mapping, key: &str) -> Option<String> {
    map.get(key)
        .and_then(scalar_string)
        .filter(|value| !value.is_empty())
}

fn optional_bool(map: &Mapping, key: &str) -> Option<bool> {
    let value = map.get(key)?;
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
    if let Some(date_part) = stem.get(..10) {
        let rest = &stem[10..];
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

fn summarize(body: &str, explicit: &str) -> String {
    if !explicit.trim().is_empty() {
        return truncate(explicit.trim(), 200);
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
    chars.div_ceil(400).max(1) as u32
}

#[derive(Clone, Default, serde::Deserialize)]
pub struct MarkdownDraft {
    pub title: String,
    pub date: String,
    pub category: String,
    pub tags: Vec<String>,
    pub draft: bool,
    pub summary: String,
    // None keeps the original front matter for callers that do not edit covers.
    pub cover: Option<String>,
    pub body: String,
    pub is_page: bool,
    pub nav: bool,
}

impl MarkdownDraft {
    pub(crate) fn write_to(&self, writer: &mut impl Write, mut map: Mapping) -> Result<()> {
        if self.title.trim().is_empty() {
            bail!("标题不能为空");
        }
        put_string(&mut map, "title", self.title.trim());
        if !self.is_page || !self.date.trim().is_empty() {
            let date = NaiveDate::parse_from_str(self.date.trim(), "%Y-%m-%d")
                .context("请使用有效的日期，格式为 YYYY-MM-DD")?;
            // An imported post may have a time and time zone the editor doesn't show.
            if optional_string(&map, "date")
                .as_deref()
                .and_then(parse_date)
                != Some(date)
            {
                put_string(&mut map, "date", &date.to_string());
            }
        }
        for (key, value) in [
            ("category", self.category.trim()),
            ("summary", self.summary.trim()),
        ] {
            if value.is_empty() {
                map.remove(key);
            } else {
                put_string(&mut map, key, value);
            }
        }
        if let Some(cover) = self.cover.as_deref().map(str::trim) {
            if cover.is_empty() {
                map.remove("cover");
            } else {
                put_string(&mut map, "cover", cover);
            }
        }
        if self.tags.is_empty() {
            map.remove("tags");
        } else {
            map.insert("tags".into(), serde_yaml::to_value(&self.tags)?);
        }
        map.insert("draft".into(), self.draft.into());
        if self.is_page {
            map.insert("nav".into(), self.nav.into());
        }
        let yaml = serde_yaml::to_string(&map).context("无法写出文章前言")?;
        let yaml = yaml.strip_prefix("---\n").unwrap_or(&yaml);
        write!(writer, "---\n{yaml}---\n\n{}", self.body)?;
        Ok(())
    }
}

pub fn save_document(path: &Path, draft: &MarkdownDraft) -> Result<()> {
    let parent = path.parent().context("文档路径无效")?;
    let (map, permissions) = match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_file() || meta.permissions().readonly() {
                bail!("无法写入 {}", path.display());
            }
            let source = fs::read_to_string(path)?;
            let (map, _) = split_markdown(&source)?;
            (map, Some(meta.permissions()))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(parent)?;
            (Mapping::new(), None)
        }
        Err(err) => return Err(err.into()),
    };
    // Stage beside the source so the final rename is atomic on the same filesystem.
    let mut pending = NamedTempFile::new_in(parent)?;
    draft.write_to(&mut pending, map)?;
    if let Some(permissions) = permissions {
        pending.as_file().set_permissions(permissions)?;
        pending.persist(path)?;
    } else {
        pending.persist_noclobber(path)?;
    }
    Ok(())
}

fn put_string(map: &mut Mapping, key: &str, value: &str) {
    map.insert(key.into(), value.into());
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
        assert_eq!(summarize("段落一\n\n段落二", ""), "段落一 段落二");
    }

    #[test]
    fn saving_preserves_whitespace_and_unedited_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("显示器照明.md");
        let original = "\u{feff}---\r\nslug: desk-lamp\r\ndate: 2026-10-16T09:45:00+08:00\r\ncover: ../media/a.jpg\r\nupdated: 2026-10-19\r\nextra:\r\n  notes: |\r\n    ---\r\n    keep\r\n---\r\n\r\n正文\r\n";
        fs::write(&path, original).unwrap();
        let initial = load_one(&path, DocKind::Post).unwrap();
        assert_eq!(initial.summary, "正文");
        assert!(initial.summary_raw.is_empty());
        assert_eq!(initial.body, "正文\n");
        let mut draft = MarkdownDraft {
            title: "# 灯: [改造]".into(),
            date: "2026-10-16".into(),
            category: "生活: 改造".into(),
            tags: vec!["diy".into(), "#1".into()],
            body: "\n    正文 ![图](../media/a.jpg)  \n\n\n".into(),
            ..Default::default()
        };
        for _ in 0..3 {
            save_document(&path, &draft).unwrap();
            let doc = load_one(&path, DocKind::Post).unwrap();
            assert_eq!(doc.slug, "desk-lamp");
            assert_eq!(doc.title, draft.title);
            assert_eq!(doc.tags, draft.tags);
            assert_eq!(doc.cover_raw, "../media/a.jpg");
            assert_eq!(doc.updated.to_string(), "2026-10-19");
            assert_eq!(doc.body, "\n    正文 ![图](../media/a.jpg)  \n\n\n");
            assert!(doc.summary_raw.is_empty());
            draft.body = doc.body;
        }
        let text = fs::read_to_string(&path).unwrap();
        let (map, _) = split_markdown(&text).unwrap();
        assert_eq!(map["date"], "2026-10-16T09:45:00+08:00");
        assert_eq!(map["extra"]["notes"], "---\nkeep\n");

        draft.summary = "长摘要".repeat(150);
        draft.body = "没有结尾换行".into();
        save_document(&path, &draft).unwrap();
        let doc = load_one(&path, DocKind::Post).unwrap();
        assert_eq!(doc.summary_raw, draft.summary);
        assert_eq!(doc.body, draft.body);
    }

    #[test]
    fn invalid_date_or_invalid_yaml_never_replaces_existing_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("test.md");
        let mut draft = MarkdownDraft {
            title: "测试".into(),
            date: "2026-02-29".into(),
            ..Default::default()
        };
        fs::write(&path, "原稿").unwrap();
        assert!(save_document(&path, &draft).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "原稿");
        draft.date = "2026-02-28".into();
        for bad in ["---\nslug: [\n---\n原稿", "---\nslug: 未闭合\n原稿"] {
            fs::write(&path, bad).unwrap();
            assert!(save_document(&path, &draft).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), bad);
        }
    }

    #[test]
    fn loads_single_unicode_filename_without_parsing_neighbors() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let config = crate::config::load_config(root).unwrap();
        fs::create_dir_all(root.join("posts/随笔")).unwrap();
        let path = root.join("posts/随笔/没有日期的标题.markdown");
        fs::write(&path, "正文").unwrap();
        fs::write(root.join("posts/bad.md"), "---\n未闭合").unwrap();
        let doc = load_document(root, &config, &path).unwrap();
        assert_eq!(doc.slug, "没有日期的标题");
        assert_eq!(doc.title, "没有日期的标题");
        let outside = root.join("other.md");
        fs::write(&outside, "文库外").unwrap();
        assert!(load_document(root, &config, &outside).is_err());
        assert!(load_document(root, &config, &root.join("posts/../other.md")).is_err());
        #[cfg(unix)]
        {
            let link = root.join("posts/link.md");
            std::os::unix::fs::symlink(outside, &link).unwrap();
            assert!(load_document(root, &config, &link).is_err());
        }
    }
}
