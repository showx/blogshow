// Publish checks inspect the generated site. Resolving links against source
// folders would miss rewritten media, project subpaths and excluded drafts.
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use scraper::{Html, Selector};
use serde_json::{json, Value};
use url::Url;

use super::{relative, require_root, App};
use crate::build::{build_into, guard_page_slugs};
use crate::config::load_config;
use crate::content::{load_documents, DocKind, Document};
use crate::util::{decode_percent, encode_segment, escape_html};

pub(super) fn check(app: &App) -> Result<Value> {
    let root = require_root(app)?;
    let config = load_config(&root)?;
    let temp = tempfile::Builder::new()
        .prefix("blogshow-check-")
        .tempdir()?;
    let output = temp.path();
    let report = build_into(&root, false, &config, output)?;

    let mut files = HashSet::new();
    let bytes = inventory(output, output, &mut files)?;
    let base = Url::parse(&format!("{}{}", config.origin, config.base_url))
        .context("站点地址不正确，请检查站点设置")?;
    let mut audit = Audit {
        root: &root,
        output,
        prefix: decode_percent(base.path()),
        base,
        files,
        warnings: report.warnings.into_iter().collect(),
        issues: vec![],
    };

    // Reuse the builder's slug and collision rules. Read sources only after the
    // build has released the rendered documents, so large blogs don't keep both.
    let posts = load_documents(&root, &config, DocKind::Post)?;
    let mut pages = load_documents(&root, &config, DocKind::Page)?;
    let drafts = posts.iter().chain(&pages).filter(|doc| doc.draft).count();
    pages.retain(|doc| !doc.draft);
    pages.sort_by(|left, right| left.title.cmp(&right.title));
    guard_page_slugs(&mut pages, &mut Vec::new());
    let published = posts.iter().chain(&pages).filter(|doc| !doc.draft);
    for doc in published.clone() {
        audit.inspect(doc)?;
    }
    for warning in &audit.warnings {
        let (doc, term) = warning_source(warning, published.clone());
        audit.issues.push(issue(&root, doc, warning, term));
    }
    Ok(json!({
        "ok": true, "posts": report.posts, "pages": report.pages, "drafts": drafts,
        "files": audit.files.len(), "bytes": bytes, "issues": audit.issues,
    }))
}

fn inventory(output: &Path, dir: &Path, files: &mut HashSet<String>) -> Result<u64> {
    let mut bytes = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.is_dir() {
            bytes += inventory(output, &entry.path(), files)?;
        } else if meta.is_file() {
            files.insert(relative(output, &entry.path()));
            bytes += meta.len();
        }
    }
    Ok(bytes)
}

struct Audit<'a> {
    root: &'a Path,
    output: &'a Path,
    base: Url,
    prefix: String,
    files: HashSet<String>,
    warnings: BTreeSet<String>,
    issues: Vec<Value>,
}

