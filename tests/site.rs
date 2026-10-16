use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use blogshow::{build_site, init_site};

fn temp_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("blogshow-test-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn init_builds_image_and_video() {
    let root = temp_dir();
    init_site(&root).unwrap();
    let report = build_site(&root, false).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let index = fs::read_to_string(root.join("public/index.html")).unwrap();
    assert!(index.contains("你好，博客"));
    assert!(index.contains("hello.svg"));
    let post = fs::read_dir(root.join("public/posts"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("index.html");
    let html = fs::read_to_string(post).unwrap();
    assert!(html.contains("<video"));
    assert!(html.contains("controls"));
    assert!(html.contains("hello.svg"));
    assert!(html.contains("println"));
    assert!(root.join("public/media/demo.mp4").is_file());
    assert!(root.join("public/media/hello.svg").is_file());
    assert!(root.join("public/atom.xml").is_file());
    assert!(root.join("public/.nojekyll").is_file());
    assert!(root.join("public/about/index.html").is_file());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn project_base_pagination_and_drafts() {
    let root = temp_dir();
    fs::write(
        root.join("blogshow.toml"),
        r#"
[site]
title = "示例"
url = "https://example.github.io/notes"
author = "show"

[build]
per_page = 1
"#,
    )
    .unwrap();
    fs::create_dir_all(root.join("posts")).unwrap();
    fs::create_dir_all(root.join("media")).unwrap();
    fs::write(root.join("media/clip.mp4"), b"not-a-real-video").unwrap();
    fs::write(
        root.join("posts/2026-02-01-new.md"),
        r#"---
title: 新文章
date: 2026-02-01
category: 服务端
tags: [rust]
---

![片子](../media/clip.mp4)
"#,
    )
    .unwrap();
    fs::write(
        root.join("posts/2026-01-01-old.md"),
        r#"---
title: 旧文章
date: 2026-01-01
category: 服务端
---

只有文字。
"#,
    )
    .unwrap();
    fs::write(
        root.join("posts/draft.md"),
        "---\ntitle: 草稿\ndraft: true\n---\n不要出现\n",
    )
    .unwrap();
    fs::write(
        root.join("posts/missing-media.md"),
        "---\ntitle: 缺图\ndate: 2026-03-01\n---\n![没有](../media/missing.png)\n",
    )
    .unwrap();

    let report = build_site(&root, false).unwrap();
    assert!(
        report
            .warnings
            .iter()
            .any(|warning| warning.contains("missing.png")),
        "{:?}",
        report.warnings
    );
    let index = fs::read_to_string(root.join("public/index.html")).unwrap();
    assert!(index.contains("缺图"));
    assert!(!index.contains("新文章"));
    assert!(!index.contains("草稿"));
    assert!(index.contains("example.github.io"));
    assert!(index.contains("notes"));
    let page_two = fs::read_to_string(root.join("public/page/2/index.html")).unwrap();
    assert!(page_two.contains("新文章"));
    let post = fs::read_to_string(root.join("public/posts/new/index.html")).unwrap();
    assert!(post.contains("<video"));
    assert!(post.contains("%E6%9C%8D%E5%8A%A1%E7%AB%AF"));
    assert!(root.join("public/media/clip.mp4").is_file());
    assert!(root.join("public/categories/服务端/index.html").is_file());
    let feed = fs::read_to_string(root.join("public/atom.xml")).unwrap();
    assert!(feed.contains("https://example.github.io/notes/"));
    assert!(!feed.contains("草稿"));
    let _ = fs::remove_dir_all(root);
}
