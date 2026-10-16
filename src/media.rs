use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use regex::Regex;
use std::sync::LazyLock;

use crate::util::{is_remote_url, normalize_path};

const HUGE_FILE: u64 = 100 * 1024 * 1024;

static ATTR_DOUBLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(\b(?:src|poster)\s*=\s*")([^"]*)""#).unwrap());

static ATTR_SINGLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(\b(?:src|poster)\s*=\s*')([^']*)'"#).unwrap());

static IMG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)<img\b[^>]*\bsrc\s*=\s*"([^"]+)""#).unwrap());

static ROOT_DOUBLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(\b(?:src|poster|href)\s*=\s*")(/[^"]*)""#).unwrap());

static ROOT_SINGLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(\b(?:src|poster|href)\s*=\s*')(/[^']*)'"#).unwrap());

#[derive(Clone)]
pub struct CopiedFile {
    pub from: PathBuf,
    pub to_rel: PathBuf,
}

pub struct MediaSession<'a> {
    pub root: &'a Path,
    pub source_dir: &'a Path,
    pub slug: &'a str,
    pub base_url: &'a str,
    pub media_dir: &'a str,
    pub static_dir: &'a str,
    pub warnings: &'a mut Vec<String>,
    pub copies: &'a mut Vec<CopiedFile>,
}

impl MediaSession<'_> {
    pub fn rewrite_html(&mut self, html: &str) -> String {
        let mut output = String::with_capacity(html.len());
        let mut rest = html;
        while let Some(start) = rest.find("<pre") {
            let (before, after) = rest.split_at(start);
            output.push_str(&self.rewrite_fragment(before));
            if let Some(end) = after.find("</pre>") {
                let end = end + "</pre>".len();
                output.push_str(&after[..end]);
                rest = &after[end..];
            } else {
                output.push_str(after);
                return output;
            }
        }
        output.push_str(&self.rewrite_fragment(rest));
        output
    }

    fn rewrite_fragment(&mut self, html: &str) -> String {
        let html = replace_attr(&ATTR_DOUBLE, html, '"', |url| self.resolve(url));
        replace_attr(&ATTR_SINGLE, &html, '\'', |url| self.resolve(url))
    }

    pub fn resolve(&mut self, raw: &str) -> String {
        let raw = raw.trim();
        if is_remote_url(raw) {
            return raw.to_string();
        }
        let (path_part, suffix) = split_suffix(raw);
        let relative = path_part.trim_start_matches("./");
        match self.find_file(relative) {
            Some(found) => {
                let rel = self.destination(&found);
                let public = rel.to_string_lossy().replace('\\', "/");
                self.copies.push(CopiedFile {
                    from: found,
                    to_rel: rel,
                });
                format!("{}{public}{suffix}", self.base_url)
            }
            None => {
                self.warnings
                    .push(format!("找不到媒体文件 {raw}（{slug}）", slug = self.slug));
                raw.to_string()
            }
        }
    }

    fn find_file(&self, relative: &str) -> Option<PathBuf> {
        let relative = relative.trim();
        if relative.is_empty() {
            return None;
        }
        let candidates = if let Some(stripped) = relative.strip_prefix('/') {
            vec![self.root.join(stripped)]
        } else {
            vec![
                self.source_dir.join(relative),
                self.root.join(relative),
                self.root.join(self.media_dir).join(relative),
            ]
        };
        let root = normalize_path(self.root);
        for candidate in candidates {
            let normalized = normalize_path(&candidate);
            if normalized.starts_with(&root) && normalized.is_file() {
                return Some(normalized);
            }
        }
        None
    }

    fn destination(&self, absolute: &Path) -> PathBuf {
        let media_root = normalize_path(&self.root.join(self.media_dir));
        if let Ok(relative) = absolute.strip_prefix(&media_root) {
            return PathBuf::from(self.media_dir).join(relative);
        }
        let static_root = normalize_path(&self.root.join(self.static_dir));
        if let Ok(relative) = absolute.strip_prefix(&static_root) {
            return relative.to_path_buf();
        }
        let name = absolute
            .file_name()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("file"));
        PathBuf::from(self.media_dir)
            .join("posts")
            .join(self.slug)
            .join(name)
    }
}

pub fn absolutize_refs(html: &str, origin: &str) -> String {
    let html = replace_attr(&ROOT_DOUBLE, html, '"', |url| format!("{origin}{url}"));
    replace_attr(&ROOT_SINGLE, &html, '\'', |url| format!("{origin}{url}"))
}

fn replace_attr(
    pattern: &Regex,
    html: &str,
    quote: char,
    mut map: impl FnMut(&str) -> String,
) -> String {
    pattern
        .replace_all(html, |caps: &regex::Captures| {
            format!("{}{}{quote}", &caps[1], map(&caps[2]))
        })
        .into_owned()
}

pub fn first_image(html: &str) -> String {
    IMG_RE
        .captures(html)
        .map(|caps| caps[1].to_string())
        .unwrap_or_default()
}

pub fn copy_tree(from: &Path, to: &Path, warnings: &mut Vec<String>) -> Result<()> {
    if !from.exists() {
        return Ok(());
    }
    fs::create_dir_all(to).with_context(|| format!("无法创建 {}", to.display()))?;
    let mut entries = fs::read_dir(from)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let src = entry.path();
        let dest = to.join(entry.file_name());
        if src.is_dir() {
            copy_tree(&src, &dest, warnings)?;
        } else if src.is_file() {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&src, &dest).with_context(|| format!("无法复制 {}", src.display()))?;
            warn_if_huge(&src, warnings);
        }
    }
    Ok(())
}

pub fn copy_file(from: &Path, to: &Path, warnings: &mut Vec<String>) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(from, to).with_context(|| format!("无法复制 {}", from.display()))?;
    warn_if_huge(from, warnings);
    Ok(())
}

fn warn_if_huge(path: &Path, warnings: &mut Vec<String>) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() >= HUGE_FILE {
        warnings.push(format!(
            "{} 超过 100MB，GitHub 仓库无法直接保存这个文件",
            path.display()
        ));
    }
}

fn split_suffix(raw: &str) -> (&str, &str) {
    if let Some(index) = raw.find(['?', '#']) {
        (&raw[..index], &raw[index..])
    } else {
        (raw, "")
    }
}
