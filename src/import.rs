use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, NaiveDate};
use scraper::{ElementRef, Html, Node, Selector};
use serde_yaml::Value;

use crate::config::load_config;
use crate::content::{collect_markdown, split_markdown};
use crate::util::{
    decode_percent, encode_segment, is_video_src, normalize_path, parse_date, safe_segment,
};

pub struct ImportReport {
    pub imported: usize,
    pub skipped: usize,
    pub images: usize,
    pub failed: usize,
}

struct ImportPaths {
    posts: PathBuf,
    media: PathBuf,
    media_href: String,
}

impl ImportPaths {
    fn new(root: &Path) -> Result<Self> {
        let config = load_config(root)?;
        crate::build::source_dirs(root, &config)?;
        let posts = normalize_path(Path::new(&config.posts_dir));
        let media = normalize_path(Path::new(&config.media_dir));
        let encoded = media
            .iter()
            .map(|part| encode_segment(&part.to_string_lossy()))
            .collect::<Vec<_>>()
            .join("/");
        Ok(Self {
            media_href: format!("{}{encoded}", "../".repeat(posts.components().count())),
            posts: root.join(posts),
            media: root.join(media),
        })
    }
}

pub fn import_published(root: &Path, site_url: &str) -> Result<ImportReport> {
    let config = root.join("blogshow.toml");
    if !config.is_file() || config.is_symlink() {
        bail!("博客目录内需要有 blogshow.toml 配置文件");
    }
    let paths = ImportPaths::new(root)?;
    let known = existing_sources(&paths.posts)?;
    let site = normalize_site(site_url)?;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(25))
        .redirects(5)
        .build();
    let archives = get_text(&agent, &format!("{site}/archives.html"))
        .or_else(|_| get_text(&agent, &format!("{site}/")))
        .context("无法打开网站归档。请填写站点首页，例如 https://你的用户名.github.io")?;
    let ids = post_ids(&archives);
    if ids.is_empty() {
        bail!("归档页里没有找到已生成的文章");
    }
    let site_title = site_title_of(&agent, &site, &archives);

    let skipped = ids.iter().filter(|id| known.contains(*id)).count();
    let pending: Vec<String> = ids.into_iter().filter(|id| !known.contains(id)).collect();
    let total = pending.len();
    let images = AtomicUsize::new(0);
    let failed = Mutex::new(Vec::<String>::new());
    fs::create_dir_all(&paths.posts)?;
    let cursor = AtomicUsize::new(0);

    std::thread::scope(|scope| {
        for _ in 0..4 {
            let agent = agent.clone();
            let pending = &pending;
            let site = &site;
            let paths = &paths;
            let images = &images;
            let failed = &failed;
            let cursor = &cursor;
            scope.spawn(move || loop {
                let index = cursor.fetch_add(1, Ordering::Relaxed);
                let Some(id) = pending.get(index) else {
                    break;
                };
                match fetch_post(&agent, paths, site, id) {
                    Ok(saved) => {
                        images.fetch_add(saved, Ordering::Relaxed);
                        let done = index + 1;
                        if done == total || done.is_multiple_of(20) {
                            eprintln!("已下载 {done}/{total} 篇");
                        }
                    }
                    Err(err) => failed
                        .lock()
                        .expect("failed")
                        .push(format!("{id}: {err:#}")),
                }
            });
        }
    });

    let failed = failed.into_inner().expect("failed");
    if !failed.is_empty() {
        eprintln!("有 {} 篇没有下载下来", failed.len());
        for item in failed.iter().take(8) {
            eprintln!("  {item}");
        }
    }
    if total > failed.len() {
        align_config(root, &site, &site_title)?;
        remove_scaffold_sample(&paths.posts);
    }
    Ok(ImportReport {
        imported: total - failed.len(),
        skipped,
        images: images.load(Ordering::Relaxed),
        failed: failed.len(),
    })
}

