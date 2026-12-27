use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{bail, Context, Result};
use tempfile::TempDir;

use crate::build::{build_into, print_report, source_dirs};
use crate::config::load_config;
use crate::util::{decode_percent, normalize_path};

// Each successful generation owns its files. In-flight requests keep the old
// generation alive while the watcher prepares the next one.
struct Snapshot {
    output: TempDir,
    base: String,
    stamp: String,
}

struct Preview {
    root: PathBuf,
    origin: String,
    drafts: bool,
    snapshot: Mutex<Arc<Snapshot>>,
}

impl Preview {
    fn refresh(&self, failed: &mut Option<String>) -> Result<()> {
        let mut current = self.snapshot.lock().expect("preview");
        let stamp = signature(&self.root);
        if stamp == current.stamp || failed.as_ref() == Some(&stamp) {
            return Ok(());
        }
        // A broken template should not cause an endless stream of rebuilds.
        *failed = Some(stamp.clone());
        *current = Arc::new(generate(&self.root, &self.origin, self.drafts, stamp)?);
        *failed = None;
        Ok(())
    }
}

pub(crate) struct PreviewServer {
    preview: Arc<Preview>,
    stop: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<Result<()>>>,
}

impl PreviewServer {
    pub(crate) fn root(&self) -> &Path {
        &self.preview.root
    }

    pub(crate) fn url(&self) -> String {
        let snapshot = self.preview.snapshot.lock().expect("preview");
        format!("{}{}", self.preview.origin, snapshot.base)
    }

    pub(crate) fn refresh(&self) -> Result<()> {
        self.preview.refresh(&mut None)
    }
}

impl Drop for PreviewServer {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(crate) fn start_preview(root: &Path, drafts: bool) -> Result<PreviewServer> {
    start_on_port(root, 0, drafts)
}

pub fn serve_site(root: &Path, port: u16, drafts: bool) -> Result<()> {
    let mut server = start_on_port(root, port, drafts)?;
    println!("预览 {}", server.url());
    println!("修改文章、图片或主题后会自动重新生成。按 Ctrl-C 停止。");
    server
        .worker
        .take()
        .unwrap()
        .join()
        .map_err(|_| anyhow::anyhow!("预览服务意外停止"))?
}

fn start_on_port(root: &Path, port: u16, drafts: bool) -> Result<PreviewServer> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .with_context(|| format!("无法监听 127.0.0.1:{port}"))?;
    listener.set_nonblocking(true)?;
    let origin = format!("http://{}", listener.local_addr()?);
    let snapshot = generate(root, &origin, drafts, signature(root))?;
    let preview = Arc::new(Preview {
        root: root.to_owned(),
        origin,
        drafts,
        snapshot: Mutex::new(Arc::new(snapshot)),
    });
    let (stop, cancel) = mpsc::channel();
    let state = preview.clone();
    let worker = thread::Builder::new()
        .name("blogshow-preview".into())
        .spawn(move || listen(listener, state, cancel))?;
    Ok(PreviewServer {
        preview,
        stop,
        worker: Some(worker),
    })
}

fn generate(root: &Path, origin: &str, drafts: bool, stamp: String) -> Result<Snapshot> {
    if !root.join("blogshow.toml").is_file() {
        bail!("这个文件夹还不是博客");
    }
    let mut config = load_config(root)?;
    if config.base_url.chars().any(char::is_control) {
        bail!("站点地址包含无效字符");
    }
    config.origin = origin.to_owned();
    let output = tempfile::Builder::new()
        .prefix("blogshow-preview-")
        .tempdir()?;
    print_report(&build_into(root, drafts, &config, output.path())?);
    Ok(Snapshot {
        output,
        base: config.base_url,
        stamp,
    })
}

fn listen(listener: TcpListener, state: Arc<Preview>, cancel: mpsc::Receiver<()>) -> Result<()> {
    let mut check = Instant::now();
    let mut failed = None;
    loop {
        if cancel.try_recv().is_ok() {
            return Ok(());
        }
        if check.elapsed() >= Duration::from_millis(750) {
            if let Err(err) = state.refresh(&mut failed) {
                eprintln!("重新生成失败，保留上一个预览版本: {err:#}");
            }
            check = Instant::now();
        }
        match listener.accept() {
            Ok((stream, _)) => {
                let snapshot = state.snapshot.lock().expect("preview").clone();
                thread::spawn(move || {
                    if let Err(err) = handle(stream, snapshot.output.path(), &snapshot.base) {
                        eprintln!("预览请求失败: {err}");
                    }
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if cancel.recv_timeout(Duration::from_millis(25)).is_ok() {
                    return Ok(());
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.into()),
        }
    }
}

pub(crate) fn signature(root: &Path) -> String {
    let mut files = Vec::new();
    stamp(&root.join("blogshow.toml"), &mut files);
    if let Ok(dirs) = load_config(root).and_then(|config| source_dirs(root, &config)) {
        for dir in dirs {
            collect_stamps(&dir, &mut files);
        }
    }
    files.join("\n")
}

fn collect_stamps(dir: &Path, out: &mut Vec<String>) {
    if !dir.exists() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries = entries.flatten().collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            collect_stamps(&path, out);
        } else {
            stamp(&path, out);
        }
    }
}

fn stamp(path: &Path, out: &mut Vec<String>) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|time| time.as_nanos())
        .unwrap_or(0);
    out.push(format!("{}:{}:{}", path.display(), meta.len(), modified));
}

