use super::*;
use crate::util::encode_segment;
use std::io::ErrorKind;
use tempfile::NamedTempFile;

pub(super) fn markdown(rel: &str) -> String {
    with_caption(rel, rel)
}

fn with_caption(rel: &str, name: &str) -> String {
    let encoded = rel
        .split('/')
        .map(encode_segment)
        .collect::<Vec<_>>()
        .join("/");
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("媒体");
    let mut alt = String::new();
    for ch in stem.chars() {
        if "\\[]<>!*_`&~".contains(ch) {
            alt.push('\\');
        }
        alt.push(ch);
    }
    format!("\n![{alt}](</{encoded}>)\n")
}

// Compare in chunks rather than loading a second large video into memory.
fn matches_file(app: &App, path: &Path, body: &[u8]) -> Result<bool> {
    if !assets::available(app, path) {
        return Ok(false);
    }
    let mut file = fs::File::open(path)?;
    if file.metadata()?.len() != body.len() as u64 {
        return Ok(false);
    }
    let mut buffer = [0u8; 32 * 1024];
    for chunk in body.chunks(buffer.len()) {
        let block = &mut buffer[..chunk.len()];
        file.read_exact(block)?;
        if block != chunk {
            return Ok(false);
        }
    }
    Ok(file.read(&mut buffer[..1])? == 0 && assets::available(app, path))
}

fn store(app: &App, dir: &Path, name: &str, body: &[u8]) -> Result<(PathBuf, bool)> {
    let requested = dir.join(name);
    let stem = requested
        .file_stem()
        .and_then(|s| s.to_str())
        .context("文件名无效")?;
    let ext = requested
        .extension()
        .and_then(|s| s.to_str())
        .context("文件类型无效")?;
    let mut files = Vec::new();
    assets::collect(dir, &mut files)?;
    files.retain(|(_, path, size)| {
        *size == body.len() as u64
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(ext))
    });
    // Prefer the exact requested path, then a deterministic existing copy.
    files.sort_by(|a, b| {
        (a.1 != requested)
            .cmp(&(b.1 != requested))
            .then_with(|| a.1.cmp(&b.1))
    });
    for (_, path, _) in files {
        if matches_file(app, &path, body)? {
            return Ok((path, true));
        }
    }

    // Write beside the final path and publish without replacing any entry,
    // including dangling symlinks or a file created during the upload.
    let mut pending = NamedTempFile::new_in(dir)?;
    pending.write_all(body)?;
    pending.as_file().sync_all()?;
    let mut path = requested.clone();
    let mut index = 2;
    loop {
        match pending.persist_noclobber(&path) {
            Ok(_) => return Ok((path, false)),
            // Directory collisions may be reported as permission errors.
            Err(error)
                if error.error.kind() == ErrorKind::AlreadyExists
                    || path.symlink_metadata().is_ok_and(|meta| !meta.is_file()) =>
            {
                pending = error.file;
                if matches_file(app, &path, body)? {
                    return Ok((path, true));
                }
            }
            Err(error) => return Err(error.error.into()),
        }
        path = dir.join(format!("{stem}-{index}.{ext}"));
        index += 1;
    }
}

