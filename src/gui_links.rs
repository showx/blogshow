// Resolve Markdown links from the same sorted sources, slugs and project
// prefix as the builder. Opening a source in isolation misses slug collisions.
use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{json, Value};

use super::{relative, require_root, App};
use crate::build::{
    guard_page_slugs, mweb_redirect_name, page_public_href, post_href, source_dirs,
};
use crate::config::{load_config, Config};
use crate::content::{load_documents, DocKind};

#[derive(Serialize)]
struct Link {
    path: String,
    title: String,
    date: String,
    draft: bool,
    is_page: bool,
    href: String,
    preview_href: String,
    aliases: Vec<String>,
}

fn entries(root: &Path, config: &Config) -> Result<Vec<Link>> {
    source_dirs(root, config)?;
    let mut posts = load_documents(root, config, DocKind::Post)?;
    let mut pages = load_documents(root, config, DocKind::Page)?;
    posts.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.slug.cmp(&b.slug)));
    pages.sort_by(|a, b| a.title.cmp(&b.title));

    guard_page_slugs(&mut pages, &mut Vec::new());
    let mut occupied: HashSet<_> = pages
        .iter()
        .filter(|p| !p.draft)
        .map(|p| p.slug.clone())
        .collect();

    let mut links = Vec::with_capacity(posts.len() + pages.len());
    let static_dir = root.join(&config.static_dir);
    for doc in posts.into_iter().chain(pages) {
        let is_page = doc.kind == DocKind::Page;
        let preview_href = if is_page {
            page_public_href(config, &doc.slug)
        } else {
            post_href(config, &doc.slug)
        };
        let href = if doc.draft {
            String::new()
        } else {
            preview_href.clone()
        };
        let mut aliases = Vec::new();
        if !is_page {
            if let Some(name) = mweb_redirect_name(&doc) {
                // Existing pages, static files and the first redirect written
                // in chronological order take precedence over duplicates.
                let file = static_dir.join(name);
                if occupied.insert(name.to_owned()) && (file.is_symlink() || !file.try_exists()?) {
                    aliases.push(config.rooted(name));
                }
            }
        }
        links.push(Link {
            path: relative(root, &doc.source_path),
            title: doc.title,
            date: doc.date.to_string(),
            draft: doc.draft,
            is_page,
            href,
            preview_href,
            aliases,
        });
    }
    Ok(links)
}

pub(super) fn list(app: &App) -> Result<Value> {
    let root = require_root(app)?;
    let config = load_config(&root)?;
    Ok(json!({
        "ok":true, "origin":config.origin, "base":config.base_url,
        "items":entries(&root, &config)?,
    }))
}

pub(super) fn preview_href(app: &App, rel: &str) -> Result<String> {
    let root = require_root(app)?;
    entries(&root, &load_config(&root)?)?
        .into_iter()
        .find(|entry| entry.path == rel)
        .map(|entry| entry.preview_href)
        .context("文库中找不到这篇文稿，请刷新文库后重试")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::gui::{preflight, tests::test_blog};
    use crate::util::encode_segment;

    fn item<'a>(index: &'a Value, path: &str) -> &'a Value {
        index["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"] == path)
            .unwrap()
    }

    #[test]
    fn links_match_published_and_preview_routes_under_a_project_prefix() -> Result<()> {
        let (dir, app) = test_blog()?;
        let root = dir.path();
        fs::write(
            root.join("blogshow.toml"),
            "[site]\nurl = 'https://example.org/notes/'\n[build]\nposts_dir = 'content/blog'",
        )?;
        fs::create_dir_all(root.join("content/blog"))?;
        fs::write(
            root.join("content/blog/a.md"),
            "---\nslug: 海风\ndraft: true\n---\n草稿",
        )?;
        fs::write(
            root.join("content/blog/b.markdown"),
            "---\nslug: 海风\ntitle: 海边散步\ndate: 2026-02-03\n---\n正文",
        )?;
        fs::write(
            root.join("pages/tags.md"),
            "---\ntitle: A\ndraft: true\n---\n未公开",
        )?;
        fs::write(root.join("pages/tags-page.md"), "# B\n\n公开页面")?;

        let index = list(&app)?;
        assert_eq!(index["origin"], "https://example.org");
        assert_eq!(index["base"], "/notes/");
        let post = item(&index, "content/blog/b.markdown");
        assert_eq!(post["title"], "海边散步");
        assert_eq!(post["date"], "2026-02-03");
        assert_eq!(post["is_page"], false);
        let url = format!("/notes/posts/{}-2/", encode_segment("海风"));
        assert_eq!(post["href"], url);
        assert_eq!(preview_href(&app, "content/blog/b.markdown")?, url);
        assert_eq!(item(&index, "content/blog/a.md")["href"], "");
        assert!(preview_href(&app, "../blogshow.toml").is_err());

        let page = item(&index, "pages/tags-page.md");
        assert_eq!(page["is_page"], true);
        assert_eq!(page["href"], "/notes/tags-page/");
        assert_eq!(page["preview_href"], page["href"]);
        assert_eq!(preview_href(&app, "pages/tags.md")?, "/notes/tags-page-2/");
        assert_eq!(item(&index, "pages/tags.md")["href"], "");

        // Both destinations must work when the resulting Markdown is published.
        fs::write(
            root.join("pages/about.md"),
            format!("[文章]({url})\n[页面]({})", page["href"].as_str().unwrap()),
        )?;
        assert_eq!(preflight::check(&app)?["issues"], json!([]));
        let temp = tempfile::tempdir()?;
        crate::build::build_into(root, true, &load_config(root)?, temp.path())?;
        let file = temp.path().join("tags-page/index.html");
        assert!(fs::read_to_string(file)?.contains("公开页面"));
        let draft = temp.path().join("tags-page-2/index.html");
        assert!(fs::read_to_string(draft)?.contains("未公开"));
        Ok(())
    }

    #[test]
    fn old_mweb_aliases_respect_redirect_precedence_and_validation() -> Result<()> {
        let (dir, app) = test_blog()?;
        let root = dir.path();
        fs::write(root.join("static/2.html"), "独立文件")?;
        fs::write(root.join("pages/3.html.md"), "独立页面")?;
        for (name, source, date) in [
            ("old", "1.html", "2025-01-01"),
            ("new", "1.html", "2026-01-01"),
            ("file", "2.html", "2026-01-01"),
            ("page", "3.html", "2026-01-01"),
            ("invalid", "../4.html", "2026-01-01"),
            ("draft", "5.html", "2026-01-01"),
        ] {
            fs::write(
                root.join(format!("posts/{name}.md")),
                format!(
                    "---\nsource: {source}\ndate: {date}\ndraft: {}\n---\n正文",
                    name == "draft"
                ),
            )?;
        }
        let index = list(&app)?;
        assert_eq!(item(&index, "posts/new.md")["aliases"], json!(["/1.html"]));
        for name in ["old", "file", "page", "invalid", "draft"] {
            let post = item(&index, &format!("posts/{name}.md"));
            assert_eq!(post["aliases"], json!([]));
        }
        Ok(())
    }
}
