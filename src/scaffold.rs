use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::Local;
use tempfile::NamedTempFile;

use crate::config::load_config;
use crate::content::{document_dir, DocKind, MarkdownDraft};
use crate::theme::{sample_svg, sample_video, write_default_theme};
use crate::util::safe_segment;

pub fn init_site(root: &Path) -> Result<PathBuf> {
    let config = root.join("blogshow.toml");
    if config.try_exists()? || config.is_symlink() {
        bail!("{} 里已经有博客配置", root.display());
    }
    // A later build clears public/. Never designate an existing project as its output.
    for name in ["public", "posts", "pages", "media", "static", "theme"] {
        let path = root.join(name);
        if path.is_symlink() || (path.try_exists()? && !path.is_dir()) {
            bail!("{} 需要是普通目录，请选择其他位置", path.display());
        }
    }
    let output = root.join("public");
    if output.is_dir() && fs::read_dir(output)?.next().is_some() {
        bail!("所选位置的 public 目录已有内容，请选择其他位置以免覆盖文件");
    }

    for name in ["posts", "pages", "media", "static"] {
        fs::create_dir_all(root.join(name))?;
    }
    let theme = root.join("theme");
    if !theme.is_dir() || fs::read_dir(&theme)?.next().is_none() {
        write_default_theme(&theme)?;
    }
    write_if_missing(
        &root.join(".gitignore"),
        "public/\n.blogshow-trash/\n.DS_Store\n",
    )?;
    let today = Local::now().date_naive();
    write_if_missing(&root.join("media/hello.svg"), sample_svg())?;
    write_if_missing(&root.join("media/demo.mp4"), sample_video())?;
    write_if_missing(
        &root.join(format!("posts/{today}-hello.md")),
        sample_post(&today.to_string()),
    )?;
    write_if_missing(&root.join("pages/about.md"), ABOUT)?;
    fs::File::create_new(config)?.write_all(config_template().as_bytes())?;
    Ok(root.to_path_buf())
}

