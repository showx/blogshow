# blogshow

用窗口写 Markdown，生成可以放上 GitHub Pages 的静态网站。图片和视频跟文章放在一起，发布时复制进站点。

你原来的 [shengsheng的博客](https://showx.github.io/) 是 MWeb 生成的：仓库里是一篇篇编号 HTML，图片在 `media/文章id/` 下面。blogshow 把源稿留在 Markdown 里，生成另一套静态页面，再推到你自己的 GitHub Pages 仓库。

## 打开

需要 Rust 1.80 或更新版本。在本仓库里执行：

```bash
cargo run
```

会打开写作窗口。第一次是欢迎页，可以新建博客，打开已经有 `blogshow.toml` 的文件夹，或把已经发布的网站文章下载回来。上次打开的博客会记在 `~/.blogshow/last-root`，下次直接进入。

## 把线上文章下载回来

欢迎页的「下载线上文章」，或写字时左下角的同一个按钮，会读取站点地址（例如 `https://yourname.github.io`），把归档里已经生成的 HTML 文章转回 Markdown，图片和视频一并放进 `media/`。下载过的文章会跳过，可以接着改。

这些稿留在本机。发布只推送新生成的页面，不会强制覆盖远程仓库里原来的历史。如果线上还是以前的站点，第一次推送会被拒绝，原来的页面还在。

## 写作

左侧是文库，中间写正文，右边是这篇文章的即时预览。

- 标题、分类、日期、标签和草稿在编辑区上方，不用手写 YAML。
- 「插入图片」「插入视频」会把文件放进 `media/`，并在光标处插入 Markdown。
- 改完大约一秒自动保存，也可以按 `Cmd+S` 或 `Ctrl+S`。
- 「预览网站」在浏览器里打开整站，改文章后会自动重新生成。
- 「发布到 GitHub」按站点设置里的仓库地址推送。不会修改你的 git 用户名，也不会强制覆盖远程历史。

`mp4`、`webm`、`mov`、`m4v` 会变成带控制条的播放器，并且只预加载元数据。封面可以写在标题位置：

```markdown
![台灯](../media/lamp.jpg)

![组装过程](../media/build.mp4 "media/cover.jpg")
```

也可以直接写 HTML，本地的 `src` 和 `poster` 会在生成时改成站点地址。以 `http://` 或 `https://` 开头的地址保持原样。

GitHub 单个文件不能超过 100MB。更大的视频请放到对象存储或视频网站，文章里用外链。

支持表格、任务列表、删除线和脚注，代码块会在生成时做语法高亮。

## 发布到自己的 GitHub

准备一个空的 Pages 仓库。用户站点是 `https://用户名.github.io`，仓库名必须是 `用户名.github.io`。项目站点则是 `https://用户名.github.io/仓库名`。

在窗口的「站点设置」里填写：

- 站点地址，例如 `https://yourname.github.io`。项目站点写成 `https://yourname.github.io/notes` 时，页面会生成在 `/notes/` 下面。
- Pages 仓库，例如 `git@github.com:yourname/yourname.github.io.git`。
- 分支。年份比较早的 Pages 仓库可能仍是 `master`，新仓库一般是 `main`。

这些会写进博客目录的 `blogshow.toml`。源稿留在这个目录，生成的 HTML 在 `public/`，两边不会混在一起。

如果远程仓库里已经有别的提交（比如以前的 MWeb 站点），第一次推送会被拒绝。先确认可以换掉那些页面，再自行处理远程历史。旧站点的地址是 `123456.html` 这种编号，和新站点的 `/posts/标题/` 不一样，换过去之后原来的文章链接会变。

自定义域名时把域名写进 `blogshow.toml` 的 `site.cname`，生成时会写出 `CNAME`。

## 目录

```text
blogshow.toml    站点配置
posts/           文章，Markdown
pages/           关于这类独立页面
media/           图片和视频
static/          原样复制到站点根目录，例如 favicon
theme/           模板和样式，新建博客时会放进一份可以改的主题
public/          生成结果，不要手改
```

## 主题

`theme/*.html` 是 [MiniJinja](https://docs.rs/minijinja) 模板，`theme/assets/style.css` 是样式。删掉某个模板文件时，会退回内置的那一份。

## 许可

MIT。
