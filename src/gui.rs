use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
use toml_edit::DocumentMut;
use wry::WebViewBuilder;

use crate::config::load_config;
use crate::content::{
    load_document, load_documents, save_document, DocKind, Document, MarkdownDraft,
};
use crate::import::import_published;
use crate::markdown::{render_preview, Highlighter};
use crate::media::{CopiedFile, MediaSession};
use crate::publish::publish_site;
use crate::scaffold::{create_draft, init_site, new_document};
use crate::server::{send_file, start_preview, PreviewServer};
use crate::theme::embedded_style;
use crate::util::{decode_percent, is_image_src, is_video_src, normalize_path};

#[path = "gui_assets.rs"]
mod assets;
#[path = "gui_batch.rs"]
mod batch;
#[path = "gui_changes.rs"]
mod changes;
#[path = "gui_history.rs"]
mod history;
#[path = "gui_links.rs"]
mod links;
#[path = "gui_preflight.rs"]
mod preflight;
#[path = "gui_shelf.rs"]
mod shelf;
#[path = "gui_trash.rs"]
mod trash;
#[path = "gui_upload.rs"]
mod upload;

const PAGE: &str = include_str!("gui_index.html");

enum GuiEvent {
    PickFolder(Sender<Option<PathBuf>>),
    RequestExit,
    Exit,
}

struct App {
    root: Mutex<Option<PathBuf>>,
    workspace_file: Option<PathBuf>,
    checked_site: Mutex<Option<(String, String)>>,
    last_batch: Mutex<Vec<batch::UndoEntry>>,
    highlighter: Mutex<Highlighter>,
    preview: Mutex<Option<PreviewServer>>,
    editing: Mutex<()>,
    preview_files: Mutex<HashMap<String, PathBuf>>,
    pick_proxy: Mutex<Option<EventLoopProxy<GuiEvent>>>,
    port: Mutex<u16>,
}

// WKWebView dispatches standard editing shortcuts through the native responder chain.
#[cfg(target_os = "macos")]
fn edit_menu(proxy: EventLoopProxy<GuiEvent>) -> Result<muda::Menu> {
    use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem as Standard, Submenu};
    let quit = MenuItem::with_id("quit", "退出 blogshow", true, Some("Cmd+Q".parse()?));
    let application = Submenu::with_items(
        "blogshow",
        true,
        &[
            &Standard::hide(Some("隐藏 blogshow")),
            &Standard::hide_others(Some("隐藏其他应用")),
            &Standard::separator(),
            &quit,
        ],
    )?;
    let edit = Submenu::with_items(
        "编辑",
        true,
        &[
            &Standard::undo(Some("撤销")),
            &Standard::redo(Some("重做")),
            &Standard::separator(),
            &Standard::cut(Some("剪切")),
            &Standard::copy(Some("复制")),
            &Standard::paste(Some("粘贴")),
            &Standard::select_all(Some("全选")),
        ],
    )?;
    let window = Submenu::with_items(
        "窗口",
        true,
        &[
            &Standard::minimize(Some("最小化")),
            &Standard::close_window(Some("关闭窗口")),
        ],
    )?;
    let menu = Menu::with_items(&[&application, &edit, &window])?;
    menu.init_for_nsapp();
    let proxy = Mutex::new(proxy);
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == "quit" {
            let _ = proxy
                .lock()
                .expect("menu proxy")
                .send_event(GuiEvent::RequestExit);
        }
    }));
    Ok(menu)
}