fn handle(stream: TcpStream, output: &Path, base: &str) -> Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(8)))?;
    let mut reader = BufReader::new(stream);
    let (method, target, range) = read_request(&mut reader)?;
    let stream = reader.into_inner();
    if method != "GET" && method != "HEAD" {
        return respond(
            stream,
            405,
            "text/plain; charset=utf-8",
            &method,
            "只支持 GET 和 HEAD",
        );
    }
    let raw_path = target.split('?').next().unwrap_or("/");
    let decoded = decode_percent(raw_path);
    let decoded_base = decode_percent(base);
    if base != "/" {
        if decoded == "/" || decoded == decoded_base.trim_end_matches('/') {
            return redirect(stream, base);
        }
        if !decoded.starts_with(&decoded_base) {
            return not_found(stream, output, &method);
        }
    }
    let relative = decoded.strip_prefix(&decoded_base).unwrap_or(&decoded);
    let relative = relative.trim_start_matches('/');
    if relative.split('/').any(|part| part == "..") {
        return respond(
            stream,
            403,
            "text/plain; charset=utf-8",
            &method,
            "路径不允许",
        );
    }
    let candidate = if relative.is_empty() {
        output.join("index.html")
    } else {
        output.join(relative)
    };
    let candidate = if candidate.is_dir() {
        candidate.join("index.html")
    } else {
        candidate
    };
    let output_root = normalize_path(output);
    let normalized = normalize_path(&candidate);
    if !normalized.starts_with(&output_root) {
        return respond(
            stream,
            403,
            "text/plain; charset=utf-8",
            &method,
            "路径不允许",
        );
    }
    if !normalized.is_file() {
        return not_found(stream, output, &method);
    }
    stream_file(stream, &normalized, &method, range.as_deref(), false)
}

fn read_request(reader: &mut BufReader<TcpStream>) -> Result<(String, String, Option<String>)> {
    let mut first = String::new();
    reader.read_line(&mut first)?;
    if first.is_empty() {
        bail!("空请求");
    }
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let mut range = None;
    let mut total = first.len();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        total += read;
        if total > 32 * 1024 {
            break;
        }
        if let Some(value) = line.split_once(':') {
            if value.0.eq_ignore_ascii_case("range") {
                range = Some(value.1.trim().trim_end_matches(['\r', '\n']).to_string());
            }
        }
    }
    Ok((method, target, range))
}

fn not_found(stream: TcpStream, output: &Path, method: &str) -> Result<()> {
    let body =
        fs::read_to_string(output.join("404.html")).unwrap_or_else(|_| "找不到这一页".into());
    respond(stream, 404, "text/html; charset=utf-8", method, &body)
}

// Attachments served on the editor's own origin must never execute scripts
// with permission to call the editing APIs. The site has a separate origin.
pub(crate) fn send_file(
    stream: TcpStream,
    path: &Path,
    method: &str,
    range: Option<&str>,
) -> Result<()> {
    stream_file(stream, path, method, range, true)
}

fn stream_file(
    mut stream: TcpStream,
    path: &Path,
    method: &str,
    range: Option<&str>,
    sandbox: bool,
) -> Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let hit = range.map_or(RangeHit::Full, |value| parse_range(value, len));
    let (status, length, content_range) = match hit {
        RangeHit::Full => (200, len, None),
        RangeHit::Partial { start, end } => {
            file.seek(SeekFrom::Start(start))?;
            (
                206,
                end - start + 1,
                Some(format!("bytes {start}-{end}/{len}")),
            )
        }
        RangeHit::Unsatisfiable => (416, 0, Some(format!("bytes */{len}"))),
    };
    write_head(
        &mut stream,
        status,
        mime_of(path),
        length,
        content_range.as_deref(),
        sandbox,
    )?;
    if method != "HEAD" && length > 0 {
        std::io::copy(&mut file.take(length), &mut stream)?;
    }
    Ok(())
}

enum RangeHit {
    Full,
    Partial { start: u64, end: u64 },
    Unsatisfiable,
}

fn parse_range(header: &str, len: u64) -> RangeHit {
    if len == 0 {
        return RangeHit::Unsatisfiable;
    }
    let Some(rest) = header.trim().strip_prefix("bytes=") else {
        return RangeHit::Full;
    };
    if rest.contains(',') {
        return RangeHit::Full;
    }
    let Some((start, end)) = rest.split_once('-') else {
        return RangeHit::Full;
    };
    if start.is_empty() {
        let Ok(suffix) = end.parse::<u64>() else {
            return RangeHit::Full;
        };
        if suffix == 0 {
            return RangeHit::Unsatisfiable;
        }
        let suffix = suffix.min(len);
        return RangeHit::Partial {
            start: len - suffix,
            end: len - 1,
        };
    }
    let Ok(start) = start.parse::<u64>() else {
        return RangeHit::Full;
    };
    if start >= len {
        return RangeHit::Unsatisfiable;
    }
    let end = if end.is_empty() {
        len - 1
    } else {
        match end.parse::<u64>() {
            Ok(end) => end.min(len - 1),
            Err(_) => return RangeHit::Full,
        }
    };
    if end < start {
        return RangeHit::Unsatisfiable;
    }
    RangeHit::Partial { start, end }
}

