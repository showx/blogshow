// The library reuses the editor's allow-listed, sandboxed file server. The
// browser gets URLs only for media entries, never a general filesystem route.
use super::*;
use crate::markdown::render_for_media;
use crate::util::encode_segment;
use std::sync::LazyLock;
use std::time::SystemTime;

pub(super) fn collect(dir: &Path, items: &mut Vec<(SystemTime, PathBuf, u64)>) -> Result<()> {
    if !dir.try_exists()? {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Some(name) = entry.file_name().into_string().ok() else {
            continue;
        };
        if name.starts_with('.') || name.contains('\\') || name.chars().any(char::is_control) {
            continue;
        }
        let ty = entry.file_type()?;
        if ty.is_dir() {
            collect(&entry.path(), items)?;
        } else if ty.is_file() {
            // A literal # or ? can be part of an existing file's name.
            let encoded = encode_segment(&name);
            if is_image_src(&encoded) || is_video_src(&encoded) {
                let meta = entry.metadata()?;
                items.push((meta.modified()?, entry.path(), meta.len()));
            }
        }
    }
    Ok(())
}

pub(super) fn list(app: &App) -> Result<Value> {
    let root = require_root(app)?;
    let config = load_config(&root)?;
    crate::build::source_dirs(&root, &config)?;
    let dir = inside(&root, &config.media_dir)?;
    let mut files = Vec::new();
    collect(&dir, &mut files)?;
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut allowed = HashMap::new();
    let mut items = Vec::with_capacity(files.len());
    for (_, file, bytes) in files {
        let rel = relative(&root, &file);
        let encoded = rel
            .split('/')
            .map(encode_segment)
            .collect::<Vec<_>>()
            .join("/");
        items.push(json!({
            "name":file.file_name().unwrap().to_string_lossy(),
            "path":rel,
            "url":format!("/files/.library/{encoded}"),
            "kind":if is_video_src(&encoded) {"video"} else {"image"},
            "bytes":bytes,
            "markdown":upload::markdown(&rel),
            "cover":format!("/{encoded}")
        }));
        allowed.insert(format!(".library/{rel}"), file);
    }
    let mut registry = app.preview_files.lock().expect("preview files");
    if current_root(app).as_ref() != Some(&root) {
        bail!("文库已切换");
    }
    registry.retain(|key, _| !key.starts_with(".library/"));
    registry.extend(allowed);
    Ok(json!({"ok":true,"items":items}))
}

// Index source files from the renderer's copy plan, never from generated URLs.
// This also handles duplicate names, project prefixes and escaped file names.
pub(super) fn usage(app: &App, body: &[u8]) -> Result<Value> {
    let root = require_root(app)?;
    let config = load_config(&root)?;
    crate::build::source_dirs(&root, &config)?;
    let edits = json_body(body)?;
    let mut files = Vec::new();
    collect(&inside(&root, &config.media_dir)?, &mut files)?;
    let mut library = HashMap::new();
    for (_, file, _) in files {
        library.insert(file.canonicalize()?, relative(&root, &file));
    }
    let mut uses = HashMap::<&str, Vec<Value>>::new();
    let mut inspect = |doc: Option<&Document>| -> Result<()> {
        let path = doc
            .map(|d| relative(&root, &d.source_path))
            .unwrap_or_default();
        let mut title = doc.map_or("站点头像", |d| d.title.as_str());
        let mut draft = doc.is_some_and(|d| d.draft);
        let mut cover = doc.map_or(config.avatar.as_str(), |d| d.cover_raw.as_str());
        let mut content = doc.map_or("", |d| d.body.as_str());
        if doc.is_some() && edits["path"].as_str() == Some(path.as_str()) {
            title = edits["title"].as_str().unwrap_or(title).trim();
            if title.is_empty() {
                title = "无标题";
            }
            draft = edits["draft"].as_bool().unwrap_or(draft);
            cover = edits["cover"].as_str().unwrap_or(cover);
            content = edits["body"].as_str().unwrap_or(content);
        }
        let mut copies = Vec::new();
        let mut session = MediaSession {
            root: &root,
            source_dir: doc.map_or(root.as_path(), |d| d.source_dir.as_path()),
            slug: doc.map_or("avatar", |d| d.slug.as_str()),
            base_url: &config.base_url,
            preview_prefix: None,
            media_dir: &config.media_dir,
            static_dir: &config.static_dir,
            warnings: &mut Vec::new(),
            copies: &mut copies,
        };
        if !cover.is_empty() && !is_video_src(cover) {
            session.resolve(cover);
        }
        let cover_count = session.copies.len();
        if content.contains(['[', '<']) {
            // The scanner omits Markdown code. Raw HTML examples can also
            // contain literal src="..." text, even after HTML escaping.
            static EXAMPLES: LazyLock<regex::Regex> = LazyLock::new(|| {
                regex::Regex::new(r"(?is)<code\b[^>]*>.*?</code\s*>|<!--.*?-->").unwrap()
            });
            let html = render_for_media(content);
            session.rewrite_html(&EXAMPLES.replace_all(&html, ""));
        }
        let mut refs = HashMap::<&str, (bool, bool)>::new();
        for (i, file) in copies.into_iter().enumerate() {
            if let Some(key) = library.get(&file.from.canonicalize()?) {
                let (body, cover) = refs.entry(key).or_default();
                *body |= i >= cover_count;
                *cover |= doc.is_some() && i < cover_count;
            }
        }
        for (key, (body, cover)) in refs {
            uses.entry(key).or_default().push(json!({
                "title": title, "path": path, "draft": draft,
                "is_page": doc.is_some_and(|d| d.kind == DocKind::Page),
                "body": body, "cover": cover, "avatar": doc.is_none(),
            }));
        }
        Ok(())
    };
    if !config.avatar.is_empty() {
        inspect(None)?;
    }
    for kind in [DocKind::Post, DocKind::Page] {
        for doc in load_documents(&root, &config, kind)? {
            inspect(Some(&doc))?;
        }
    }
    if current_root(app).as_ref() != Some(&root) {
        bail!("文库已切换");
    }
    Ok(json!({"ok": true, "uses": uses}))
}