pub fn launch() -> Result<()> {
    let event_loop: EventLoop<GuiEvent> = EventLoopBuilder::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let app = Arc::new(App {
        root: Mutex::new(initial_root()),
        workspace_file: last_root_file().map(|file| file.with_file_name("workspace.json")),
        checked_site: Mutex::new(None),
        last_batch: Mutex::new(Vec::new()),
        highlighter: Mutex::new(Highlighter::new()),
        preview: Mutex::new(None),
        editing: Mutex::new(()),
        preview_files: Mutex::new(HashMap::new()),
        pick_proxy: Mutex::new(Some(proxy.clone())),
        port: Mutex::new(0),
    });
    let port = start_server(app.clone())?;
    let window = WindowBuilder::new()
        .with_title("blogshow")
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(720.0, 540.0))
        .build(&event_loop)
        .context("无法创建窗口")?;
    #[cfg(target_os = "macos")]
    let menu = edit_menu(proxy.clone())?;
    let url = format!("http://127.0.0.1:{port}/");
    let webview = WebViewBuilder::new()
        .with_url(&url)
        .with_navigation_handler(move |destination| {
            destination == url || destination.starts_with("about:")
        })
        .with_ipc_handler(move |message| {
            if message.body() == "saved-exit" {
                let _ = proxy.send_event(GuiEvent::Exit);
            }
        })
        .build(&window)
        .context("无法创建界面")?;

    event_loop.run(move |event, _, control_flow| {
        #[cfg(target_os = "macos")]
        let _keep_menu_alive = &menu;
        *control_flow = ControlFlow::Wait;
        if let Event::UserEvent(GuiEvent::PickFolder(tx)) = &event {
            let folder = rfd::FileDialog::new()
                .set_title("选择文件夹")
                .pick_folder();
            let _ = tx.send(folder);
        }
        if let Event::UserEvent(GuiEvent::RequestExit) | Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            // A native close may arrive before the debounce timer or during a PUT.
            if webview.evaluate_script("window.finishEditing ? window.finishEditing() : window.ipc.postMessage('saved-exit')").is_err() {
                *control_flow = ControlFlow::Exit;
            }
        }
        if let Event::UserEvent(GuiEvent::Exit) = event {
            app.preview.lock().expect("preview").take();
            *control_flow = ControlFlow::Exit;
        }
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
    host: String,
    client: bool,
    range: Option<String>,
    method: String,
    target: String,
    body: Vec<u8>,
}

fn handle(mut stream: TcpStream, app: &App) -> Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let incoming = read_incoming(&mut stream)?;
    let path = incoming.target.split('?').next().unwrap_or("/");
    // Only the embedded client can issue writes from a browser. Cross-origin
    // requests with a custom header need a preflight, which we never allow.
    if incoming.host != format!("127.0.0.1:{}", app.port.lock().expect("port"))
        || (path.starts_with("/api/") && !incoming.client)
    {
        return write_response(
            &mut stream,
            Response::json(403, json!({"ok": false, "error":"请从 blogshow 窗口操作"})),
        );
    }
    if matches!(incoming.method.as_str(), "GET" | "HEAD") && path.starts_with("/files/") {
        let key = decode_percent(&path["/files/".len()..]);
        let file = app.preview_files.lock().expect("files").get(&key).cloned();
        if let Some(file) = file.filter(|file| assets::available(app, file)) {
            return send_file(stream, &file, &incoming.method, incoming.range.as_deref());
        }
        return write_response(
            &mut stream,
            Response::json(404, json!({"ok":false,"error":"找不到媒体文件"})),
        );
    }
    let result = dispatch(
        app,
        &incoming.method,
        path,
        &incoming.target,
        &incoming.body,
    );
    match result {
        Ok(response) => write_response(&mut stream, response),
        Err(err) if err.is::<EditConflict>() => write_response(
            &mut stream,
            Response::json(
                409,
                json!({
                    "ok": false, "error": err.to_string(),
                    "disk_revision": err.downcast_ref::<EditConflict>().and_then(|e| e.observed.as_deref())
                }),
            ),
        ),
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
}

impl Response {
    fn script(bytes: &[u8]) -> Self {
        Self::Bytes(bytes.to_vec(), "text/javascript; charset=utf-8")
    }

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
    };
    let reason = if status == 200 { "OK" } else { "Error" };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)?;
    Ok(())
}

