use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tempfile::NamedTempFile;

const RECENT_LIMIT: usize = 20;

// Only local document paths are kept here, grouped by the canonical blog root.
#[derive(Clone, Default, Deserialize, PartialEq, Serialize)]
struct Shelf {
    starred: Vec<String>,
    recent: Vec<String>,
}

impl Shelf {
    fn response(&self) -> Value {
        json!({"ok":true, "starred":self.starred, "recent":self.recent})
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Visit,
    Star,
    Unstar,
    Clear,
}

#[derive(Deserialize)]
struct Request {
    root: String,
    op: Operation,
    path: Option<String>,
}

fn directory(app: &App) -> Result<Option<&Path>> {
    let dir = app.workspace_file.as_deref().and_then(Path::parent);
    if dir.is_some_and(Path::is_symlink) {
        bail!("本地文库记录目录不能是符号链接");
    }
    Ok(dir)
}

fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => bail!("文库记录需要使用普通文件：{}", path.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn load(file: &Path) -> Result<BTreeMap<PathBuf, Shelf>> {
    if !exists(file)? {
        return Ok(BTreeMap::new());
    }
    serde_json::from_slice(&fs::read(file)?).context("无法读取本地星标和最近记录，原文件已保留")
}

pub(super) fn read(app: &App) -> Result<Value> {
    let (Some(root), Some(dir)) = (current_root(app), directory(app)?) else {
        return Ok(Shelf::default().response());
    };
    let mut shelves = load(&dir.join("shelf.json"))?;
    Ok(shelves
        .remove(&root.canonicalize()?)
        .unwrap_or_default()
        .response())
}

pub(super) fn update(app: &App, body: &[u8]) -> Result<Value> {
    let request: Request = serde_json::from_slice(body).context("文库记录请求无效")?;
    let root = require_root(app)?;
    if request.root != root.to_string_lossy() {
        bail!("文库已切换，请重新打开文稿");
    }
    let dir = directory(app)?.context("无法定位本地文库记录目录")?;
    fs::create_dir_all(dir)?;
    // Lock a stable sibling across the full read-modify-write. The JSON
    // file itself is replaced on each write and cannot serve as the lock.
    let lock_path = dir.join("shelf.lock");
    exists(&lock_path)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    lock.lock()?;
    let file = dir.join("shelf.json");
    let mut shelves = load(&file)?;
    let key = root.canonicalize()?;
    let mut state = shelves.get(&key).cloned().unwrap_or_default();
    if matches!(request.op, Operation::Clear) {
        state.recent.clear();
    } else {
        let rel = request.path.context("请选择文稿")?;
        let path = inside(&root, &rel)?;
        if relative(&root, &path) != rel {
            bail!("文稿路径无效");
        }
        // An existing star can be removed even after moving the file to
        // the trash. Retaining its path until then also supports restores.
        if !matches!(request.op, Operation::Unstar) || !state.starred.contains(&rel) {
            load_document(&root, &load_config(&root)?, &path)?;
        }
        match request.op {
            Operation::Visit => {
                state.recent.retain(|p| p != &rel);
                state.recent.insert(0, rel);
                state.recent.truncate(RECENT_LIMIT);
            }
            Operation::Star if !state.starred.contains(&rel) => state.starred.insert(0, rel),
            Operation::Unstar => state.starred.retain(|p| p != &rel),
            _ => {}
        }
    }
    let result = state.response();
    if shelves.get(&key) == Some(&state) {
        return Ok(result);
    }
    if state.starred.is_empty() && state.recent.is_empty() {
        if shelves.remove(&key).is_none() {
            return Ok(result);
        }
    } else {
        shelves.insert(key, state);
    }
    let mut pending = NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut pending, &shelves)?;
    pending.as_file().sync_all()?;
    pending.persist(file)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::super::tests::test_blog;
    use super::*;

    const PAGE: &str = "pages/about.md";

    fn change(app: &App, op: &str, path: &str) -> Result<Value> {
        let data = json!({"op":op, "root":require_root(app)?, "path":path});
        update(app, &serde_json::to_vec(&data)?)
    }

    #[test]
    fn local_paths_are_isolated_by_blog_and_late_requests_are_rejected() -> Result<()> {
        let (dir, mut app) = test_blog()?;
        let empty = json!({"ok":true,"starred":[],"recent":[]});
        assert_eq!(read(&app)?, empty);
        let body = serde_json::to_vec(&json!({
            "root":dir.path(),"op":"star","path":PAGE,"body":"私密正文","search":"搜索内容"
        }))?;
        update(&app, &body)?;
        let first = change(&app, "visit", PAGE)?;
        assert_eq!(first, json!({"ok":true,"starred":[PAGE],"recent":[PAGE]}));
        let raw = fs::read_to_string(dir.path().join(".test/shelf.json"))?;
        assert!(!raw.contains("私密正文") && !raw.contains("搜索内容"));
        let other = tempfile::tempdir()?;
        switch_root(&app, Some(init_site(other.path())?));
        assert_eq!(read(&app)?, empty);
        assert!(update(&app, &body).is_err());
        let second = change(&app, "visit", PAGE)?;
        assert_eq!(second["starred"], json!([]));
        switch_root(&app, Some(dir.path().to_owned()));
        assert_eq!(read(&app)?, first);
        fs::remove_file(dir.path().join(PAGE))?;
        assert_eq!(change(&app, "unstar", PAGE)?["starred"], json!([]));
        switch_root(&app, Some(other.path().to_owned()));
        assert_eq!(read(&app)?, second);
        app.workspace_file = None;
        assert_eq!(read(&app)?, empty);
        Ok(())
    }

    #[test]
    fn recent_is_bounded_distinct_and_clears_independently_of_stars() -> Result<()> {
        let (dir, app) = test_blog()?;
        for i in 0..22 {
            let rel = format!("posts/{i}.md");
            fs::write(dir.path().join(&rel), "---\ndraft: true\n---\n测试")?;
            change(&app, "visit", &rel)?;
        }
        change(&app, "star", "posts/3.md")?;
        change(&app, "star", PAGE)?;
        change(&app, "star", PAGE)?;
        let result = change(&app, "visit", "posts/3.md")?;
        let recent = result["recent"].as_array().unwrap();
        assert_eq!(recent.len(), 20);
        assert_eq!(recent[0], "posts/3.md");
        assert_eq!(recent[1], "posts/21.md");
        assert_eq!(recent[19], "posts/2.md");
        assert_eq!(recent.iter().filter(|v| *v == "posts/3.md").count(), 1);
        let clear = serde_json::to_vec(&json!({"op":"clear","root":dir.path()}))?;
        let result = update(&app, &clear)?;
        assert_eq!(result["recent"], json!([]));
        assert_eq!(result["starred"], json!([PAGE, "posts/3.md"]));
        assert_eq!(read(&app)?, result);
        Ok(())
    }

    #[test]
    fn only_allows_library_documents_and_retains_damaged_settings() -> Result<()> {
        let (dir, app) = test_blog()?;
        fs::write(dir.path().join("pages/.hidden.md"), "private")?;
        for rel in [
            "",
            "pages/./about.md",
            "pages/../pages/about.md",
            "blogshow.toml",
            "media/hello.svg",
            "posts/missing.md",
            "pages/.hidden.md",
        ] {
            assert!(change(&app, "visit", rel).is_err());
            assert!(change(&app, "star", rel).is_err());
        }
        assert!(change(&app, "invalid", PAGE).is_err());
        let file = dir.path().join(".test/shelf.json");
        fs::write(&file, "{")?;
        assert!(change(&app, "star", PAGE).is_err());
        assert_eq!(fs::read_to_string(file)?, "{");
        Ok(())
    }

    #[test]
    fn concurrent_writers_keep_each_others_stars() -> Result<()> {
        let (dir, app) = test_blog()?;
        let barrier = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for i in 0..8 {
                let rel = format!("posts/{i}.md");
                fs::write(dir.path().join(&rel), "正文").unwrap();
                let (app, barrier) = (&app, &barrier);
                scope.spawn(move || {
                    barrier.wait();
                    change(app, "star", &rel).unwrap();
                });
            }
        });
        assert_eq!(read(&app)?["starred"].as_array().unwrap().len(), 8);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_in_documents_and_preferences() -> Result<()> {
        use std::os::unix::fs::symlink;
        let (dir, app) = test_blog()?;
        let root = dir.path();
        symlink(root.join(PAGE), root.join("posts/linked.md"))?;
        assert!(change(&app, "star", "posts/linked.md").is_err());
        let other = tempfile::tempdir()?;
        let target = other.path().join("other");
        fs::write(&target, "{}")?;
        for name in ["shelf.lock", "shelf.json"] {
            let path = root.join(".test").join(name);
            if path.exists() {
                fs::remove_file(&path)?;
            }
            symlink(&target, &path)?;
            assert!(change(&app, "star", PAGE).is_err());
            fs::remove_file(&path)?;
            assert_eq!(fs::read_to_string(&target)?, "{}");
        }
        Ok(())
    }
}