impl Audit<'_> {
    fn inspect(&mut self, doc: &Document) -> Result<()> {
        static BODY: LazyLock<Selector> = LazyLock::new(|| Selector::parse(".post-body").unwrap());
        static LINKS: LazyLock<Selector> =
            LazyLock::new(|| Selector::parse("a[href], img, video, audio, source, track").unwrap());
        let folder = if doc.kind == DocKind::Post {
            "posts/"
        } else {
            ""
        };
        let file = self.output.join(folder).join(&doc.slug).join("index.html");
        let page = self
            .base
            .join(&format!("{folder}{}/", encode_segment(&doc.slug)))?;
        let html = Html::parse_document(&fs::read_to_string(file)?);
        let body = html
            .select(&BODY)
            .next()
            .unwrap_or_else(|| html.root_element());
        let mut seen = HashSet::new();
        let mut inspect = |raw: &str, label: &str| {
            let raw = raw.trim();
            if raw.is_empty() || raw.starts_with(['#', '?']) {
                return;
            }
            let Ok(target) = page.join(raw) else { return };
            // A different site or another Pages project on the same host is
            // outside this build. Never request the URL or open it as a path.
            if target.origin() != self.base.origin() {
                return;
            }
            let path = decode_percent(target.path());
            let Some(local) = path.strip_prefix(&self.prefix) else {
                return;
            };
            if !self.warnings.is_empty() && label != "站内链接" {
                // The renderer may also report this missing source. Prefer
                // the actionable check against the final deployed location.
                self.warnings
                    .remove(&format!("找不到媒体文件 {raw}（{}）", doc.slug));
                self.warnings.remove(&format!(
                    "找不到媒体文件 {}（{}）",
                    escape_html(raw),
                    doc.slug
                ));
            }
            if !seen.insert(local.to_owned())
                || self.files.contains(local)
                || self
                    .files
                    .contains(&format!("{}/index.html", local.trim_end_matches('/')))
                || (local.is_empty() && self.files.contains("index.html"))
            {
                return;
            }
            let term = search_term(doc, raw);
            let message = format!("{label}找不到对应文件：{raw}");
            self.issues
                .push(issue(self.root, Some(doc), &message, term));
        };
        for element in body.select(&LINKS) {
            let label = match element.value().name() {
                "img" => "图片",
                "video" => "视频",
                "audio" => "音频",
                _ => "媒体",
            };
            for (attr, kind) in [("href", "站内链接"), ("src", label), ("poster", "视频封面")]
            {
                if let Some(raw) = element.attr(attr) {
                    inspect(raw, kind);
                }
            }
            if let Some(set) = element.attr("srcset").filter(|set| !set.contains("data:")) {
                for item in set.split(',') {
                    if let Some(raw) = item.split_whitespace().next() {
                        inspect(raw, label);
                    }
                }
            }
        }
        Ok(())
    }
}