fn dispatch(app: &App, method: &str, path: &str, target: &str, body: &[u8]) -> Result<Response> {
    let _edit = (method != "GET"
        && !matches!(
            path,
            "/api/preview" | "/api/pick-folder" | "/api/assets/usage"
        ))
    .then(|| app.editing.lock().expect("editing"));
    // Hold the lock across both the version check and the write, including
    // any backup or rollback. Other running copies use the same lock.
    let _writer = match (method, path) {
        ("PUT" | "DELETE", "/api/doc")
        | (
            "POST",
            "/api/batch"
            | "/api/batch/undo"
            | "/api/history"
            | "/api/history/restore"
            | "/api/restore"
            | "/api/copy"
            | "/api/new"
            | "/api/upload",
        ) => changes::write_lock(app)?,
        _ => None,
    };
    match (method, path) {
        ("GET", "/") => Ok(Response::Html(PAGE)),
        ("GET", "/theme.css") => Ok(Response::Css(theme_css(app))),
        ("GET", "/gui.css") => Ok(Response::Css(include_bytes!("gui.css").to_vec())),
        ("GET", "/gui_find.css") => Ok(Response::Css(include_bytes!("gui_find.css").to_vec())),
        ("GET", "/gui_review.css") => Ok(Response::Css(include_bytes!("gui_review.css").to_vec())),
        ("GET", "/gui_assets.css") => Ok(Response::Css(include_bytes!("gui_assets.css").to_vec())),
        ("GET", "/gui_viewer.css") => Ok(Response::Css(include_bytes!("gui_viewer.css").to_vec())),
        ("GET", "/gui_links.css") => Ok(Response::Css(include_bytes!("gui_links.css").to_vec())),
        ("GET", "/gui_batch.css") => Ok(Response::Css(include_bytes!("gui_batch.css").to_vec())),
        ("GET", "/gui_switcher.css") => {
            Ok(Response::Css(include_bytes!("gui_switcher.css").to_vec()))
        }
        ("GET", "/gui.js") => Ok(Response::script(include_bytes!("gui.js"))),
        ("GET", "/gui_search.js") => Ok(Response::script(include_bytes!("gui_search.js"))),
        ("GET", "/gui_navigation.js") => Ok(Response::script(include_bytes!("gui_navigation.js"))),
        ("GET", "/gui_find.js") => Ok(Response::script(include_bytes!("gui_find.js"))),
        ("GET", "/gui_typing.js") => Ok(Response::script(include_bytes!("gui_typing.js"))),
        ("GET", "/gui_assets.js") => Ok(Response::script(include_bytes!("gui_assets.js"))),
        ("GET", "/gui_viewer.js") => Ok(Response::script(include_bytes!("gui_viewer.js"))),
        ("GET", "/gui_diff.js") => Ok(Response::script(include_bytes!("gui_diff.js"))),
        ("GET", "/gui_review.js") => Ok(Response::script(include_bytes!("gui_review.js"))),
        ("GET", "/gui_links.js") => Ok(Response::script(include_bytes!("gui_links.js"))),
        ("GET", "/gui_batch.js") => Ok(Response::script(include_bytes!("gui_batch.js"))),
        ("GET", "/gui_switcher.js") => Ok(Response::script(include_bytes!("gui_switcher.js"))),
        ("GET", "/gui_changes.js") => Ok(Response::script(include_bytes!("gui_changes.js"))),
        ("GET", "/coast.svg") => Ok(Response::Bytes(
            crate::theme::sample_svg().as_bytes().to_vec(),
            "image/svg+xml",
        )),
        ("GET", "/api/session") => Ok(Response::json(200, session_json(app)?)),
        ("GET", "/api/changes") => {
            let mut changes = changes::list(app)?;
            changes["shelf"] = shelf::read(app).unwrap_or_default();
            Ok(Response::json(200, changes))
        }
        ("POST", "/api/shelf") => Ok(Response::json(200, shelf::update(app, body)?)),
        ("GET", "/api/assets") => Ok(Response::json(200, assets::list(app)?)),
        ("POST", "/api/assets/usage") => Ok(Response::json(200, assets::usage(app, body)?)),
        ("GET", "/api/links") => Ok(Response::json(200, links::list(app)?)),
        ("POST", "/api/batch") => Ok(Response::json(200, batch::apply(app, body)?)),
        ("POST", "/api/batch/undo") => Ok(Response::json(200, batch::undo(app, body)?)),
        ("GET", "/api/history") => {
            let rel = query_one(target, "path");
            let id = query_one(target, "id");
            let result = if id.is_empty() {
                history::list(app, &rel)?
            } else {
                history::read(app, &rel, &id)?
            };
            Ok(Response::json(200, result))
        }
        ("POST", "/api/history") => {
            let value = json_body(body)?;
            let rel = text(&value, "path");
            let path = inside(&require_root(app)?, &rel)?;
            check_revision(&path, &text(&value, "revision"))?;
            history::checkpoint(app, &path, true)?;
            Ok(Response::json(200, history::list(app, &rel)?))
        }
        ("POST", "/api/history/restore") => Ok(Response::json(200, history::restore(app, body)?)),
        ("PUT", "/api/workspace") => {
            remember_workspace(app, body)?;
            Ok(Response::json(200, json!({"ok":true})))
        }
        ("GET", "/api/doc") => {
            let rel = query_one(target, "path");
            Ok(Response::json(200, doc_json(app, &rel)?))
        }
        ("PUT", "/api/doc") => Ok(Response::json(200, save_from_json(app, body)?)),
        ("DELETE", "/api/doc") => {
            let id = trash::delete(
                app,
                &query_one(target, "path"),
                &query_one(target, "revision"),
            )?;
            Ok(Response::json(200, json!({"ok": true, "id": id})))
        }
        ("POST", "/api/copy") => {
            let root = require_root(app)?;
            let mut draft: MarkdownDraft = serde_json::from_slice(body)?;
            draft.draft = true;
            draft.nav = false;
            let path = create_draft(&root, &draft)?;
            Ok(Response::json(
                200,
                json!({"ok":true,"path": relative(&root,&path)}),
            ))
        }
        ("GET", "/api/trash") => Ok(Response::json(200, trash::list(app)?)),
        ("POST", "/api/restore") => Ok(Response::json(200, trash::restore(app, body)?)),
        ("POST", "/api/new") => Ok(Response::json(200, create_doc(app, body)?)),
        ("POST", "/api/preview") => Ok(Response::json(200, preview_html(app, body)?)),
        ("POST", "/api/outline") => {
            let markdown = text(&json_body(body)?, "body");
            let headings = crate::markdown::outline(&markdown);
            Ok(Response::json(200, json!({"ok":true, "headings":headings})))
        }
        ("POST", "/api/upload") => {
            let name = query_one(target, "name");
            Ok(Response::json(200, upload::save(app, &name, body)?))
        }
        ("POST", "/api/preview-site") => {
            let url = preview_url(app, &text(&json_body(body)?, "path"))?;
            open_browser(&url)?;
            Ok(Response::json(200, json!({"ok":true, "url":url})))
        }
        ("POST", "/api/preflight") => Ok(Response::json(200, check_site(app)?)),
        ("POST", "/api/publish") => Ok(Response::json(200, publish(app, body)?)),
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
            switch_root(app, None);
            clear_last_root();
            if let Some(file) = &app.workspace_file {
                let _ = fs::remove_file(file);
            }
            Ok(Response::json(200, json!({"ok": true})))
        }
        _ => Ok(Response::json(
            404,
            json!({"ok": false, "error": "没有这个功能"}),
        )),
    }
}

