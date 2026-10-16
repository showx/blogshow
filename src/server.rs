use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use anyhow::{bail, Context, Result};

use crate::build::{build_site, print_report};
use crate::config::load_config;
use crate::util::{decode_percent, normalize_path};

pub fn serve_site(root: &Path, port: u16, drafts: bool) -> Result<()> {
    let root = root.to_path_buf();
    if !root.join("blogshow.toml").is_file() {
        bail!("这个文件夹还不是博客");
    }
    let config = load_config(&root)?;
    let output = config.output_dir(&root);
    let base = config.base_url.clone();
    print_report(&build_site(&root, drafts)?);

    let watch_root = root.clone();
    thread::spawn(move || watch_loop(watch_root, drafts));

    let listener = TcpListener::bind(("127.0.0.1", port))
        .with_context(|| format!("无法监听 127.0.0.1:{port}"))?;
    let preview = if base == "/" {
        format!("http://127.0.0.1:{port}/")
    } else {
        format!("http://127.0.0.1:{port}{}", base.trim_end_matches('/'))
    };
    println!("预览 {preview}");
    println!("修改文章、图片或主题后会自动重新生成。按 Ctrl-C 停止。");

    for connection in listener.incoming() {
        let Ok(stream) = connection else {
            continue;
        };
        let output = output.clone();
        let base = base.clone();
        thread::spawn(move || {
            if let Err(err) = handle(stream, &output, &base) {
                eprintln!("预览请求失败: {err}");
            }
        });
    }
    Ok(())
}

fn watch_loop(root: PathBuf, drafts: bool) {
    let mut previous = signature(&root);
    loop {
        thread::sleep(Duration::from_millis(800));
        let current = signature(&root);
        if current == previous {
            continue;
        }
        previous = current;
        thread::sleep(Duration::from_millis(200));
        match build_site(&root, drafts) {
            Ok(report) => {
                println!("已重新生成 {} 篇文章", report.posts);
                for warning in report.warnings {
                    eprintln!("注意: {warning}");
                }
            }
            Err(err) => eprintln!("重新生成失败: {err:#}"),
        }
    }
}

fn signature(root: &Path) -> String {
    let config = load_config(root).ok();
    let mut files = Vec::new();
    stamp(&root.join("blogshow.toml"), &mut files);
    if let Some(config) = config {
        for dir in [
            config.posts_dir,
            config.pages_dir,
            config.media_dir,
            config.static_dir,
            config.theme_dir,
        ] {
            collect_stamps(&root.join(dir), &mut files);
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
        if name.starts_with('.') {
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
        .map(|time| time.as_secs())
        .unwrap_or(0);
    out.push(format!("{}:{}:{}", path.display(), meta.len(), modified));
}

fn handle(stream: TcpStream, output: &Path, base: &str) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(8)))?;
    let mut reader = BufReader::new(stream);
    let (method, target, range) = read_request(&mut reader)?;
    let stream = reader.into_inner();
    if method != "GET" && method != "HEAD" {
        return respond(stream, 405, "text/plain; charset=utf-8", None, "只支持 GET");
    }
    let raw_path = target.split('?').next().unwrap_or("/");
    let decoded = decode_percent(raw_path);
    if base != "/" {
        let prefix = base.trim_end_matches('/');
        if decoded == "/" {
            let location = format!("{prefix}/");
            return redirect(stream, &location);
        }
        if decoded != prefix && !decoded.starts_with(&format!("{prefix}/")) {
            return not_found(stream, output);
        }
    }
    let relative = strip_base(&decoded, base);
    let relative = relative.trim_start_matches('/');
    if relative.split('/').any(|part| part == "..") {
        return respond(stream, 403, "text/plain; charset=utf-8", None, "路径不允许");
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
        return respond(stream, 403, "text/plain; charset=utf-8", None, "路径不允许");
    }
    if !normalized.is_file() {
        return not_found(stream, output);
    }
    send_file(stream, &normalized, &method, range.as_deref())
}

fn strip_base<'a>(path: &'a str, base: &str) -> &'a str {
    if base == "/" {
        return path;
    }
    let prefix = base.trim_end_matches('/');
    path.strip_prefix(prefix).unwrap_or(path)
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

fn not_found(mut stream: TcpStream, output: &Path) -> Result<()> {
    let page = output.join("404.html");
    if page.is_file() {
        let body = fs::read(&page)?;
        write_head(
            &mut stream,
            404,
            "text/html; charset=utf-8",
            body.len() as u64,
            None,
        )?;
        stream.write_all(&body)?;
        return Ok(());
    }
    respond(
        stream,
        404,
        "text/html; charset=utf-8",
        None,
        "找不到这一页",
    )
}

fn send_file(mut stream: TcpStream, path: &Path, method: &str, range: Option<&str>) -> Result<()> {
    let file_len = fs::metadata(path)?.len();
    let mime = mime_of(path);
    let mut file = File::open(path)?;
    if let Some(range) = range {
        match parse_range(range, file_len) {
            RangeHit::Full => {}
            RangeHit::Partial { start, end } => {
                let length = end - start + 1;
                file.seek(SeekFrom::Start(start))?;
                write_head(
                    &mut stream,
                    206,
                    mime,
                    length,
                    Some(&format!("bytes {start}-{end}/{file_len}")),
                )?;
                if method != "HEAD" {
                    let mut limited = file.take(length);
                    std::io::copy(&mut limited, &mut stream)?;
                }
                return Ok(());
            }
            RangeHit::Unsatisfiable => {
                let head = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{file_len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(head.as_bytes())?;
                return Ok(());
            }
        }
    }
    write_head(&mut stream, 200, mime, file_len, None)?;
    if method != "HEAD" {
        std::io::copy(&mut file, &mut stream)?;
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
        return RangeHit::Full;
    }
    RangeHit::Partial { start, end }
}

fn respond(
    mut stream: TcpStream,
    status: u16,
    mime: &str,
    _range: Option<&str>,
    body: &str,
) -> Result<()> {
    let bytes = body.as_bytes();
    write_head(&mut stream, status, mime, bytes.len() as u64, None)?;
    stream.write_all(bytes)?;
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
) -> Result<()> {
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        302 => "Found",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "OK",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {mime}\r\nContent-Length: {length}\r\nAccept-Ranges: bytes\r\nCache-Control: no-cache\r\nConnection: close\r\n"
    );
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
        "js" => "text/javascript; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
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
        _ => "application/octet-stream",
    }
}