fn fetch_post(agent: &ureq::Agent, paths: &ImportPaths, site: &str, id: &str) -> Result<usize> {
    let page = get_text(agent, &format!("{site}/{id}")).with_context(|| format!("打不开 {id}"))?;
    let document = Html::parse_document(&page);
    let title_sel = sel("h1.title");
    let title = document
        .select(&title_sel)
        .next()
        .map(plain_text)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| id.trim_end_matches(".html").to_string());
    let date_sel = sel("span.date, .date");
    let date = document
        .select(&date_sel)
        .next()
        .and_then(|node| parse_date(&plain_text(node)))
        .or_else(|| date_from_id(id))
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).expect("date"));
    let category_sel = sel(".posted-in a");
    let category = document
        .select(&category_sel)
        .next()
        .map(plain_text)
        .unwrap_or_default();
    let mut tags = Vec::new();
    let tag_sel = sel("a.tag");
    for node in document.select(&tag_sel) {
        let tag = plain_text(node).trim_start_matches('#').trim().to_string();
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    let article_sel = sel("article.markdown-body");
    let article = document
        .select(&article_sel)
        .next()
        .with_context(|| format!("{id} 里没有文章正文"))?;
    let mut images = 0;
    let mut body = String::new();
    let mut cached = HashMap::new();
    let post_key = id.trim_end_matches(".html");
    for child in article.children() {
        render(child, &mut body, &mut |src| {
            cached
                .entry(src.to_string())
                .or_insert_with(|| localize(agent, paths, site, post_key, src, &mut images))
                .clone()
        });
    }
    let body = tidy(body);
    let mut slug = safe_segment(&title);
    while slug.len() > 180 {
        slug.pop();
    }
    let stem = format!("{date}-{slug}");
    let yaml = front_matter(
        &title,
        &date.format("%Y-%m-%d").to_string(),
        &category,
        &tags,
        id,
    )?;
    let text = format!("---\n{yaml}---\n\n{body}\n");
    write_unique(&paths.posts, &stem, ".md", Some(post_key), text.as_bytes())?;
    Ok(images)
}

fn localize(
    agent: &ureq::Agent,
    paths: &ImportPaths,
    site: &str,
    post_key: &str,
    src: &str,
    images: &mut usize,
) -> String {
    let src = src.trim();
    if src.is_empty() || src.starts_with("data:") || src.starts_with("mailto:") {
        return src.to_string();
    }
    let absolute = absolute_url(site, src);
    if !belongs_to_site(site, &absolute) && !src_is_relative(src) {
        return absolute;
    }
    let dir = paths.media.join(post_key);
    if dir.is_symlink() {
        return absolute;
    }
    let name = safe_segment(&decode_percent(&file_stem(&absolute)));
    let ext = extension_of_url(&absolute);
    let extension = if !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        format!(".{ext}")
    } else {
        String::new()
    };
    let Ok(bytes) = get_bytes(agent, &absolute) else {
        return absolute;
    };
    if bytes.is_empty() || looks_like_html(&bytes) || fs::create_dir_all(&dir).is_err() {
        return absolute;
    }
    let Ok(filename) = write_unique(&dir, &name, &extension, None, &bytes) else {
        return absolute;
    };
    *images += 1;
    format!(
        "{}/{post_key}/{}",
        paths.media_href,
        encode_segment(&filename)
    )
}