// Save only view settings and offsets outside the blog, never the text or
// search history. A different library must not inherit the last open path.
#[derive(serde::Deserialize, serde::Serialize)]
struct Workspace {
    path: String,
    revision: String,
    start: u32,
    top: f64,
    preview: f64,
    mode: String,
    split: u8,
    sync: bool,
    phone: bool,
}

fn remember_workspace(app: &App, body: &[u8]) -> Result<()> {
    let Some(file) = &app.workspace_file else {
        return Ok(());
    };
    let root = require_root(app)?;
    let state: Workspace = serde_json::from_slice(body)?;
    let dir = file.parent().context("无法定位工作区设置目录")?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(temp.as_file_mut(), &(root, state))?;
    temp.persist(file)?;
    Ok(())
}

fn last_workspace(app: &App, root: &Path) -> Option<Workspace> {
    let bytes = fs::read(app.workspace_file.as_ref()?).ok()?;
    let (last, state): (PathBuf, Workspace) = serde_json::from_slice(&bytes).ok()?;
    (last == root).then_some(state)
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
        "workspace": last_workspace(app, &root),
        "shelf": shelf::read(app).unwrap_or_default(),
        "posts": posts.iter().map(|doc| list_item(&root, doc)).collect::<Result<Vec<_>>>()?,
        "pages": pages.iter().map(|doc| list_item(&root, doc)).collect::<Result<Vec<_>>>()?,
    }))
}

