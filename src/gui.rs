use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
use toml_edit::DocumentMut;
use wry::WebViewBuilder;

use crate::config::load_config;
use crate::content::{DocKind, Document, MarkdownDraft, load_documents, save_document};
use crate::markdown::{Highlighter, render_markdown};
use crate::media::{CopiedFile, MediaSession};
use crate::publish::publish_site;
use crate::import::import_published;
use crate::scaffold::{init_site, new_document};
use crate::server::serve_site;
use crate::theme::embedded_style;
use crate::util::{decode_percent, normalize_path};

const PAGE: &str = include_str!("gui_index.html");

enum GuiEvent {
    PickFolder(Sender<Option<PathBuf>>),
}

struct App {
    root: Mutex<Option<PathBuf>>,
    highlighter: Mutex<Highlighter>,
    preview_root: Mutex<Option<PathBuf>>,
    preview_files: Mutex<HashMap<String, PathBuf>>,
    pick_proxy: Mutex<Option<EventLoopProxy<GuiEvent>>>,
    port: Mutex<u16>,
}

pub fn launch() -> Result<()> {
    let event_loop: EventLoop<GuiEvent> = EventLoopBuilder::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let app = Arc::new(App {
        root: Mutex::new(initial_root()),
        highlighter: Mutex::new(Highlighter::new()),
        preview_root: Mutex::new(None),
        preview_files: Mutex::new(HashMap::new()),
        pick_proxy: Mutex::new(Some(proxy)),
        port: Mutex::new(0),
    });
    let port = start_server(app.clone())?;
    let window = WindowBuilder::new()
        .with_title("blogshow")
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(960.0, 640.0))
        .build(&event_loop)
        .context("无法创建窗口")?;
    let webview = WebViewBuilder::new()
        .with_url(&format!("http://127.0.0.1:{port}/"))
        .build(&window)
        .context("无法创建界面")?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::UserEvent(GuiEvent::PickFolder(tx)) = &event {
            let folder = rfd::FileDialog::new()
                .set_title("选择文件夹")
                .pick_folder();
            let _ = tx.send(folder);
        }
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
        let _keepalive = &webview;
    });
}

fn start_server(app: Arc<App>) -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("无法启动界面服务")?;
    let port = listener.local_addr()?.port();
    *app.port.lock().expect("port") = port;
    eprintln!("blogshow http://127.0.0.1:{port}/");
    thread::spawn(move || {
        for connection in listener.incoming() {
            let Ok(stream) = connection else { continue };
            let app = app.clone();
            thread::spawn(move || {
                if let Err(err) = handle(stream, &app) {
                    eprintln!("界面请求失败: {err:#}");
                }
            });
        }
    });
    Ok(port)
}

struct Incoming {
    method: String,
    target: String,
    body: Vec<u8>,
}

fn handle(mut stream: TcpStream, app: &App) -> Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let incoming = read_incoming(&mut stream)?;
    let path = incoming.target.split('?').next().unwrap_or("/");
    let result = dispatch(app, &incoming.method, path, &incoming.target, &incoming.body);
    match result {
        Ok(response) => write_response(&mut stream, response),
        Err(err) => write_response(
            &mut stream,
            Response::json(400, json!({"ok": false, "error": format!("{err:#}")})),
        ),
    }
}