fn render(
    node: ego_tree::NodeRef<'_, Node>,
    out: &mut String,
    localize: &mut dyn FnMut(&str) -> String,
) {
    match node.value() {
        Node::Text(text) => {
            let value = text.text.as_ref();
            if !value.trim().is_empty() {
                out.push_str(&value.replace('\u{a0}', " "));
            }
        }
        Node::Element(element) => {
            let name = element.name();
            match name {
                "script" | "style" => {}
                "br" => out.push_str("  \n"),
                "hr" => out.push_str("\n\n---\n\n"),
                "img" | "source" => {
                    if let Some(src) = element.attr("src") {
                        push_media(out, element.attr("alt").unwrap_or(""), src, localize);
                    }
                }
                "video" => {
                    if let Some(src) = element.attr("src") {
                        push_media(out, element.attr("alt").unwrap_or("视频"), src, localize);
                    } else {
                        for child in node.children() {
                            render(child, out, localize);
                        }
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = name[1..].parse::<usize>().unwrap_or(2).clamp(1, 6);
                    let mut text = String::new();
                    for child in node.children() {
                        render(child, &mut text, localize);
                    }
                    let text = collapse_inline(&text);
                    if !text.is_empty() {
                        out.push_str(&format!("\n\n{} {text}\n\n", "#".repeat(level)));
                    }
                }
                "p" => {
                    let mut text = String::new();
                    for child in node.children() {
                        render(child, &mut text, localize);
                    }
                    let text = text.trim();
                    if !text.is_empty() {
                        out.push_str("\n\n");
                        out.push_str(text);
                        out.push_str("\n\n");
                    }
                }
                "blockquote" => {
                    let mut text = String::new();
                    for child in node.children() {
                        render(child, &mut text, localize);
                    }
                    for line in tidy(text).lines() {
                        out.push_str("\n> ");
                        out.push_str(line);
                    }
                    out.push_str("\n\n");
                }
                "pre" => push_code(node, out),
                "code" => {
                    let mut text = String::new();
                    for child in node.children() {
                        render(child, &mut text, localize);
                    }
                    let text = text.replace('\u{a0}', " ");
                    out.push('`');
                    out.push_str(text.trim());
                    out.push('`');
                }
                "ul" | "ol" => push_list(node, name == "ol", 0, out, localize),
                "a" => {
                    let mut text = String::new();
                    for child in node.children() {
                        render(child, &mut text, localize);
                    }
                    let text = collapse_inline(&text);
                    let href = element.attr("href").unwrap_or("").trim();
                    if href.is_empty() {
                        out.push_str(&text);
                    } else if text.is_empty() {
                        out.push_str(href);
                    } else {
                        out.push_str(&format!("[{text}]({href})"));
                    }
                }
                "strong" | "b" => wrap_inline(node, out, localize, "**"),
                "em" | "i" => wrap_inline(node, out, localize, "*"),
                "del" | "s" => wrap_inline(node, out, localize, "~~"),
                _ => {
                    for child in node.children() {
                        render(child, out, localize);
                    }
                }
            }
        }
        _ => {
            for child in node.children() {
                render(child, out, localize);
            }
        }
    }
}

fn push_media(out: &mut String, alt: &str, src: &str, localize: &mut dyn FnMut(&str) -> String) {
    let dest = localize(src);
    let alt = alt.replace(['[', ']'], "");
    let alt = if alt.is_empty() && is_video_src(&dest) {
        "视频".to_string()
    } else {
        alt
    };
    out.push_str(&format!("![{alt}]({dest})"));
}

fn push_code(node: ego_tree::NodeRef<'_, Node>, out: &mut String) {
    let mut lang = String::new();
    let mut code = String::new();
    for child in node.children() {
        if let Node::Element(element) = child.value() {
            if element.name() == "code" {
                if let Some(class) = element.attr("class") {
                    lang = code_lang(class);
                }
            }
        }
        collect_raw(child, &mut code);
    }
    let code = code.trim_matches('\n').replace('\u{a0}', " ");
    let fence = if code.contains("```") { "````" } else { "```" };
    out.push_str(&format!("\n\n{fence}{lang}\n{code}\n{fence}\n\n"));
}

fn collect_raw(node: ego_tree::NodeRef<'_, Node>, out: &mut String) {
    match node.value() {
        Node::Text(text) => {
            let value = text.text.as_ref();
            out.push_str(value);
        }
        _ => {
            for child in node.children() {
                collect_raw(child, out);
            }
        }
    }
}

fn push_list(
    node: ego_tree::NodeRef<'_, Node>,
    ordered: bool,
    depth: usize,
    out: &mut String,
    localize: &mut dyn FnMut(&str) -> String,
) {
    out.push('\n');
    let mut index = 1;
    for child in node.children() {
        let Some(element) = child.value().as_element() else {
            continue;
        };
        if element.name() != "li" {
            continue;
        }
        let mut item = String::new();
        for grand in child.children() {
            render(grand, &mut item, localize);
        }
        let item = tidy(item).replace('\n', "\n  ");
        let marker = if ordered {
            format!("{index}.")
        } else {
            "-".to_string()
        };
        index += 1;
        out.push_str(&"  ".repeat(depth));
        out.push_str(&marker);
        out.push(' ');
        out.push_str(&item);
        out.push('\n');
    }
    out.push('\n');
}

fn wrap_inline(
    node: ego_tree::NodeRef<'_, Node>,
    out: &mut String,
    localize: &mut dyn FnMut(&str) -> String,
    marker: &str,
) {
    let mut text = String::new();
    for child in node.children() {
        render(child, &mut text, localize);
    }
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    out.push_str(marker);
    out.push_str(text);
    out.push_str(marker);
}

fn code_lang(class: &str) -> String {
    for part in class.split_whitespace() {
        if let Some(lang) = part
            .strip_prefix("language-")
            .or_else(|| part.strip_prefix("lang-"))
        {
            let lang: String = lang
                .chars()
                .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '+' || *ch == '-')
                .collect();
            if !lang.is_empty() {
                return lang;
            }
        }
    }
    String::new()
}