fn list_item(root: &Path, doc: &Document) -> Result<Value> {
    Ok(json!({
        "path": relative(root, &doc.source_path),
        "revision": revision(&doc.source_path)?,
        "body": doc.body,
        "title": doc.title,
        "date": doc.date.format("%Y-%m-%d").to_string(),
        "category": doc.category,
        "tags": doc.tags,
        "summary": doc.summary,
        "draft": doc.draft,
    }))
}

fn doc_json(app: &App, rel: &str) -> Result<Value> {
    let root = require_root(app)?;
    let path = inside(&root, rel)?;
    let version = revision(&path)?;
    let doc = load_document(&root, &load_config(&root)?, &path)?;
    check_revision(&path, &version)?;
    Ok(json!({
        "ok": true,
        "path": relative(&root, &doc.source_path),
        "title": doc.title,
        "date": doc.date.format("%Y-%m-%d").to_string(),
        "category": doc.category,
        "tags": doc.tags,
        "draft": doc.draft,
        "revision": version,
        "summary": doc.summary_raw,
        "excerpt": doc.summary,
        "cover": doc.cover_raw,
        "body": doc.body,
        "slug": doc.slug,
        "is_page": doc.kind == DocKind::Page,
        "nav": doc.nav,
    }))
}

fn revision(path: &Path) -> Result<String> {
    let meta = fs::metadata(path).context("文件已被移动或删除")?;
    let time = meta
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    Ok(format!("{}-{time}", meta.len()))
}

#[derive(Debug)]
struct EditConflict {
    observed: Option<String>,
}

impl std::fmt::Display for EditConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("原文件已在其他地方修改或移动。为保留两个版本，可以把当前内容另存为一篇草稿。")
    }
}

impl std::error::Error for EditConflict {}

fn check_revision(path: &Path, expected: &str) -> Result<()> {
    let observed = match revision(path) {
        Ok(version) if version == expected => return Ok(()),
        Ok(version) => Some(version),
        Err(_) if !path.try_exists()? => None,
        Err(error) => return Err(error),
    };
    Err(EditConflict { observed }.into())
}

fn save_from_json(app: &App, body: &[u8]) -> Result<Value> {
    #[derive(serde::Deserialize)]
    struct Edit {
        path: String,
        revision: String,
        #[serde(flatten)]
        draft: MarkdownDraft,
    }
    let root = require_root(app)?;
    let mut edit: Edit = serde_json::from_slice(body).context("文稿信息不完整")?;
    let path = inside(&root, &edit.path)?;
    let config = load_config(&root)?;
    check_revision(&path, &edit.revision)?;
    edit.draft.is_page = load_document(&root, &config, &path)?.kind == DocKind::Page;
    // A failed backup must not disable saving. Check again in case an external
    // editor changed the source while the snapshot was being written.
    let warning = history::checkpoint(app, &path, false)
        .err()
        .map(|e| e.to_string());
    check_revision(&path, &edit.revision)?;
    save_document(&path, &edit.draft)?;
    let doc = load_document(&root, &config, &path)?;
    let item = list_item(&root, &doc)?;
    Ok(json!({"ok":true, "revision":item["revision"], "item":item, "history_warning":warning}))
}

fn create_doc(app: &App, body: &[u8]) -> Result<Value> {
    let root = require_root(app)?;
    let value = json_body(body)?;
    let page = value
        .get("page")
        .and_then(|flag| flag.as_bool())
        .unwrap_or(false);
    let path = new_document(&root, &text(&value, "title"), page, None)?;
    Ok(json!({"ok": true, "path": relative(&root, &path)}))
}