pub(super) fn save(app: &App, name: &str, body: &[u8]) -> Result<Value> {
    let root = require_root(app)?;
    if body.is_empty() {
        bail!("没有收到文件");
    }
    if body.len() > 80 * 1024 * 1024 {
        bail!("文件超过 80MB。更大的视频请先放到对象存储，再用外链。");
    }
    let name = safe_filename(name);
    if !(is_image_src(&name) || is_video_src(&name)) {
        bail!("请选择图片或视频文件");
    }
    let config = load_config(&root)?;
    crate::build::source_dirs(&root, &config)?;
    let dir = inside(&root, &config.media_dir)?;
    for part in dir.strip_prefix(&root)? {
        let part = part.to_string_lossy();
        if part.starts_with('.') || part.contains('\\') || part.contains(char::is_control) {
            bail!("媒体目录不能使用隐藏目录或特殊路径");
        }
    }
    fs::create_dir_all(&dir)?;
    if !dir.canonicalize()?.starts_with(root.canonicalize()?) {
        bail!("媒体目录不在博客文件夹内");
    }
    let (path, reused) = store(app, &dir, &name, body)?;
    let rel = relative(&root, &path);
    Ok(json!({
        "ok":true, "path":rel, "reused":reused, "markdown":with_caption(&rel, &name)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::tests::test_blog;

    #[test]
    fn reuses_nested_media_with_the_supplied_caption_and_safe_url() -> Result<()> {
        let (temp, app) = test_blog()?;
        let root = temp.path();
        fs::write(
            root.join("blogshow.toml"),
            "[build]\nmedia_dir='images/archive'\n",
        )?;
        let rel = "images/archive/海边 #1/之前 [1]&100%.PNG";
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, b"image")?;
        let reused = save(&app, "帆船 *图*.png", b"image")?;
        assert_eq!(reused["path"], rel);
        assert_eq!(reused["reused"], true);
        assert!(text(&reused, "markdown").contains(r"![帆船 \*图\*]"));
        assert!(!root.join("images/archive/帆船 *图*.png").exists());
        let mut doc = doc_json(&app, "pages/about.md")?;
        doc["body"] = reused["markdown"].clone();
        let preview = preview_html(&app, &serde_json::to_vec(&doc)?)?;
        assert_eq!(preview["warnings"], json!([]));
        assert_eq!(app.preview_files.lock().unwrap()[rel], path);
        Ok(())
    }

    #[test]
    fn compares_all_bytes_and_keeps_extensions_and_existing_files() -> Result<()> {
        let (temp, app) = test_blog()?;
        let mut body = vec![42; 65537];
        let first = save(&app, "clip.mp4", &body)?;
        assert_eq!(first["reused"], false);
        assert_eq!(first["path"], "media/clip.mp4");
        *body.last_mut().unwrap() = 43;
        let second = save(&app, "clip.mp4", &body)?;
        assert_eq!(second["path"], "media/clip-2.mp4");
        assert_eq!(second["reused"], false);
        assert_eq!(fs::read(temp.path().join("media/clip.mp4"))?[65536], 42);
        let again = save(&app, "paste.MP4", &body)?;
        assert_eq!(again["path"], second["path"]);
        assert_eq!(again["reused"], true);
        assert_eq!(save(&app, "clip.webm", &body)?["reused"], false);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn skips_hidden_files_and_linked_or_occupied_paths() -> Result<()> {
        use std::os::unix::fs::symlink;
        let (temp, app) = test_blog()?;
        let root = temp.path();
        let dir = root.join("media");
        let outside = tempfile::tempdir()?;
        fs::write(outside.path().join("external.jpg"), b"hello")?;
        fs::create_dir_all(dir.join(".hidden"))?;
        fs::write(dir.join(".hidden/image.jpg"), b"hello")?;
        symlink(outside.path(), dir.join("linked"))?;
        symlink(outside.path().join("external.jpg"), dir.join("photo.jpg"))?;
        symlink(outside.path().join("missing.jpg"), dir.join("photo-2.jpg"))?;
        fs::create_dir(dir.join("photo-3.jpg"))?;
        let result = save(&app, "../.photo.jpg", b"hello")?;
        assert_eq!(result["path"], "media/photo-4.jpg");
        assert_eq!(result["reused"], false);
        assert!(!outside.path().join("missing.jpg").exists());
        assert!(dir.join("photo.jpg").is_symlink());
        for media in ["media/linked", "media/.private"] {
            fs::write(
                root.join("blogshow.toml"),
                format!("[build]\nmedia_dir='{media}'\n"),
            )?;
            assert!(save(&app, "new.jpg", b"new").is_err());
            assert!(!root.join(media).join("new.jpg").exists());
        }
        Ok(())
    }
}