fn collapse_inline(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn tidy(input: String) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in input.lines() {
        if line.trim().is_empty() {
            blank += 1;
            if blank == 1 && !out.is_empty() {
                out.push('\n');
            }
            continue;
        }
        blank = 0;
        out.push_str(line);
        out.push('\n');
    }
    out.trim().to_string()
}

fn plain_text(node: ElementRef<'_>) -> String {
    node.text()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn site_title_of(agent: &ureq::Agent, site: &str, archives: &str) -> String {
    let from_home = get_text(agent, &format!("{site}/"))
        .or_else(|_| get_text(agent, &format!("{site}/index.html")))
        .map(|html| clean_site_title(&page_title(&html)))
        .unwrap_or_default();
    if from_home.is_empty() {
        clean_site_title(&page_title(archives))
    } else {
        from_home
    }
}

fn clean_site_title(title: &str) -> String {
    let title = title.trim();
    title
        .strip_prefix("Archives - ")
        .or_else(|| title.strip_prefix("Archive - "))
        .unwrap_or(title)
        .trim()
        .to_string()
}

fn page_title(html: &str) -> String {
    let document = Html::parse_document(html);
    let title_sel = sel("title");
    document
        .select(&title_sel)
        .next()
        .map(plain_text)
        .unwrap_or_default()
}

fn post_ids(html: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    let document = Html::parse_document(html);
    let link_sel = sel("a");
    for node in document.select(&link_sel) {
        let Some(href) = node.value().attr("href") else {
            continue;
        };
        let href = href.split(['?', '#']).next().unwrap_or(href);
        let name = href.rsplit('/').next().unwrap_or(href);
        let Some(id) = name.strip_suffix(".html") else {
            continue;
        };
        if !id.is_empty()
            && id.chars().all(|ch| ch.is_ascii_digit())
            && seen.insert(name.to_string())
        {
            ids.push(name.to_string());
        }
    }
    ids
}

fn front_matter(
    title: &str,
    date: &str,
    category: &str,
    tags: &[String],
    source: &str,
) -> Result<String> {
    let mut map = serde_yaml::Mapping::new();
    map.insert(Value::String("title".into()), Value::String(title.into()));
    map.insert(Value::String("date".into()), Value::String(date.into()));
    if !category.trim().is_empty() {
        map.insert(
            Value::String("category".into()),
            Value::String(category.trim().into()),
        );
    }
    if !tags.is_empty() {
        map.insert(
            Value::String("tags".into()),
            Value::Sequence(tags.iter().cloned().map(Value::String).collect()),
        );
    }
    map.insert(Value::String("draft".into()), Value::Bool(false));
    map.insert(Value::String("source".into()), Value::String(source.into()));
    let mut yaml = serde_yaml::to_string(&map).context("无法写出文章前言")?;
    if let Some(rest) = yaml.strip_prefix("---\n") {
        yaml = rest.to_string();
    }
    if !yaml.ends_with('\n') {
        yaml.push('\n');
    }
    Ok(yaml)
}

fn existing_sources(posts: &Path) -> Result<HashSet<String>> {
    let mut files = Vec::new();
    collect_markdown(posts, &mut files)?;
    let mut found = HashSet::new();
    for path in files {
        let text =
            fs::read_to_string(&path).with_context(|| format!("无法读取 {}", path.display()))?;
        let (metadata, _) =
            split_markdown(&text).with_context(|| format!("解析 {}", path.display()))?;
        if let Some(source) = metadata.get("source").and_then(Value::as_str) {
            found.insert(source.trim().to_owned());
        }
    }
    Ok(found)
}

// Complete the write before the destination appears, then claim names atomically.
// Another importer or editor can create the same name while a download is running.
fn write_unique(
    dir: &Path,
    stem: &str,
    extension: &str,
    source: Option<&str>,
    bytes: &[u8],
) -> Result<String> {
    let mut pending = tempfile::NamedTempFile::new_in(dir)?;
    pending.write_all(bytes)?;
    let mut filename = format!("{stem}{extension}");
    let mut index = 1;
    loop {
        match pending.persist_noclobber(dir.join(&filename)) {
            Ok(_) => return Ok(filename),
            Err(err) if err.error.kind() == ErrorKind::AlreadyExists => {
                pending = err.file;
                filename = match source {
                    Some(id) if index == 1 => format!("{stem}-{id}{extension}"),
                    Some(id) => format!("{stem}-{id}-{index}{extension}"),
                    None => format!("{stem}-{}{extension}", index + 1),
                };
                index += 1;
            }
            Err(err) => return Err(err.into()),
        }
    }
}

fn align_config(root: &Path, site: &str, title: &str) -> Result<()> {
    let path = root.join("blogshow.toml");
    let source = fs::read_to_string(&path).context("找不到 blogshow.toml")?;
    let mut doc = source
        .parse::<toml_edit::DocumentMut>()
        .context("无法解析配置")?;
    if !doc.contains_key("site") {
        doc["site"] = toml_edit::table();
    }
    let section = doc["site"].as_table_like_mut().context("无效的站点配置")?;
    let current_title = section
        .get("title")
        .and_then(toml_edit::Item::as_str)
        .unwrap_or("")
        .trim();
    if (current_title.is_empty() || current_title == "我的博客") && !title.trim().is_empty() {
        section.insert("title", toml_edit::value(title.trim()));
    }
    let current_url = section
        .get("url")
        .and_then(toml_edit::Item::as_str)
        .unwrap_or("")
        .trim();
    if current_url.is_empty() || current_url.contains("yourname.github.io") {
        section.insert("url", toml_edit::value(site));
    }
    let updated = doc.to_string();
    if updated != source {
        let mut temp = tempfile::NamedTempFile::new_in(root)?;
        temp.as_file()
            .set_permissions(fs::metadata(&path)?.permissions())?;
        temp.write_all(updated.as_bytes())?;
        temp.persist(path)?;
    }
    Ok(())
}

fn remove_scaffold_sample(posts: &Path) {
    let Ok(entries) = fs::read_dir(posts) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(date) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix("-hello.md"))
        else {
            continue;
        };
        if path.is_symlink() || parse_date(date).is_none() {
            continue;
        }
        if fs::read_to_string(&path).is_ok_and(|text| text == crate::scaffold::sample_post(date)) {
            let _ = fs::remove_file(path);
        }
    }
}