// A file could have been replaced by a symlink after it was indexed.
pub(super) fn available(app: &App, file: &Path) -> bool {
    let Some(root) = current_root(app) else {
        return false;
    };
    let Ok(rel) = file.strip_prefix(&root) else {
        return false;
    };
    let mut path = root;
    for component in rel {
        path.push(component);
        if path.is_symlink() {
            return false;
        }
    }
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::tests::test_blog;

    #[test]
    fn usage_groups_rendered_references_and_excludes_examples() -> Result<()> {
        let (temp, app) = test_blog()?;
        let root = temp.path();
        fs::write(
            root.join("blogshow.toml"),
            "[site]\nurl='https://example.org/notes'\navatar='/notes/files/img/avatar.png'\n\
             [build]\nmedia_dir='files/img'\nposts_dir='entries'\n",
        )?;
        let media = root.join("files/img");
        fs::create_dir_all(&media)?;
        for name in [
            "海 #1.jpg",
            "avatar.png",
            "clip.mp4",
            "poster.jpg",
            "page.jpg",
            "download.png",
            "code.jpg",
            "unused.png",
        ] {
            fs::write(media.join(name), b"asset")?;
        }
        fs::create_dir(root.join("entries"))?;
        fs::write(
            root.join("entries/trip.md"),
            r#"---
title: 旅行
draft: true
cover: /notes/files/img/%E6%B5%B7%20%231.jpg
---
![海边](<../files/img/海 %231.jpg>)
![重复](/files/img/%E6%B5%B7%20%231.jpg?v=1)
![视频](/notes/files/img/clip.mp4 "poster.jpg")

[下载](/notes/files/img/download.png#save)

`<img src="code.jpg">`

```html
<img src="code.jpg">
```

<!-- <img src="unused.png"> -->
![外部](https://example.invalid/files/img/unused.png)
"#,
        )?;
        fs::write(
            root.join("pages/about.md"),
            "---\ntitle: 关于\n---\n<video poster='page.jpg'><source src='clip.mp4'></video>",
        )?;
        let result = usage(&app, b"{}")?;
        let uses = &result["uses"];
        assert_eq!(uses.as_object().unwrap().len(), 6, "{uses:#?}");
        assert_eq!(
            uses["files/img/海 #1.jpg"],
            json!([{
                "path":"entries/trip.md","title":"旅行","draft":true,"is_page":false,
                "body":true,"cover":true,"avatar":false,
            }])
        );
        assert_eq!(
            uses["files/img/avatar.png"],
            json!([{
                "path":"","title":"站点头像","draft":false,"is_page":false,
                "avatar":true,"body":false,"cover":false,
            }])
        );
        for file in ["download.png", "clip.mp4", "poster.jpg"] {
            let usage = &uses[format!("files/img/{file}")][0];
            assert_eq!(usage["body"], true);
            assert_eq!(usage["cover"], false);
            assert_eq!(usage["path"], "entries/trip.md");
        }
        let page = &uses["files/img/clip.mp4"][1];
        assert_eq!(page["path"], "pages/about.md");
        assert_eq!(page["is_page"], true);
        assert_eq!(uses["files/img/page.jpg"][0], *page);
        assert!(!root.join("public").exists());
        Ok(())
    }

    #[test]
    fn usage_applies_unsaved_edits_only_to_the_requested_document() -> Result<()> {
        let (temp, app) = test_blog()?;
        let root = temp.path();
        for name in ["old.jpg", "new.jpg", "cover.jpg"] {
            fs::write(root.join("media").join(name), b"image")?;
        }
        let markdown = "---\ntitle: 原文\ncover: cover.jpg\n---\n![旧图](old.jpg)";
        fs::write(root.join("posts/current.md"), markdown)?;
        fs::write(root.join("pages/about.md"), markdown)?;
        let mut edits = json!({
            "path":"posts/current.md", "body":"![新图](new.jpg)",
            "draft":true, "title":"编辑中", "cover":"",
        });
        let result = usage(&app, &serde_json::to_vec(&edits)?)?;
        let uses = &result["uses"];
        for key in ["media/old.jpg", "media/cover.jpg"] {
            assert_eq!(uses[key].as_array().unwrap().len(), 1);
            assert_eq!(uses[key][0]["path"], "pages/about.md");
        }
        let new = &uses["media/new.jpg"][0];
        assert_eq!(new["title"], "编辑中");
        assert_eq!(new["draft"], true);
        assert_eq!(new["body"], true);
        assert_eq!(new["cover"], false);
        edits["body"] = json!("");
        edits["cover"] = json!("/media/new.jpg");
        let result = usage(&app, &serde_json::to_vec(&edits)?)?;
        let new = &result["uses"]["media/new.jpg"][0];
        assert_eq!(new["body"], false);
        assert_eq!(new["cover"], true);
        assert_eq!(fs::read_to_string(root.join("posts/current.md"))?, markdown);
        Ok(())
    }

    #[test]
    fn project_media_paths_resolve_in_preview_and_usage_without_affecting_links() -> Result<()> {
        let (dir, app) = test_blog()?;
        fs::write(
            dir.path().join("blogshow.toml"),
            "[site]\nurl = 'https://example.org/notes'",
        )?;
        let edit = json!({
            "path":"pages/about.md",
            "body":"![图](/notes/media/hello.svg?size=2)\n\n[相关文章](/notes/posts/a/)"
        });
        let body = serde_json::to_vec(&edit)?;
        let preview = preview_html(&app, &body)?;
        assert_eq!(preview["warnings"], json!([]));
        let html = text(&preview, "html");
        assert!(html.contains(r#"src="/files/media/hello.svg?size=2""#));
        assert!(html.contains(r#"href="/notes/posts/a/""#));
        let data = usage(&app, &body)?;
        assert!(data["uses"]["media/hello.svg"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["path"] == edit["path"] && r["body"] == true));
        Ok(())
    }

    #[test]
    fn nested_media_with_punctuation_round_trips_without_copying() -> Result<()> {
        let (temp, app) = test_blog()?;
        let root = temp.path();
        fs::write(
            root.join("blogshow.toml"),
            "[build]\nmedia_dir='images/archive'\n",
        )?;
        let dir = root.join("images/archive/旅行 #1");
        fs::create_dir_all(&dir)?;
        let path = dir.join("海边 [1]&100%.png");
        fs::write(&path, b"image")?;
        fs::write(dir.join(".hidden.jpg"), b"hidden")?;
        fs::write(dir.join("skip.jpg#bad.txt"), b"text")?;
        fs::write(dir.join("clip.MP4"), b"video")?;
        let result = list(&app)?;
        let items = result["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        let image = items.iter().find(|v| v["kind"] == "image").unwrap();
        let key = decode_percent(text(image, "url").strip_prefix("/files/").unwrap());
        assert_eq!(app.preview_files.lock().unwrap()[&key], path);
        let mut doc = doc_json(&app, "pages/about.md")?;
        doc["body"] = image["markdown"].clone();
        let preview = preview_html(&app, &serde_json::to_vec(&doc)?)?;
        assert_eq!(preview["warnings"], json!([]));
        assert!(preview["html"]
            .as_str()
            .unwrap()
            .contains(&format!("/files{}", text(image, "cover"))));
        assert!(available(&app, &path));
        #[cfg(unix)]
        {
            fs::remove_file(&path)?;
            std::os::unix::fs::symlink(root.join("blogshow.toml"), &path)?;
            assert!(!available(&app, &path));
            assert_eq!(list(&app)?["items"].as_array().unwrap().len(), 1);
        }
        Ok(())
    }
}
