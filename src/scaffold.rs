use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::Local;

use crate::config::load_config;
use crate::theme::{sample_svg, sample_video, write_default_theme};
use crate::util::safe_segment;

pub fn init_site(root: &Path) -> Result<PathBuf> {
    if root.join("blogshow.toml").is_file() {
        bail!("{} 里已经有博客配置", root.display());
    }
    fs::create_dir_all(root)?;
    let today = Local::now().date_naive();
    fs::write(root.join("blogshow.toml"), config_template())?;
    fs::write(root.join(".gitignore"), "public/\n.DS_Store\n")?;
    fs::create_dir_all(root.join("posts"))?;
    fs::create_dir_all(root.join("pages"))?;
    fs::create_dir_all(root.join("media"))?;
    fs::create_dir_all(root.join("static"))?;
    fs::write(root.join("media").join("hello.svg"), sample_svg())?;
    fs::write(root.join("media").join("demo.mp4"), sample_video())?;
    fs::write(
        root.join("posts").join(format!("{today}-hello.md")),
        sample_post(&today.format("%Y-%m-%d").to_string()),
    )?;
    fs::write(root.join("pages").join("about.md"), ABOUT)?;
    write_default_theme(&root.join("theme"))?;
    Ok(root.to_path_buf())
}

pub fn new_document(
    root: &Path,
    title: &str,
    page: bool,
    category: Option<&str>,
) -> Result<PathBuf> {
    load_config(root).context("这个文件夹还不是博客")?;
    if !root.join("blogshow.toml").is_file() {
        bail!("这个文件夹还不是博客");
    }
    let title = title.trim();
    if title.is_empty() {
        bail!("标题不能为空");
    }
    let slug = safe_segment(title);
    let today = Local::now().date_naive();
    let (directory, filename, body) = if page {
        (
            root.join("pages"),
            format!("{slug}.md"),
            page_template(title),
        )
    } else {
        (
            root.join("posts"),
            format!("{today}-{slug}.md"),
            post_template(title, &today.format("%Y-%m-%d").to_string(), category),
        )
    };
    fs::create_dir_all(&directory)?;
    let mut path = directory.join(&filename);
    if path.exists() {
        let mut index = 2;
        loop {
            let candidate = if page {
                directory.join(format!("{slug}-{index}.md"))
            } else {
                directory.join(format!("{today}-{slug}-{index}.md"))
            };
            if !candidate.exists() {
                path = candidate;
                break;
            }
            index += 1;
        }
    }
    fs::write(&path, body)?;
    Ok(path)
}

fn config_template() -> String {
    r#"# blogshow 站点配置。在窗口里打开「站点设置」即可修改。

[site]
title = "我的博客"
subtitle = "用 Markdown 写，发布到 GitHub Pages"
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

fn sample_post(date: &str) -> String {
    format!(
        r#"---
title: 你好，博客
date: {date}
category: 随笔
tags: [blogshow, markdown]
summary: 一篇示例，演示本地图片、视频和代码。
---

在窗口左侧点「文章」新建一篇，用「插入图片」「插入视频」把文件放进 `media/`。右上角可以预览整站，确认后再发布到 GitHub Pages。

## 图片

路径可以相对这篇文章，也可以从站点根目录写起。

![blogshow 示例图](../media/hello.svg)

## 视频

视频同样写成图片语法。`mp4`、`webm`、`mov`、`m4v` 会变成带控制条的播放器，并且只预加载元数据。

![两秒示例](../media/demo.mp4)

封面图写在标题位置，构建时会一起复制：

`![说明](../media/demo.mp4 "media/cover.jpg")`

也可以直接写 HTML：

```html
<video src="../media/demo.mp4" controls playsinline></video>
```

## 代码

```rust
fn main() {{
    println!("hello, github pages");
}}
```

网络上的图片和视频保持原地址，不会复制进站点。
"#
    )
}

fn post_template(title: &str, date: &str, category: Option<&str>) -> String {
    let category = category.unwrap_or("随笔");
    format!(
        r#"---
title: {title}
date: {date}
category: {category}
tags: []
draft: false
summary: ""
---

从这里开始写。
"#
    )
}

fn page_template(title: &str) -> String {
    format!(
        r#"---
title: {title}
nav: true
---

从这里开始写。
"#
    )
}

const ABOUT: &str = r#"---
title: 关于
nav: true
summary: 这个博客由 blogshow 从 Markdown 生成。
---

文章放在 `posts/`，独立页面放在 `pages/`，图片和视频放在 `media/`。

窗口右上角的「预览网站」会在本地打开整站，「发布到 GitHub」会把生成的页面推到你自己的 Pages 仓库。
"#;