fn normalize_site(url: &str) -> Result<String> {
    let url = url.trim().trim_end_matches('/');
    let url = url
        .strip_suffix("/index.html")
        .unwrap_or(url)
        .trim_end_matches('/');
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("站点地址需要以 https:// 开头");
    }
    let host = url.split("://").nth(1).unwrap_or("");
    if host.is_empty() || host.starts_with('/') {
        bail!("站点地址不完整");
    }
    Ok(url.to_string())
}

fn absolute_url(site: &str, src: &str) -> String {
    if src.starts_with("https://") || src.starts_with("http://") {
        src.to_string()
    } else if let Some(rest) = src.strip_prefix("//") {
        format!("https://{rest}")
    } else if let Some(rest) = src.strip_prefix('/') {
        format!("{site}/{rest}")
    } else {
        format!("{site}/{}", src.trim_start_matches("./"))
    }
}

fn src_is_relative(src: &str) -> bool {
    !src.starts_with("http://") && !src.starts_with("https://") && !src.starts_with("//")
}

fn belongs_to_site(site: &str, absolute: &str) -> bool {
    absolute.starts_with(&format!("{site}/")) || absolute == site
}

fn file_stem(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or("file");
    match name.rfind('.') {
        Some(index) if index > 0 => name[..index].to_string(),
        _ => {
            if name.is_empty() {
                "file".to_string()
            } else {
                name.to_string()
            }
        }
    }
}