fn preview_html(app: &App, body: &[u8]) -> Result<Value> {
    let root = require_root(app)?;
    let value = json_body(body)?;
    let rel = text(&value, "path");
    let source = inside(&root, &rel)?;
    let source_dir = source.parent().unwrap_or(root.as_path()).to_path_buf();
    let slug = text(&value, "slug");
    let slug = if slug.is_empty() {
        "post".to_string()
    } else {
        slug
    };
    let markdown = text(&value, "body");
    let mut warnings = Vec::new();
    let mut copies = Vec::new();
    let config = load_config(&root)?;
    let html = {
        let highlighter = app.highlighter.lock().expect("highlighter");
        let rendered = render_preview(&markdown, &highlighter);
        let mut session = MediaSession {
            root: root.as_path(),
            source_dir: &source_dir,
            slug: &slug,
            base_url: &config.base_url,
            preview_prefix: Some("/files/"),
            media_dir: &config.media_dir,
            static_dir: &config.static_dir,
            warnings: &mut warnings,
            copies: &mut copies,
        };
        session.rewrite_html(&rendered)
    };
    let mut files = app.preview_files.lock().expect("preview files");
    if current_root(app).as_ref() != Some(&root) {
        bail!("文库已切换");
    }
    let root = root.canonicalize()?;
    for CopiedFile { from, to_rel } in copies {
        if !from.canonicalize()?.starts_with(&root) {
            continue;
        }
        files.insert(to_rel.to_string_lossy().replace('\\', "/"), from);
    }
    Ok(json!({"ok":true,"html":html,"warnings":warnings}))
}

fn preview_url(app: &App, rel: &str) -> Result<String> {
    let root = require_root(app)?;
    let href = (!rel.is_empty())
        .then(|| links::preview_href(app, rel))
        .transpose()?;
    let mut preview = app.preview.lock().expect("preview");
    if let Some(server) = preview.as_ref().filter(|server| server.root() == root) {
        server.refresh()?;
    } else {
        *preview = Some(start_preview(&root, true)?);
    }
    let mut url = url::Url::parse(&preview.as_ref().expect("preview started").url())?;
    if let Some(href) = href {
        // Only use the generated route. Never open an arbitrary URL from the editor.
        url.set_path(&href);
    }
    Ok(url.into())
}

fn check_site(app: &App) -> Result<Value> {
    let root = require_root(app)?;
    app.checked_site.lock().expect("checked site").take();
    let stamp = crate::server::signature(&root);
    let mut report = preflight::check(app)?;
    let config = load_config(&root)?;
    if stamp != crate::server::signature(&root) {
        bail!("检查期间博客文件发生了变化，请重新检查。");
    }
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos()
        .to_string();
    report["check_id"] = json!(id);
    report["url"] = json!(config.site_url);
    report["branch"] = json!(config.branch);
    report["repository"] = json!(config.repository);
    *app.checked_site.lock().expect("checked site") = Some((id, stamp));
    Ok(report)
}

fn publish(app: &App, body: &[u8]) -> Result<Value> {
    let root = require_root(app)?;
    let id = text(&json_body(body)?, "check_id");
    let checked = app.checked_site.lock().expect("checked site").take();
    if !checked
        .is_some_and(|(token, stamp)| token == id && stamp == crate::server::signature(&root))
    {
        bail!("发布前检查已失效，请重新检查博客内容和发布目标。");
    }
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
        "avatar": config.avatar,
        "cname": config.cname,
        "per_page": if config.per_page == usize::MAX { 0 } else {config.per_page},
        "builtin_theme": config.builtin_theme,
    }))
}