fn search_term(doc: &Document, raw: &str) -> String {
    if doc.body.contains(raw) {
        return raw.to_owned();
    }
    let decoded = decode_percent(raw);
    if doc.body.contains(&decoded) {
        return decoded;
    }
    let name = decoded
        .split(['#', '?'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    if doc.body.contains(name) {
        name.to_owned()
    } else {
        String::new()
    }
}

fn warning_source<'a>(
    warning: &str,
    mut docs: impl Iterator<Item = &'a Document>,
) -> (Option<&'a Document>, String) {
    if let Some((raw, slug)) = warning
        .strip_prefix("找不到媒体文件 ")
        .and_then(|rest| rest.strip_suffix('）'))
        .and_then(|rest| rest.rsplit_once('（'))
    {
        if let Some(doc) = docs.find(|doc| {
            doc.slug == slug && (doc.cover_raw == raw || !search_term(doc, raw).is_empty())
        }) {
            return (Some(doc), search_term(doc, raw));
        }
    } else if let Some((title, _)) = warning
        .strip_prefix("页面《")
        .and_then(|rest| rest.split_once("》的地址"))
    {
        return (
            docs.find(|doc| doc.kind == DocKind::Page && doc.title == title),
            String::new(),
        );
    } else if let Some((path, _)) = warning.split_once(" 超过 100MB") {
        if let Some(name) = Path::new(path).file_name().and_then(|s| s.to_str()) {
            if let Some(doc) = docs.find(|doc| doc.body.contains(name)) {
                return (Some(doc), name.to_owned());
            }
        }
    }
    (None, String::new())
}

fn issue(root: &Path, doc: Option<&Document>, message: &str, term: String) -> Value {
    json!({
        "path":doc.map(|doc| relative(root, &doc.source_path)).unwrap_or_default(),
        "title":doc.map(|doc| doc.title.as_str()).unwrap_or_default(),
        "message":message, "term":term,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::tests::test_blog;

    #[test]
    fn checks_the_published_tree_without_touching_public_or_counting_drafts() -> Result<()> {
        let (dir, app) = test_blog()?;
        let root = dir.path();
        fs::create_dir(root.join("public"))?;
        fs::write(root.join("public/untouched"), "keep")?;
        let first = check(&app)?;
        assert_eq!(first["ok"], true);
        assert_eq!(first["issues"], json!([]));
        assert!(first["files"].as_u64().unwrap() > 2);
        assert!(first["bytes"].as_u64().unwrap() > 0);
        for path in ["posts/hidden.md", "pages/hidden.md"] {
            fs::write(
                root.join(path),
                "---\ndraft: true\n---\n![缺图](missing.png)\n[缺页](./missing/)",
            )?;
        }
        let second = check(&app)?;
        assert_eq!(second["drafts"], 2);
        for key in ["posts", "pages", "files", "bytes", "issues"] {
            assert_eq!(first[key], second[key]);
        }
        assert_eq!(fs::read_to_string(root.join("public/untouched"))?, "keep");
        assert_eq!(fs::read_dir(root.join("public"))?.count(), 1);
        Ok(())
    }

    #[test]
    fn checks_local_targets_in_their_rendered_url_context() -> Result<()> {
        let (dir, app) = test_blog()?;
        let root = dir.path();
        fs::write(
            root.join("blogshow.toml"),
            "[site]\nurl = 'https://example.org/notes'",
        )?;
        fs::write(root.join("pages/海边.md"), "海边")?;
        fs::write(root.join("static/图 片.jpg"), "image")?;
        fs::write(
            root.join("posts/secret.md"),
            "---\ndraft: true\n---\n未公开",
        )?;
        fs::write(
            root.join("posts/海风.md"),
            r#"---
title: 海风
source: 1024.html
---
[中文](../../海边/?lang=zh#top)
[编码](/notes/%E6%B5%B7%E8%BE%B9/)
[旧链接](../../1024.html)
[上级](../../)
[下载](../../图%20片.jpg)
[外部](https://example.org/another-project/)
[外部](//not-our-site.invalid/notes/absent/)
[邮件](mailto:foo@example.org)
[页内](#section-1)
[草稿](../secret/)
[草稿重复](../secret/?query)
[失效](https://example.org/notes/没有/)
![缺图](../media/缺图.png)
![视频](../media/demo.mp4 "../media/poster.jpg")

<video src="missing.mp4"></video>
<source srcset="/notes/图%20片.jpg 1x, /notes/big.jpg 2x">

```
[示例](/notes/example/)
```
"#,
        )?;
        let result = check(&app)?;
        let issues = result["issues"].as_array().unwrap();
        assert_eq!(issues.len(), 6, "{issues:#?}");
        for term in [
            "../secret/",
            "https://example.org/notes/没有/",
            "../media/缺图.png",
            "../media/poster.jpg",
            "missing.mp4",
            "/notes/big.jpg",
        ] {
            assert!(
                issues.iter().any(|row| row["path"] == "posts/海风.md"
                    && row["title"] == "海风"
                    && row["term"] == term),
                "{term}: {issues:#?}"
            );
        }
        assert!(!root.join("public").exists());
        Ok(())
    }

    #[test]
    fn associates_build_warnings_and_adjusted_page_slugs_with_their_sources() -> Result<()> {
        let (dir, app) = test_blog()?;
        fs::write(
            dir.path().join("pages/tags.md"),
            "---\ntitle: 我的标签\n---\n[缺少链接](../missing/)",
        )?;
        fs::write(
            dir.path().join("posts/entry.md"),
            "---\ntitle: 封面\ncover: ../media/not-there.jpg\n---\n正文",
        )?;
        let result = check(&app)?;
        let issues = result["issues"].as_array().unwrap();
        assert_eq!(issues.len(), 3, "{issues:#?}");
        assert_eq!(
            issues
                .iter()
                .filter(|issue| issue["path"] == "pages/tags.md")
                .count(),
            2
        );
        assert!(issues
            .iter()
            .any(|issue| issue["path"] == "posts/entry.md" && issue["term"] == ""));
        Ok(())
    }
}