fn extension_of_url(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or("");
    match name.rfind('.') {
        Some(index) => name[index + 1..].to_ascii_lowercase(),
        None => String::new(),
    }
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(64)]).to_ascii_lowercase();
    head.contains("<!doctype html") || head.contains("<html")
}

fn date_from_id(id: &str) -> Option<NaiveDate> {
    let digits = id.trim_end_matches(".html");
    if digits.len() < 10 {
        return None;
    }
    let secs: i64 = digits[..10].parse().ok()?;
    DateTime::from_timestamp(secs, 0).map(|time| time.date_naive())
}

fn get_text(agent: &ureq::Agent, url: &str) -> Result<String> {
    let response = agent
        .get(url)
        .set("User-Agent", "blogshow")
        .call()
        .with_context(|| format!("无法打开 {url}"))?;
    response
        .into_string()
        .with_context(|| format!("无法读取 {url}"))
}

fn get_bytes(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>> {
    let response = agent
        .get(url)
        .set("User-Agent", "blogshow")
        .call()
        .with_context(|| format!("无法下载 {url}"))?;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(30 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 30 * 1024 * 1024 {
        bail!("媒体文件过大，保留原地址");
    }
    Ok(bytes)
}

fn sel(query: &str) -> Selector {
    Selector::parse(query).expect("选择器")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scaffold::init_site;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn leaves_edited_samples_and_existing_imports_alone() {
        let root = tempfile::tempdir().unwrap();
        let posts = root.path().join("posts");
        fs::create_dir(&posts).unwrap();
        let edited = posts.join("2026-01-01-hello.md");
        fs::write(
            &edited,
            crate::scaffold::sample_post("2026-01-01") + "我的修改",
        )
        .unwrap();
        remove_scaffold_sample(&posts);
        assert!(edited.exists());
        fs::write(posts.join("test.md"), "first").unwrap();
        fs::write(posts.join("test-1.md"), "second").unwrap();
        assert_eq!(
            write_unique(&posts, "test", ".md", Some("1"), b"third").unwrap(),
            "test-1-2.md"
        );
        assert_eq!(fs::read(posts.join("test.md")).unwrap(), b"first");
        assert_eq!(fs::read(posts.join("test-1.md")).unwrap(), b"second");
    }

    fn local_site() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            // One import and one repeat visit to this single-post fixture.
            for stream in listener.incoming().take(6) {
                let mut stream = stream.unwrap();
                let mut buf = [0; 1024];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let path = head.split_whitespace().nth(1).unwrap_or("/");
                let body = match path {
                    "/" | "/index.html" => {
                        "<html><head><title>首页名字</title></head></html>".to_string()
                    }
                    "/archives.html" => ARCHIVES.to_string(),
                    "/100.html" => ARTICLE.to_string(),
                    "/media/100/a.jpg" => "jpeg-bytes".to_string(),
                    _ => {
                        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        continue;
                    }
                };
                let mime = if path.ends_with(".jpg") {
                    "image/jpeg"
                } else {
                    "text/html; charset=utf-8"
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });

        format!("http://127.0.0.1:{port}")
    }

    #[test]
    fn imports_article_image_and_skips_second_time() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        init_site(root).unwrap();
        let site = local_site();
        let report = import_published(root, &site).unwrap();
        assert_eq!(report.imported, 1);
        assert_eq!(report.images, 1);
        let posts: Vec<_> = fs::read_dir(root.join("posts"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(posts.len(), 1);
        let markdown = fs::read_to_string(&posts[0]).unwrap();
        assert!(markdown.contains("显示器灯"));
        assert!(markdown.contains("category: 生活"));
        assert!(markdown.contains("diy"));
        assert!(markdown.contains("source: \"100.html\"") || markdown.contains("source: 100.html"));
        assert!(markdown.contains("```go"));
        assert!(markdown.contains("func main()"));
        assert!(markdown.contains("../media/100/a.jpg"));
        assert!(markdown.contains("- 第一"));
        assert_eq!(
            fs::read(root.join("media/100/a.jpg")).unwrap(),
            b"jpeg-bytes"
        );
        let config = fs::read_to_string(root.join("blogshow.toml")).unwrap();
        assert!(config.contains("首页名字"));
        assert!(config.contains(&site));

        let again = import_published(root, &site).unwrap();
        assert_eq!(again.imported, 0);
        assert_eq!(again.skipped, 1);
    }

    #[test]
    fn custom_directories_and_yaml_source_survive_collisions_and_moves() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("blogshow.toml"),
            "[build]\nposts_dir = 'content/notes'\nmedia_dir = 'assets/原 图'\n",
        )?;
        let posts = root.join("content/notes");
        let media = root.join("assets/原 图/100");
        fs::create_dir_all(posts.join("archive"))?;
        fs::create_dir_all(&media)?;
        let article = posts.join("2022-12-20-显示器灯.md");
        let original = "---\nextra:\n  source: 100.html\n---\n\n```yaml\nsource: 100.html\n```";
        fs::write(&article, original)?;
        fs::write(media.join("a.jpg"), "original")?;
        let site = local_site();
        let first = import_published(root, &site)?;
        assert_eq!((first.imported, first.images), (1, 1));
        assert!(!root.join("posts").exists());
        assert!(!root.join("media").exists());
        assert_eq!(fs::read_to_string(article)?, original);
        assert_eq!(fs::read_to_string(media.join("a.jpg"))?, "original");
        assert_eq!(fs::read(media.join("a-2.jpg"))?, b"jpeg-bytes");
        let imported = posts.join("2022-12-20-显示器灯-100.md");
        let text = fs::read_to_string(&imported)?;
        assert!(decode_percent(&text).contains("../../assets/原 图/100/a-2.jpg"));
        let report = crate::build_site(root, false)?;
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert!(report.output.join("assets/原 图/100/a-2.jpg").is_file());
        fs::rename(imported, posts.join("archive/renamed.markdown"))?;
        let again = import_published(root, &site)?;
        assert_eq!((again.imported, again.skipped), (0, 1));
        Ok(())
    }

    #[test]
    fn import_rejects_escaping_or_linked_directories() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let config = root.join("blogshow.toml");
        for setting in [
            "posts_dir = '../outside'",
            "media_dir = '../outside'",
            "media_dir = '.git'",
        ] {
            fs::write(&config, format!("[build]\n{setting}"))?;
            assert!(ImportPaths::new(root).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.parent().unwrap(), root.join("linked"))?;
            fs::write(&config, "[build]\nmedia_dir = 'linked/media'")?;
            assert!(ImportPaths::new(root).is_err());
        }
        Ok(())
    }

    const ARCHIVES: &str = r#"
        <html><head><title>示例博客</title></head><body>
        <a href="100.html"><h2 class="title">显示器灯</h2></a>
        <a href="life.html">生活</a>
        </body></html>
    "#;

    const ARTICLE: &str = r#"
        <html><body>
          <h1 class="title">显示器灯</h1>
          <span class="date">2022/12/20</span>
          <span class="posted-in"><a href="life.html">生活</a></span>
          <a class="tag is-link" href="tag_diy.html">#diy</a>
          <article class="markdown-body single-content">
            <p>双12入手<br/>第二行</p>
            <p><img src="media/100/a.jpg" alt="灯"></p>
            <pre><code class="language-go">func main() {}</code></pre>
            <ul><li>第一</li><li>第二</li></ul>
          </article>
        </body></html>
    "#;
}
