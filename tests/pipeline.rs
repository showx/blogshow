use std::fs;

use anyhow::Result;
use blogshow::{build_site, publish_site};

#[test]
fn failed_build_and_invalid_publish_leave_previous_output_intact() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(root.join("blogshow.toml"), "[site]\ntitle = '之前'")?;
    let output = build_site(root, false)?.output;
    let index = output.join("index.html");
    let previous = fs::read_to_string(&index)?;
    fs::create_dir_all(output.join(".git"))?;
    fs::write(output.join(".git/HEAD"), "test")?;
    fs::create_dir(root.join("theme"))?;
    fs::write(root.join("theme/index.html"), "{% oops %}")?;
    assert!(build_site(root, false).is_err());
    assert_eq!(fs::read_to_string(&index)?, previous);
    fs::write(root.join("theme/index.html"), "更新后")?;
    assert!(publish_site(root, false).is_err()); // no repository configured
    assert_eq!(fs::read_to_string(&index)?, previous);
    build_site(root, false)?;
    assert_eq!(fs::read_to_string(index)?, "更新后");
    assert_eq!(fs::read_to_string(output.join(".git/HEAD"))?, "test");
    Ok(())
}

#[test]
fn refuses_unrelated_and_overlapping_output() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("other"))?;
    let original = root.join("other/original.txt");
    fs::write(&original, "保留")?;
    for name in ["other", "posts", "media/site", ".", "../sibling", ".git"] {
        fs::write(
            root.join("blogshow.toml"),
            format!("[build]\noutput = '{name}'"),
        )?;
        assert!(build_site(root, false).is_err(), "{name}");
        assert_eq!(fs::read_to_string(&original)?, "保留");
    }
    Ok(())
}

#[test]
fn preserves_public_downloads_and_filters_draft_attachments() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("blogshow.toml"),
        "[site]\nurl = 'https://example.org/sub'\navatar = 'media/icon.png'",
    )?;
    fs::create_dir(root.join("posts"))?;
    fs::create_dir(root.join("media"))?;
    for name in [
        "file.pdf",
        "公开 图.png",
        "retina.png",
        "private.png",
        "icon.png",
        "other.png",
    ] {
        fs::write(root.join("media").join(name), "test")?;
    }
    fs::write(
        root.join("posts/work.md"),
        r#"---
title: 草稿
draft: true
---
![私人](../media/private.png)
![头像](../media/icon.png)
[下载](../media/file.pdf)
![大图](../media/retina.png)
"#,
    )?;
    fs::write(
        root.join("posts/post.md"),
        r#"---
title: 正文
---
[下载](../media/file.pdf)
![正文图片](</media/公开 图.png>)

<source srcset="../media/retina.png 2x">
"#,
    )?;
    let report = build_site(root, false)?;
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let media = report.output.join("media");
    assert!(!media.join("private.png").exists());
    for name in [
        "file.pdf",
        "公开 图.png",
        "retina.png",
        "icon.png",
        "other.png",
    ] {
        assert!(media.join(name).is_file(), "{name}");
    }
    let post = fs::read_to_string(report.output.join("posts/post/index.html"))?;
    assert!(post.contains("/sub/media/file.pdf"));
    assert!(post.contains("/sub/media/%E5%85%AC%E5%BC%80%20%E5%9B%BE.png"));
    assert!(post.contains("/sub/media/retina.png 2x"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn does_not_follow_symlinks_outside_the_blog() -> Result<()> {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("blog");
    fs::create_dir_all(root.join("posts"))?;
    fs::create_dir(root.join("media"))?;
    fs::write(dir.path().join("outside.png"), "private")?;
    symlink(dir.path().join("outside.png"), root.join("media/alias.png"))?;
    fs::write(root.join("blogshow.toml"), "")?;
    fs::write(
        root.join("posts/links.md"),
        "![图片](../media/alias.png)\n![配置](../blogshow.toml)\n![文稿](links.md)",
    )?;
    let report = build_site(&root, false)?;
    assert!(!report.output.join("media/alias.png").exists());
    assert!(!report.output.join("media/posts/links").exists());
    assert!(!report.warnings.is_empty());
    symlink(dir.path(), root.join("outside"))?;
    fs::write(
        root.join("blogshow.toml"),
        "[build]\noutput = 'outside/site'",
    )?;
    assert!(build_site(&root, false).is_err());
    assert!(!dir.path().join("site").exists());
    Ok(())
}

#[test]
fn restores_only_numeric_mweb_links_without_overwriting_static_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("posts"))?;
    fs::create_dir(root.join("pages"))?;
    fs::create_dir(root.join("static"))?;
    fs::write(
        root.join("blogshow.toml"),
        "[site]\nurl = 'https://example.org/notes'",
    )?;
    fs::write(root.join("static/200.html"), "原文")?;
    fs::write(
        root.join("pages/about.md"),
        "---\nsource: 400.html\n---\n独立页面",
    )?;
    for (slug, source) in [
        ("文章", "00123.html"),
        ("override", "200.html"),
        ("draft", "300.html"),
        ("letters", "a123.html"),
        ("invalid", "../456.html"),
        ("unicode", "１２３.html"),
    ] {
        fs::write(
            root.join("posts").join(format!("{slug}.md")),
            format!(
                "---\ntitle: 'A <B> & C'\nsource: {source}\ndraft: {}\n---\n内容",
                slug == "draft"
            ),
        )?;
    }
    for include_drafts in [true, false] {
        let output = build_site(root, include_drafts)?.output;
        let page = fs::read_to_string(output.join("00123.html"))?;
        let href = "/notes/posts/%E6%96%87%E7%AB%A0/";
        assert!(page.contains(&format!(r#"content="0; url={href}""#)));
        assert!(page.contains(&format!(r#"href="https://example.org{href}""#)));
        assert!(page.contains(&format!(r#"<a href="{href}">A &lt;B&gt; &amp; C</a>"#)));
        assert!(!page.contains("<B>"));
        assert_eq!(fs::read_to_string(output.join("200.html"))?, "原文");
        for name in [
            "300.html",
            "400.html",
            "a123.html",
            "456.html",
            "１２３.html",
        ] {
            assert!(!output.join(name).exists(), "{name}");
        }
    }
    Ok(())
}