fn respond(mut stream: TcpStream, status: u16, mime: &str, method: &str, body: &str) -> Result<()> {
    let bytes = body.as_bytes();
    write_head(&mut stream, status, mime, bytes.len() as u64, None, false)?;
    if method != "HEAD" {
        stream.write_all(bytes)?;
    }
    Ok(())
}

fn redirect(mut stream: TcpStream, location: &str) -> Result<()> {
    let head = format!(
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(head.as_bytes())?;
    Ok(())
}

fn write_head(
    stream: &mut TcpStream,
    status: u16,
    mime: &str,
    length: u64,
    content_range: Option<&str>,
    sandbox: bool,
) -> Result<()> {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        302 => "Found",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        416 => "Range Not Satisfiable",
        _ => "OK",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {mime}\r\nContent-Length: {length}\r\nAccept-Ranges: bytes\r\nCache-Control: no-cache\r\nConnection: close\r\n"
    );
    if sandbox {
        head.push_str("Content-Security-Policy: sandbox; script-src 'none'\r\nX-Content-Type-Options: nosniff\r\n");
    }
    if let Some(range) = content_range {
        head.push_str(&format!("Content-Range: {range}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    Ok(())
}

fn mime_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "ogg" | "ogv" => "video/ogg",
        "mov" => "video/quicktime",
        "m4v" => "video/x-m4v",
        "mp3" => "audio/mpeg",
        "ico" => "image/x-icon",
        "txt" | "md" => "text/plain; charset=utf-8",
        "json" => "application/json",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_site;

    #[test]
    fn preview_is_isolated_refreshable_and_stops_on_drop() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let config = root.join("blogshow.toml");
        fs::write(&config, "[site]\nurl = 'https://example.org/notes'")?;
        fs::create_dir(root.join("posts"))?;
        fs::create_dir(root.join("media"))?;
        fs::write(root.join("media/mv.mp4"), b"abcde")?;
        fs::write(
            root.join("posts/work.md"),
            "---\ntitle: 未发布\ndraft: true\n---\n![片段](../media/mv.mp4)",
        )?;

        let preview = start_preview(root, true)?;
        let origin = preview.preview.origin.clone();
        let addr = origin.trim_start_matches("http://");
        assert_eq!(preview.url(), format!("{origin}/notes/"));
        let port = addr.parse::<std::net::SocketAddr>()?.port();
        assert!(start_on_port(root, port, false).is_err());
        assert!(!root.join("public").exists());
        let read = || {
            ureq::get(&preview.url())
                .call()?
                .into_string()
                .map_err(anyhow::Error::from)
        };
        assert!(read()?.contains("未发布"));
        let response = ureq::get(&format!("{}media/mv.mp4", preview.url()))
            .set("Range", "bytes=1-3")
            .call()?;
        assert_eq!(response.status(), 206);
        assert_eq!(response.header("Content-Range"), Some("bytes 1-3/5"));
        assert_eq!(response.into_string()?, "bcd");

        build_site(root, false)?;
        let live = fs::read_to_string(root.join("public/index.html"))?;
        assert!(!live.contains("未发布"));
        assert!(!root.join("public/media/mv.mp4").exists());
        fs::write(&config, "invalid TOML")?;
        assert!(start_preview(root, true).is_err());
        assert!(preview.refresh().is_err());
        assert!(read()?.contains("未发布"));
        fs::write(&config, "[site]\nurl = 'https://example.org/other'")?;
        preview.refresh()?;
        assert_eq!(preview.url(), format!("{origin}/other/"));
        assert!(read()?.contains("未发布"));
        let source = root.join("posts/work.md");
        fs::write(
            &source,
            fs::read_to_string(&source)?.replace("未发布", "编辑中"),
        )?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while !read()?.contains("编辑中") {
            assert!(Instant::now() < deadline, "预览没有自动更新");
            thread::sleep(Duration::from_millis(60));
        }
        assert_eq!(fs::read_to_string(root.join("public/index.html"))?, live);

        let second = start_preview(root, false)?;
        assert_ne!(preview.url(), second.url());
        drop(preview);
        assert!(TcpStream::connect(addr).is_err());
        assert!(!ureq::get(&second.url())
            .call()?
            .into_string()?
            .contains("编辑中"));
        Ok(())
    }

    #[test]
    fn range_handles_empty_and_reversed_segments() {
        for request in ["bytes=-0", "bytes=5-", "bytes=3-1"] {
            assert!(matches!(parse_range(request, 5), RangeHit::Unsatisfiable));
        }
        assert!(matches!(
            parse_range("bytes=-2", 5),
            RangeHit::Partial { start: 3, end: 4 }
        ));
    }
}