enum Response {
    Html(&'static str),
    Css(Vec<u8>),
    Bytes(Vec<u8>, &'static str),
    Json(u16, Value),
    Text(String),
}

impl Response {
    fn json(status: u16, value: Value) -> Self {
        Self::Json(status, value)
    }
}

fn write_response(stream: &mut TcpStream, response: Response) -> Result<()> {
    let (status, content_type, body) = match response {
        Response::Html(page) => (200, "text/html; charset=utf-8", page.as_bytes().to_vec()),
        Response::Css(bytes) => (200, "text/css; charset=utf-8", bytes),
        Response::Bytes(bytes, mime) => (200, mime, bytes),
        Response::Json(status, value) => (
            status,
            "application/json; charset=utf-8",
            serde_json::to_vec(&value)?,
        ),
        Response::Text(html) => (200, "text/html; charset=utf-8", html.into_bytes()),
    };
    let reason = if status == 200 { "OK" } else { "Error" };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-cache\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)?;
    Ok(())
}

fn dispatch(app: &App, method: &str, path: &str, target: &str, body: &[u8]) -> Result<Response> {
    match (method, path) {
        ("GET", "/") => Ok(Response::Html(PAGE)),
        ("GET", "/theme.css") => Ok(Response::Css(theme_css(app))),
        ("GET", path) if path.starts_with("/media/") => Ok(serve_media(app, path)),
        ("GET", "/api/session") => Ok(Response::json(200, session_json(app)?)),
        ("GET", "/api/doc") => {
            let rel = query_one(target, "path");
            Ok(Response::json(200, doc_json(app, &rel)?))
        }
        ("PUT", "/api/doc") => {
            save_from_json(app, body)?;
            Ok(Response::json(200, json!({"ok": true})))
        }
        ("DELETE", "/api/doc") => {
            delete_doc(app, &query_one(target, "path"))?;
            Ok(Response::json(200, json!({"ok": true})))
        }
        ("POST", "/api/new") => Ok(Response::json(200, create_doc(app, body)?)),
        ("POST", "/api/preview") => Ok(Response::Text(preview_html(app, body)?)),
        ("POST", "/api/upload") => {
            let name = query_one(target, "name");
            Ok(Response::json(200, upload(app, &name, body)?))
        }
        ("POST", "/api/preview-site") => Ok(Response::json(200, preview_site(app)?)),
        ("POST", "/api/publish") => Ok(Response::json(200, publish(app)?)),
        ("GET", "/api/settings") => Ok(Response::json(200, settings_json(app)?)),
        ("PUT", "/api/settings") => {
            save_settings(app, body)?;
            Ok(Response::json(200, json!({"ok": true})))
        }
        ("POST", "/api/pick-folder") => Ok(Response::json(200, pick_folder(app)?)),
        ("POST", "/api/open") => {
            open_blog(app, body)?;
            Ok(Response::json(200, json!({"ok": true})))
        }
        ("POST", "/api/create") => {
            create_blog(app, body)?;
            Ok(Response::json(200, json!({"ok": true})))
        }
        ("POST", "/api/import") => Ok(Response::json(200, import_online(app, body)?)),
        ("POST", "/api/close") => {
            *app.root.lock().expect("root") = None;
            clear_last_root();
            Ok(Response::json(200, json!({"ok": true})))
        }
        _ => Ok(Response::json(404, json!({"ok": false, "error": "没有这个功能"}))),
    }
}

fn session_json(app: &App) -> Result<Value> {
    let Some(root) = current_root(app) else {
        return Ok(json!({"ok": true, "root": null, "title": "", "posts": [], "pages": []}));
    };
    let config = load_config(&root)?;
    let mut posts = load_documents(&root, &config, DocKind::Post)?;
    let mut pages = load_documents(&root, &config, DocKind::Page)?;
    posts.sort_by(|left, right| right.date.cmp(&left.date).then(left.slug.cmp(&right.slug)));
    pages.sort_by(|left, right| left.title.cmp(&right.title));
    Ok(json!({
        "ok": true,
        "root": root.display().to_string(),
        "title": config.title,
        "posts": posts.iter().map(|doc| list_item(&root, doc)).collect::<Vec<_>>(),
        "pages": pages.iter().map(|doc| list_item(&root, doc)).collect::<Vec<_>>(),
    }))
}

fn list_item(root: &Path, doc: &Document) -> Value {
    json!({
        "path": relative(root, &doc.source_path),
        "title": doc.title,
        "date": doc.date.format("%Y-%m-%d").to_string(),
        "category": doc.category,
        "draft": doc.draft,
    })
}

fn doc_json(app: &App, rel: &str) -> Result<Value> {
    let root = require_root(app)?;
    let doc = find_doc(&root, rel)?;
    Ok(json!({
        "ok": true,
        "path": relative(&root, &doc.source_path),
        "title": doc.title,
        "date": doc.date.format("%Y-%m-%d").to_string(),
        "category": doc.category,
        "tags": doc.tags,
        "draft": doc.draft,
        "summary": doc.summary,
        "body": doc.body,
        "slug": doc.slug,
        "is_page": doc.kind == DocKind::Page,
        "nav": doc.nav,
    }))
}

fn save_from_json(app: &App, body: &[u8]) -> Result<()> {
    let root = require_root(app)?;
    let value = json_body(body)?;
    let rel = text(&value, "path");
    let path = inside(&root, &rel)?;
    save_document(
        &path,
        &MarkdownDraft {
            title: text(&value, "title"),
            date: text(&value, "date"),
            category: text(&value, "category"),
            tags: value
                .get("tags")
                .and_then(|tags| tags.as_array())
                .map(|tags| {
                    tags.iter()
                        .filter_map(|tag| tag.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            draft: value.get("draft").and_then(|flag| flag.as_bool()).unwrap_or(false),
            summary: text(&value, "summary"),
            body: text(&value, "body"),
            is_page: value.get("is_page").and_then(|flag| flag.as_bool()).unwrap_or(false),
            nav: value.get("nav").and_then(|flag| flag.as_bool()).unwrap_or(true),
        },
    )
}

fn delete_doc(app: &App, rel: &str) -> Result<()> {
    let root = require_root(app)?;
    let path = inside(&root, rel)?;
    if path.extension().and_then(|ext| ext.to_str()) != Some("md")
        && path.extension().and_then(|ext| ext.to_str()) != Some("markdown")
    {
        bail!("只能删除 Markdown 文章");
    }
    fs::remove_file(&path).with_context(|| format!("无法删除 {}", path.display()))?;
    Ok(())
}

fn create_doc(app: &App, body: &[u8]) -> Result<Value> {
    let root = require_root(app)?;
    let value = json_body(body)?;
    let page = value.get("page").and_then(|flag| flag.as_bool()).unwrap_or(false);
    let path = new_document(&root, &text(&value, "title"), page, None)?;
    Ok(json!({"ok": true, "path": relative(&root, &path)}))
}

fn preview_html(app: &App, body: &[u8]) -> Result<String> {
    let root = require_root(app)?;
    let value = json_body(body)?;
    let rel = text(&value, "path");
    let source = inside(&root, &rel)?;
    let source_dir = source.parent().unwrap_or(root.as_path()).to_path_buf();
    let slug = text(&value, "slug");
    let slug = if slug.is_empty() { "post".to_string() } else { slug };
    let markdown = text(&value, "body");
    let mut warnings = Vec::new();
    let mut copies = Vec::new();
    let origin = format!("http://127.0.0.1:{}/", app.port.lock().expect("port"));
    let html = {
        let highlighter = app.highlighter.lock().expect("highlighter");
        let rendered = render_markdown(&markdown, &highlighter);
        let mut session = MediaSession {
            root: root.as_path(),
            source_dir: &source_dir,
            slug: &slug,
            base_url: &origin,
            media_dir: "media",
            static_dir: "static",
            warnings: &mut warnings,
            copies: &mut copies,
        };
        session.rewrite_html(&rendered)
    };
    let mut files = app.preview_files.lock().expect("preview files");
    for CopiedFile { from, to_rel } in copies {
        files.insert(to_rel.to_string_lossy().replace('\\', "/"), from);
    }
    Ok(format!(
        "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><link rel=\"stylesheet\" href=\"{origin}theme.css\"></head><body><main class=\"wrap\"><article class=\"post-body\">{html}</article></main></body></html>"
    ))
}

fn upload(app: &App, name: &str, bytes: &[u8]) -> Result<Value> {
    let root = require_root(app)?;
    if bytes.is_empty() {
        bail!("没有收到文件");
    }
    if bytes.len() > 80 * 1024 * 1024 {
        bail!("文件超过 80MB。更大的视频请先放到对象存储，再用外链。");
    }
    let filename = unique_name(&root.join("media"), &safe_filename(name));
    fs::create_dir_all(root.join("media"))?;
    fs::write(root.join("media").join(&filename), bytes)?;
    let stem = Path::new(&filename)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("媒体");
    let markdown = format!("\n![{stem}](../media/{filename})\n");
    Ok(json!({"ok": true, "markdown": markdown}))
}

fn preview_site(app: &App) -> Result<Value> {
    let root = require_root(app)?;
    let mut started = app.preview_root.lock().expect("preview");
    if started.as_ref() != Some(&root) {
        if started.is_some() {
            bail!("整站预览还开着另一个博客。请先退出 blogshow，再预览现在这个。");
        }
        let watched = root.clone();
        thread::spawn(move || {
            if let Err(err) = serve_site(&watched, 4173, true) {
                eprintln!("预览网站失败: {err:#}");
            }
        });
        *started = Some(root.clone());
    }
    drop(started);
    if !wait_until_open(4173) {
        *app.preview_root.lock().expect("preview") = None;
        bail!("预览网站没有启动");
    }
    let url = site_preview_url(&root);
    open_browser(&url);
    Ok(json!({"ok": true, "url": url}))
}

fn wait_until_open(port: u16) -> bool {
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    for _ in 0..40 {
        if TcpStream::connect_timeout(&address, Duration::from_millis(80)).is_ok() {
            return true;
        }
        thread::sleep(Duration::from_millis(80));
    }
    false
}

fn publish(app: &App) -> Result<Value> {
    let root = require_root(app)?;
    publish_site(&root, false)?;
    Ok(json!({"ok": true, "message": "已推送到 GitHub Pages 仓库"}))
}

fn settings_json(app: &App) -> Result<Value> {
    let root = require_root(app)?;
    let config = load_config(&root)?;
    Ok(json!({
        "ok": true,
        "title": config.title,
        "subtitle": config.subtitle,
        "author": config.author,
        "url": config.site_url,
        "github": config.github,
        "repository": config.repository,
        "branch": config.branch,
    }))
}

fn save_settings(app: &App, body: &[u8]) -> Result<()> {
    let root = require_root(app)?;
    let value = json_body(body)?;
    let path = root.join("blogshow.toml");
    let source = fs::read_to_string(&path).context("找不到 blogshow.toml")?;
    let mut doc = source.parse::<DocumentMut>().context("无法解析配置")?;
    for (table, key) in [
        ("site", "title"),
        ("site", "subtitle"),
        ("site", "author"),
        ("site", "url"),
        ("site", "github"),
        ("publish", "repository"),
        ("publish", "branch"),
    ] {
        if value.get(key).and_then(|item| item.as_str()).is_some() {
            doc[table][key] = toml_edit::value(text(&value, key));
        }
    }
    fs::write(path, doc.to_string())?;
    Ok(())
}

fn pick_folder(app: &App) -> Result<Value> {
    let proxy = app
        .pick_proxy
        .lock()
        .expect("proxy")
        .clone()
        .context("窗口还没准备好")?;
    let (tx, rx) = mpsc::channel();
    proxy
        .send_event(GuiEvent::PickFolder(tx))
        .map_err(|_| anyhow::anyhow!("无法打开文件夹选择"))?;
    let folder = rx.recv().context("文件夹选择被中断")?;
    Ok(json!({
        "ok": true,
        "path": folder.map(|path| path.display().to_string()),
    }))
}

fn open_blog(app: &App, body: &[u8]) -> Result<()> {
    let value = json_body(body)?;
    let path = PathBuf::from(text(&value, "path"));
    if !path.join("blogshow.toml").is_file() {
        bail!("这个文件夹里没有博客。请换一个已经创建过的目录，或先新建博客。");
    }
    remember(&path);
    *app.root.lock().expect("root") = Some(path);
    Ok(())
}

fn import_online(app: &App, body: &[u8]) -> Result<Value> {
    let root = require_root(app)?;
    let value = json_body(body)?;
    let mut url = text(&value, "url");
    if url.trim().is_empty() {
        url = load_config(&root)?.site_url;
    }
    let report = import_published(&root, &url)?;
    if report.imported == 0 && report.skipped == 0 {
        bail!("没有下载到文章");
    }
    let mut message = if report.imported == 0 {
        format!("这 {} 篇已经在文库里，没有重复下载。", report.skipped)
    } else {
        format!(
            "下载了 {} 篇，图片 {} 张。可以在左边继续改。",
            report.imported, report.images
        )
    };
    if report.skipped > 0 && report.imported > 0 {
        message.push_str(&format!("另有 {} 篇之前下载过，已跳过。", report.skipped));
    }
    if report.failed > 0 {
        message.push_str(&format!("有 {} 篇没下下来。", report.failed));
    }
    message.push_str("发布不会强制覆盖线上原来的页面。");
    Ok(json!({
        "ok": true,
        "imported": report.imported,
        "skipped": report.skipped,
        "images": report.images,
        "failed": report.failed,
        "message": message,
    }))
}

fn create_blog(app: &App, body: &[u8]) -> Result<()> {
    let value = json_body(body)?;
    let path = PathBuf::from(text(&value, "path"));
    if path.join("blogshow.toml").is_file() {
        bail!("这个文件夹里已经有博客。请改用「打开已有博客」。");
    }
    init_site(&path)?;
    *app.root.lock().expect("root") = Some(path.clone());
    save_settings(app, body)?;
    remember(&path);
    Ok(())
}

fn theme_css(app: &App) -> Vec<u8> {
    if let Some(root) = current_root(app) {
        let path = root.join("theme").join("assets").join("style.css");
        if let Ok(bytes) = fs::read(path) {
            return bytes;
        }
    }
    embedded_style().as_bytes().to_vec()
}

fn serve_media(app: &App, path: &str) -> Response {
    let rel = path.trim_start_matches('/');
    let decoded = decode_percent(rel);
    if decoded.split('/').any(|part| part == "..") {
        return Response::json(400, json!({"ok": false, "error": "路径不允许"}));
    }
    if let Some(source) = app.preview_files.lock().expect("files").get(&decoded).cloned() {
        if let Ok(bytes) = fs::read(&source) {
            return Response::Bytes(bytes, mime_of(&source));
        }
    }
    if let Some(root) = current_root(app) {
        let file = normalize_path(&root.join(&decoded));
        if file.starts_with(&normalize_path(&root)) && file.is_file() {
            if let Ok(bytes) = fs::read(&file) {
                return Response::Bytes(bytes, mime_of(&file));
            }
        }
    }
    Response::json(404, json!({"ok": false, "error": "找不到媒体文件"}))
}

fn find_doc(root: &Path, rel: &str) -> Result<Document> {
    let path = inside(root, rel)?;
    let config = load_config(root)?;
    for kind in [DocKind::Post, DocKind::Page] {
        for doc in load_documents(root, &config, kind)? {
            if normalize_path(&doc.source_path) == path {
                return Ok(doc);
            }
        }
    }
    bail!("找不到文章");
}

fn inside(root: &Path, rel: &str) -> Result<PathBuf> {
    if rel.is_empty() || rel.split(['/', '\\']).any(|part| part == "..") {
        bail!("路径不允许");
    }
    let path = normalize_path(&root.join(rel));
    let root = normalize_path(root);
    if !path.starts_with(&root) {
        bail!("路径不允许");
    }
    Ok(path)
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn current_root(app: &App) -> Option<PathBuf> {
    app.root.lock().expect("root").clone()
}

fn require_root(app: &App) -> Result<PathBuf> {
    current_root(app).context("还没有打开博客")
}

fn json_body(body: &[u8]) -> Result<Value> {
    if body.is_empty() {
        return Ok(json!({}));
    }
    Ok(serde_json::from_slice(body).context("请求不是 JSON")?)
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

fn query_one(target: &str, key: &str) -> String {
    let Some((_, query)) = target.split_once('?') else {
        return String::new();
    };
    for pair in query.split('&') {
        let Some((name, raw)) = pair.split_once('=') else {
            continue;
        };
        if name == key {
            return decode_percent(&raw.replace('+', " "));
        }
    }
    String::new()
}

fn safe_filename(name: &str) -> String {
    let name = Path::new(name)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | ':') {
                '-'
            } else {
                ch
            }
        })
        .collect();
    if cleaned.is_empty() {
        "file".to_string()
    } else {
        cleaned
    }
}

fn unique_name(dir: &Path, filename: &str) -> String {
    if !dir.join(filename).exists() {
        return filename.to_string();
    }
    let path = Path::new(filename);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    let mut index = 2;
    loop {
        let candidate = if ext.is_empty() {
            format!("{stem}-{index}")
        } else {
            format!("{stem}-{index}.{ext}")
        };
        if !dir.join(&candidate).exists() {
            return candidate;
        }
        index += 1;
    }
}

fn mime_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "m4v" => "video/x-m4v",
        "css" => "text/css; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn site_preview_url(root: &Path) -> String {
    let base = load_config(root)
        .map(|config| config.base_url)
        .unwrap_or_else(|_| "/".to_string());
    if base == "/" {
        "http://127.0.0.1:4173/".to_string()
    } else {
        format!("http://127.0.0.1:4173{}", base.trim_end_matches('/'))
    }
}

fn open_browser(url: &str) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "cmd"
    } else {
        "xdg-open"
    };
    let mut command = std::process::Command::new(program);
    if cfg!(target_os = "windows") {
        command.args(["/C", "start", "", url]);
    } else {
        command.arg(url);
    }
    let _ = command.spawn();
}

fn initial_root() -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("blogshow.toml").is_file() {
            return Some(cwd);
        }
    }
    let path = fs::read_to_string(last_root_file()?).ok()?;
    let path = PathBuf::from(path.trim());
    if path.join("blogshow.toml").is_file() {
        Some(path)
    } else {
        None
    }
}

fn remember(path: &Path) {
    let Some(file) = last_root_file() else { return };
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(file, path.display().to_string());
}

fn clear_last_root() {
    if let Some(file) = last_root_file() {
        let _ = fs::remove_file(file);
    }
}

fn last_root_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".blogshow").join("last-root"))
}

fn read_incoming(stream: &mut TcpStream) -> Result<Incoming> {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    if first.is_empty() {
        bail!("空请求");
    }
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let mut content_length = 0usize;
    let mut used = first.len();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        used += read;
        if used > 64 * 1024 {
            bail!("请求头过大");
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    if content_length > 80 * 1024 * 1024 {
        bail!("文件超过 80MB");
    }
    let mut body = vec![0; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }
    Ok(Incoming { method, target, body })
}