fn save_settings(app: &App, body: &[u8]) -> Result<()> {
    let root = require_root(app)?;
    let value = json_body(body)?;
    let path = root.join("blogshow.toml");
    let source = fs::read_to_string(&path).context("找不到 blogshow.toml")?;
    let mut doc = source.parse::<DocumentMut>().context("无法解析配置")?;
    for section in ["site", "build", "publish"] {
        if !doc.contains_key(section) {
            doc[section] = toml_edit::table();
        }
        if !doc[section].is_table_like() {
            bail!("配置中的 [{section}] 格式不正确");
        }
    }
    for (table, key) in [
        ("site", "title"),
        ("site", "subtitle"),
        ("site", "author"),
        ("site", "url"),
        ("site", "github"),
        ("site", "avatar"),
        ("site", "cname"),
        ("publish", "repository"),
        ("publish", "branch"),
    ] {
        if value.get(key).and_then(|item| item.as_str()).is_some() {
            doc[table][key] = toml_edit::value(text(&value, key));
        }
    }
    if let Some(per_page) = value.get("per_page").and_then(Value::as_u64) {
        doc["build"]["per_page"] = toml_edit::value(i64::try_from(per_page)?);
    }
    if let Some(builtin) = value.get("builtin_theme").and_then(Value::as_bool) {
        doc["build"]["builtin_theme"] = toml_edit::value(builtin);
    }
    let mut temp = tempfile::NamedTempFile::new_in(&root)?;
    temp.as_file()
        .set_permissions(fs::metadata(&path)?.permissions())?;
    temp.write_all(doc.to_string().as_bytes())?;
    temp.persist(path)?;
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

fn switch_root(app: &App, root: Option<PathBuf>) {
    app.checked_site.lock().expect("checked site").take();
    app.last_batch.lock().expect("last batch").clear();
    app.preview.lock().expect("preview").take();
    *app.root.lock().expect("root") = root;
    app.preview_files.lock().expect("preview files").clear();
}

fn open_blog(app: &App, body: &[u8]) -> Result<()> {
    let value = json_body(body)?;
    let path = PathBuf::from(text(&value, "path"));
    if !path.join("blogshow.toml").is_file() {
        bail!("这个文件夹里没有博客。请换一个已经创建过的目录，或先新建博客。");
    }
    let config = load_config(&path)?;
    for kind in [DocKind::Post, DocKind::Page] {
        load_documents(&path, &config, kind)?;
    }
    remember(&path);
    switch_root(app, Some(path));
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
    let mut message = format!(
        "已导入 {} 篇文章、{} 个媒体文件",
        report.imported, report.images
    );
    if report.skipped > 0 {
        message.push_str(&format!("，跳过 {} 篇已有文章", report.skipped));
    }
    if report.failed > 0 {
        message.push_str(&format!("。{} 篇下载失败，可重新导入", report.failed));
    }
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
    switch_root(app, Some(path.clone()));
    save_settings(app, body)?;
    remember(&path);
    Ok(())
}

fn theme_css(app: &App) -> Vec<u8> {
    if let Some(root) = current_root(app) {
        if let Ok(config) = load_config(&root) {
            if !config.builtin_theme {
                if let Ok(bytes) = fs::read(root.join(config.theme_dir).join("assets/style.css")) {
                    return bytes;
                }
            }
        }
    }
    embedded_style().as_bytes().to_vec()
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
    serde_json::from_slice(body).context("请求不是 JSON")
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
            if ch.is_control()
                || matches!(
                    ch,
                    '/' | '\\' | ':' | '<' | '>' | '#' | '?' | '"' | '\'' | '[' | ']' | '&' | '%'
                )
            {
                '-'
            } else {
                ch
            }
        })
        .collect();
    let cleaned = cleaned.trim_start_matches('.').to_string();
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

fn open_browser(url: &str) -> Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "rundll32"
    } else {
        "xdg-open"
    };
    let mut command = std::process::Command::new(program);
    if cfg!(target_os = "windows") {
        command.args(["url.dll,FileProtocolHandler", url]);
    } else {
        command.arg(url);
    }
    let mut process = command
        .spawn()
        .with_context(|| format!("浏览器无法启动，请手动访问 {url}"))?;
    thread::spawn(move || {
        let _ = process.wait();
    });
    Ok(())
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
    let mut host = String::new();
    let mut client = false;
    let mut range = None;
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
            if name.eq_ignore_ascii_case("host") {
                host = value.trim().to_string();
            } else if name.eq_ignore_ascii_case("x-blogshow") {
                client = value.trim() == "editor";
            } else if name.eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_string());
            } else if name.eq_ignore_ascii_case("content-length") {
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
    Ok(Incoming {
        method,
        target,
        body,
        host,
        client,
        range,
    })
}

#[cfg(test)]
#[path = "gui_tests.rs"]
mod tests;