fn write_if_missing(path: &Path, content: impl AsRef<[u8]>) -> Result<()> {
    match fs::File::create_new(path) {
        Ok(mut file) => file.write_all(content.as_ref())?,
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

pub fn new_document(
    root: &Path,
    title: &str,
    page: bool,
    category: Option<&str>,
) -> Result<PathBuf> {
    let title = title.trim();
    let date = Local::now().date_naive().to_string();
    let draft = MarkdownDraft {
        title: title.to_string(),
        date: if page { String::new() } else { date },
        category: if page {
            String::new()
        } else {
            category.unwrap_or("随笔").trim().to_string()
        },
        is_page: page,
        nav: page,
        draft: !page,
        ..Default::default()
    };
    create_draft(root, &draft)
}

pub(crate) fn create_draft(root: &Path, draft: &MarkdownDraft) -> Result<PathBuf> {
    let page = draft.is_page;
    let title = draft.title.trim();
    if !root.join("blogshow.toml").is_file() {
        bail!("这个文件夹还不是博客");
    }
    let config = load_config(root).context("无法读取博客配置")?;
    let kind = if page { DocKind::Page } else { DocKind::Post };
    let directory = document_dir(root, &config, kind)?;
    if title.is_empty() {
        bail!("标题不能为空");
    }
    let mut slug = safe_segment(title);
    // Leave room for the date, numeric suffix and extension on common filesystems.
    while slug.len() > 200 {
        slug.pop();
    }
    let slug = slug.trim_start_matches('.');
    let slug = if slug.is_empty() { "post" } else { slug };
    let date = Local::now().date_naive().to_string();
    let stem = if page {
        slug.to_owned()
    } else {
        format!("{date}-{slug}")
    };
    fs::create_dir_all(&directory)?;
    let mut pending = NamedTempFile::new_in(&directory)?;
    draft.write_to(&mut pending, Default::default())?;
    let mut path = directory.join(format!("{stem}.md"));
    let mut index = 2;
    loop {
        match pending.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(err) if err.error.kind() == ErrorKind::AlreadyExists => {
                pending = err.file;
                path = directory.join(format!("{stem}-{index}.md"));
                index += 1;
            }
            Err(err) => return Err(err.into()),
        }
    }
}

fn config_template() -> String {
    r#"# blogshow 站点配置。在窗口里打开「站点设置」即可修改。

[site]
title = "我的博客"
subtitle = ""
author = ""
# 用户站点填 https://你的用户名.github.io
# 项目站点填 https://你的用户名.github.io/仓库名 ，生成的链接会自动带上 /仓库名/
url = "https://yourname.github.io"
language = "zh-CN"
# 头像可以是 https 地址，也可以是 media/avatar.jpg 这样的本地文件
avatar = ""
# 用户名或完整地址都可以
github = ""
# 自定义域名时填写，例如 blog.example.com。不用就留空
cname = ""
# 一般不用填。只有站点不在域名根目录、又和 url 路径不一致时才写，例如 "/notes/"
base = ""

[build]
output = "public"
posts_dir = "posts"
pages_dir = "pages"
media_dir = "media"
static_dir = "static"
theme_dir = "theme"
per_page = 10

[publish]
# GitHub Pages 仓库。用户站点一般是 git@github.com:yourname/yourname.github.io.git
repository = ""
# 老的 Pages 仓库可能是 master
branch = "main"
"#
    .to_string()
}

pub(crate) fn sample_post(date: &str) -> String {
    format!(
        r#"---
title: 你好，博客
date: {date}
category: 随笔
tags: [写作, Markdown]
summary: 第一篇随笔，从一张海边的图开始。
---

清早走到海边，灯塔的影子还落在水面上。一艘白帆从岬角后面出来，慢慢驶向有阳光的地方。

![清晨的海岬](../media/hello.svg)

## 记下第一笔

点左上角的写作按钮，新建一篇**草稿**。标题下方可以修改日期、分类和标签。正文会自动保存在本地。

把照片拖进编辑区，或者直接粘贴截图。图片和视频都放在 `media/` 里，换电脑时记得把整个博客文件夹一起带走。

## 放一段视频

![两秒的片段](../media/demo.mp4)

给视频加封面时，可以这样写：

`![清晨](../media/demo.mp4 "media/cover.jpg")`

## 留一段代码

```rust
fn main() {{
    println!("你好，博客");
}}
```

「预览网站」可以查看包含草稿的整站。准备好后，取消文章的草稿勾选，再点「发布」。
"#
    )
}

const ABOUT: &str = r#"---
title: 关于
nav: true
---

这里收着一些日常的片段、读书笔记和做过的小东西。
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::load_document;

    #[test]
    fn new_documents_use_custom_directories_and_safe_yaml() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(
            root.join("blogshow.toml"),
            "[build]\nposts_dir = 'content/blog'\npages_dir = 'content/pages'",
        )
        .unwrap();
        let config = load_config(root).unwrap();
        let title = "# 旅行: [第 1 天] # 夏";
        let category = "游记: 海边";
        let first = new_document(root, title, false, Some(category)).unwrap();
        let second = new_document(root, title, false, None).unwrap();
        assert!(first.starts_with(root.join("content/blog")));
        assert_ne!(first, second);
        assert!(second.to_string_lossy().ends_with("-2.md"));
        let post = load_document(root, &config, &first).unwrap();
        assert_eq!(post.title, title);
        assert_eq!(post.category, category);
        assert!(post.body.is_empty() && post.draft);

        let title = "关于这个小站".repeat(30);
        let page = new_document(root, &title, true, None).unwrap();
        assert!(page.starts_with(root.join("content/pages")));
        let page = load_document(root, &config, &page).unwrap();
        assert_eq!(page.title, title);
        assert!(page.body.is_empty() && !page.draft && page.nav);
    }

    #[test]
    fn init_does_not_overwrite_existing_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let files = [
            ".gitignore",
            "theme/index.html",
            "media/hello.svg",
            "pages/about.md",
        ];
        for name in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "保留").unwrap();
        }
        init_site(root).unwrap();
        for name in files {
            assert_eq!(fs::read_to_string(root.join(name)).unwrap(), "保留");
        }
    }

    #[test]
    fn init_checks_output_before_writing() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("public")).unwrap();
        fs::write(root.join("public/index.html"), "旧站").unwrap();
        assert!(init_site(root).is_err());
        assert!(!root.join("blogshow.toml").exists());
        assert!(!root.join("posts").exists());
    }
}
