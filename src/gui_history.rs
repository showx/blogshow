// Each version is one immutable file: a single line of JSON followed by the
// exact source bytes. Listing versions reads only their headers.
use super::*;
use crate::content::split_markdown;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

const LIMIT: usize = 50;
const INTERVAL: i64 = 5 * 60 * 1_000_000_000;
// The editor serializes writes, but GET requests can also race rolling snapshots.
static HISTORY: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize)]
struct Header {
    root: PathBuf,
    file: PathBuf,
    title: String,
    date: String,
    category: String,
    tags: Vec<String>,
    summary: String,
    draft: bool,
    nav: bool,
    cover: String,
    chars: usize,
    manual: bool,
    rolling: bool,
    fingerprint: u64,
}

struct Version {
    stamp: i64,
    path: PathBuf,
    header: Header,
}

struct Store {
    root: PathBuf,
    file: PathBuf,
    dir: PathBuf,
}

// Stable compact directory names even for deeply nested or long Unicode paths.
// These hashes are only lookup hints. Each header must also match both paths.
fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, &b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

impl Store {
    fn open(app: &App, root: &Path, path: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let file = path.canonicalize()?.strip_prefix(&root)?.to_owned();
        let mut dir = app
            .workspace_file
            .as_ref()
            .and_then(|f| f.parent())
            .context("无法定位本地历史目录")?
            .to_owned();
        let key =
            |path: &Path| format!("{:016x}", fingerprint(path.as_os_str().as_encoded_bytes()));
        if dir.is_symlink() {
            bail!("本地历史目录不能经过符号链接");
        }
        for part in ["history", &key(&root), &key(&file)] {
            dir.push(part);
            if dir.is_symlink() || (dir.try_exists()? && !dir.is_dir()) {
                bail!("本地版本历史目录无效");
            }
        }
        Ok(Self { root, file, dir })
    }

    fn header(&self, path: &Path) -> Result<(Header, BufReader<fs::File>)> {
        if !path.symlink_metadata()?.is_file() {
            bail!("历史文件无效");
        }
        let mut reader = BufReader::new(fs::File::open(path)?);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let header: Header = serde_json::from_str(&line)?;
        if header.root != self.root || header.file != self.file {
            bail!("该版本不属于当前文稿");
        }
        Ok((header, reader))
    }

    fn versions(&self) -> Result<Vec<Version>> {
        let mut versions = vec![];
        if self.dir.try_exists()? {
            for entry in fs::read_dir(&self.dir)? {
                let path = entry?.path();
                let Some(stamp) = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.strip_suffix(".version"))
                    .and_then(|name| name.parse::<i64>().ok())
                else {
                    continue;
                };
                if let Ok((header, _)) = self.header(&path) {
                    versions.push(Version {
                        stamp,
                        path,
                        header,
                    });
                }
            }
        }
        versions.sort_by_key(|v| std::cmp::Reverse(v.stamp));
        Ok(versions)
    }

    fn fetch(&self, id: &str) -> Result<(Header, String)> {
        let stamp = id.parse::<i64>().context("版本编号无效")?;
        let (header, mut reader) = self
            .header(&self.dir.join(format!("{stamp}.version")))
            .context("该版本不存在或已损坏")?;
        let mut raw = String::new();
        reader.read_to_string(&mut raw)?;
        if fingerprint(raw.as_bytes()) != header.fingerprint {
            bail!("历史版本内容不完整，未恢复");
        }
        Ok((header, raw))
    }

    fn snapshot(&self, doc: &Document, expected: &str, manual: bool) -> Result<()> {
        let versions = self.versions()?;
        let now = Utc::now()
            .timestamp_nanos_opt()
            .context("无法记录当前时间")?;
        let recent = versions
            .iter()
            .find(|v| !v.header.rolling)
            .is_some_and(|v| (0..INTERVAL).contains(&now.saturating_sub(v.stamp)));
        let rolling = !manual && recent;
        let raw = fs::read_to_string(&doc.source_path)?;
        check_revision(&doc.source_path, expected)?;
        let checksum = fingerprint(raw.as_bytes());
        let mut duplicate = false;
        if let Some(latest) = versions
            .first()
            .filter(|v| v.header.fingerprint == checksum)
        {
            duplicate = self
                .fetch(&latest.stamp.to_string())
                .is_ok_and(|(_, text)| raw == text);
            if duplicate
                && (latest.header.manual || (!manual && (!latest.header.rolling || rolling)))
            {
                return Ok(());
            }
        }
        let stamp = versions
            .first()
            .map_or(now, |v| now.max(v.stamp.saturating_add(1)));
        let header = Header {
            root: self.root.clone(),
            file: self.file.clone(),
            title: doc.title.clone(),
            date: doc.date.to_string(),
            category: doc.category.clone(),
            tags: doc.tags.clone(),
            summary: doc.summary_raw.clone(),
            draft: doc.draft,
            nav: doc.nav,
            cover: doc.cover_raw.clone(),
            chars: doc.body.chars().filter(|ch| !ch.is_whitespace()).count(),
            manual,
            rolling,
            fingerprint: checksum,
        };
        fs::create_dir_all(&self.dir)?;
        let mut temp = NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&mut temp, &header)?;
        temp.write_all(b"\n")?;
        temp.write_all(raw.as_bytes())?;
        if manual {
            temp.as_file().sync_all()?;
        }
        temp.persist_noclobber(self.dir.join(format!("{stamp}.version")))?;

        // Never retire the previous copy until the replacement is in place.
        let mut retained = 1;
        for (i, old) in versions.iter().enumerate() {
            if (duplicate && i == 0) || (rolling && old.header.rolling) || retained >= LIMIT {
                fs::remove_file(&old.path)?;
            } else {
                retained += 1;
            }
        }
        Ok(())
    }
}

pub(super) fn checkpoint(app: &App, path: &Path, manual: bool) -> Result<()> {
    let _history = HISTORY.lock().expect("history");
    let root = require_root(app)?;
    let version = revision(path)?;
    let doc = load_document(&root, &load_config(&root)?, path)?;
    let store = Store::open(app, &root, path)?;
    store.snapshot(&doc, &version, manual)?;
    check_revision(path, &version)
}

fn store_for(app: &App, rel: &str) -> Result<Store> {
    let root = require_root(app)?;
    let path = inside(&root, rel)?;
    load_document(&root, &load_config(&root)?, &path)?;
    Store::open(app, &root, &path)
}

pub(super) fn list(app: &App, rel: &str) -> Result<Value> {
    let _history = HISTORY.lock().expect("history");
    let items = store_for(app, rel)?
        .versions()?
        .into_iter()
        .map(|v| {
            let time = DateTime::from_timestamp_nanos(v.stamp);
            json!({
                "id": v.stamp.to_string(), "title":v.header.title,
                "saved_at":time.to_rfc3339_opts(SecondsFormat::Millis, true),
                "manual":v.header.manual, "rolling":v.header.rolling, "chars":v.header.chars,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({"ok":true,"items":items}))
}

pub(super) fn read(app: &App, rel: &str, id: &str) -> Result<Value> {
    let _history = HISTORY.lock().expect("history");
    let (header, raw) = store_for(app, rel)?.fetch(id)?;
    let (_, body) = split_markdown(&raw)?;
    Ok(json!({
        "ok":true, "body":body.replace("\r\n","\n"), "title":header.title,
        "date":header.date,"category":header.category,"tags":header.tags,
        "summary":header.summary,"draft":header.draft,"nav":header.nav,"cover":header.cover,
    }))
}

// Preserve source formatting, comments and line endings whenever possible.
// For complex YAML forms (flow maps, quoted keys, anchors), only keep a
// textual edit if reparsing proves it changed exactly the desired field.
fn restore_source(raw: String, original_draft: bool, draft: bool) -> Result<String> {
    let (mut map, body) = split_markdown(&raw)?;
    let stored = map
        .get("draft")
        .is_some_and(|v| v.as_bool().unwrap_or(original_draft));
    if stored == draft {
        return Ok(raw);
    }
    map.insert("draft".into(), draft.into());
    let head = &raw[..raw.len() - body.len()];
    let eol = if head.starts_with("---\r\n") || head.starts_with("\u{feff}---\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let changed = if let Some(line) = head.lines().find(|line| line.starts_with("draft:")) {
        let field = line.split('#').next().unwrap().trim_end();
        head.replacen(field, &format!("draft: {draft}"), 1)
    } else if let Some((first, rest)) = head.split_once('\n') {
        format!("{first}\ndraft: {draft}{eol}{rest}")
    } else {
        format!("{head}---\ndraft: {draft}\n---\n\n")
    };
    let candidate = changed + body;
    if split_markdown(&candidate).is_ok_and(|(updated, text)| updated == map && text == body) {
        return Ok(candidate);
    }
    let yaml = serde_yaml::to_string(&map)?;
    Ok(format!("---\n{yaml}---\n\n{body}"))
}

pub(super) fn restore(app: &App, body: &[u8]) -> Result<Value> {
    #[derive(Deserialize)]
    struct Request {
        path: String,
        revision: String,
        id: String,
    }
    let request: Request = serde_json::from_slice(body).context("版本信息不完整")?;
    let _history = HISTORY.lock().expect("history");
    let root = require_root(app)?;
    let path = inside(&root, &request.path)?;
    let config = load_config(&root)?;
    check_revision(&path, &request.revision)?;
    let current = load_document(&root, &config, &path)?;
    let permissions = path.symlink_metadata()?.permissions();
    if permissions.readonly() {
        bail!("文稿为只读，未恢复");
    }
    let store = Store::open(app, &root, &path)?;
    let (header, raw) = store.fetch(&request.id)?;
    let restored = restore_source(raw, header.draft, current.draft)?;
    let mut temp = NamedTempFile::new_in(path.parent().context("文稿路径无效")?)?;
    temp.write_all(restored.as_bytes())?;
    temp.as_file().set_permissions(permissions)?;
    store.snapshot(&current, &request.revision, true)?;
    check_revision(&path, &request.revision)?;
    temp.persist(&path)?;
    let doc = load_document(&root, &config, &path)?;
    let item = list_item(&root, &doc)?;
    Ok(json!({"ok":true,"path":request.path,"revision":item["revision"],"item":item}))
}

#[cfg(test)]
mod tests {
    use super::super::tests::test_blog;
    use super::*;
    const REL: &str = "pages/about.md";

    fn latest(app: &App) -> Result<String> {
        Ok(text(&list(app, REL)?["items"][0], "id"))
    }

    fn request(path: &Path, id: &str) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(
            &json!({"path":REL,"id":id,"revision":revision(path)?}),
        )?)
    }

    #[test]
    fn automatic_history_keeps_first_and_latest_then_promotes_manual() -> Result<()> {
        let (dir, app) = test_blog()?;
        let path = dir.path().join(REL);
        fs::write(&path, "文稿 甲")?;
        checkpoint(&app, &path, false)?;
        let first = latest(&app)?;
        for body in ["乙", "丙", "丙"] {
            fs::write(&path, body)?;
            checkpoint(&app, &path, false)?;
        }
        let versions = list(&app, REL)?;
        let items = versions["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[1]["id"], first);
        assert_eq!(items[1]["chars"], 3);
        assert_eq!(items[0]["rolling"], true);
        assert_eq!(read(&app, REL, &text(&items[0], "id"))?["body"], "丙");
        checkpoint(&app, &path, true)?;
        checkpoint(&app, &path, true)?;
        let versions = list(&app, REL)?;
        assert_eq!(versions["items"].as_array().unwrap().len(), 2);
        assert_eq!(versions["items"][0]["manual"], true);
        assert_eq!(versions["items"][0]["rolling"], false);

        let archive = store_for(&app, REL)?;
        let old_stamp = Utc::now().timestamp_nanos_opt().unwrap() - INTERVAL - 1;
        for (i, version) in archive.versions()?.iter().enumerate() {
            fs::rename(
                &version.path,
                archive
                    .dir
                    .join(format!("{}.version", old_stamp - i as i64)),
            )?;
        }
        fs::write(&path, "五分钟后")?;
        checkpoint(&app, &path, false)?;
        let versions = list(&app, REL)?;
        assert_eq!(versions["items"].as_array().unwrap().len(), 3);
        assert_eq!(versions["items"][0]["rolling"], false);
        Ok(())
    }

    #[test]
    fn restore_retains_draft_setting_and_preserves_the_displaced_version() -> Result<()> {
        let (dir, app) = test_blog()?;
        let path = dir.path().join(REL);
        let old = "---\ntitle: 随笔\nslug: old\ncover: /media/1.jpg\nsource: 100.html\nsummary: 摘要\ncategory: 生活\ndate: 2026-02-01\ntags: [灯]\nnav: false\ncustom: [1, 2]\n---\n\n\n原文\n\n";
        fs::write(&path, old)?;
        checkpoint(&app, &path, true)?;
        let first = latest(&app)?;
        let info = read(&app, REL, &first)?;
        assert_eq!(info["body"], "\n原文\n\n");
        assert_eq!(info["title"], "随笔");
        assert_eq!(info["tags"], json!(["灯"]));
        assert_eq!(info["summary"], "摘要");
        assert_eq!(info["cover"], "/media/1.jpg");
        assert_eq!(info["category"], "生活");
        assert_eq!(info["date"], "2026-02-01");
        assert_eq!(info["nav"], false);
        let current = "\u{feff}---\r\n# 保留注释\r\ndraft: true\r\n---\r\n\r\n正在写的内容";
        fs::write(&path, current)?;
        let restored = restore(&app, &request(&path, &first)?)?;
        assert_eq!(restored["item"]["draft"], true);
        assert_eq!(restored["revision"], revision(&path)?);
        let raw = fs::read_to_string(&path)?;
        let (map, body) = split_markdown(&raw)?;
        assert_eq!(map["draft"], true);
        assert_eq!(map["custom"][1], 2);
        assert_eq!(map["slug"], "old");
        assert_eq!(map["source"], "100.html");
        assert_eq!(body, "\n原文\n\n");
        let displaced = latest(&app)?;
        assert_ne!(displaced, first);
        restore(&app, &request(&path, &displaced)?)?;
        assert_eq!(fs::read_to_string(path)?, current);
        Ok(())
    }

    #[test]
    fn scoped_history_rejects_stale_edits_other_blogs_and_damaged_versions() -> Result<()> {
        let (dir, app) = test_blog()?;
        let path = dir.path().join(REL);
        checkpoint(&app, &path, true)?;
        let id = latest(&app)?;
        let expected = request(&path, &id)?;
        fs::write(&path, "外部修改")?;
        assert!(restore(&app, &expected).unwrap_err().is::<EditConflict>());
        assert_eq!(fs::read_to_string(&path)?, "外部修改");
        assert!(read(&app, REL, "../x").is_err());
        assert!(list(&app, "pages/../pages/about.md").is_err());
        let post = new_document(dir.path(), "关于", false, None)?;
        assert!(read(&app, &relative(dir.path(), &post), &id).is_err());
        let archive = store_for(&app, REL)?;
        assert!(archive.dir.starts_with(dir.path().join(".test/history")));
        let other = tempfile::tempdir()?;
        switch_root(&app, Some(init_site(other.path())?));
        assert_eq!(list(&app, REL)?["items"], json!([]));
        assert!(read(&app, REL, &id).is_err());
        switch_root(&app, Some(dir.path().to_owned()));
        assert_eq!(latest(&app)?, id);
        let damaged = archive.versions()?.remove(0).path;
        fs::OpenOptions::new()
            .append(true)
            .open(damaged)?
            .write_all(b"?")?;
        assert!(restore(&app, &request(&path, &id)?).is_err());
        assert_eq!(fs::read_to_string(path)?, "外部修改");
        Ok(())
    }

    #[test]
    fn history_is_bounded_and_concurrent_checkpoints_deduplicate() -> Result<()> {
        let (dir, app) = test_blog()?;
        let path = dir.path().join(REL);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| checkpoint(&app, &path, false).unwrap());
            }
        });
        assert_eq!(list(&app, REL)?["items"].as_array().unwrap().len(), 1);
        let first = latest(&app)?;
        for i in 0..LIMIT {
            fs::write(&path, i.to_string())?;
            checkpoint(&app, &path, true)?;
        }
        assert_eq!(list(&app, REL)?["items"].as_array().unwrap().len(), LIMIT);
        assert!(read(&app, REL, &first).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rejects_linked_directories_and_snapshot_files() -> Result<()> {
        use std::os::unix::fs::symlink;
        let (dir, app) = test_blog()?;
        let path = dir.path().join(REL);
        let out = tempfile::tempdir()?;
        let bin = dir.path().join(".test/history");
        fs::create_dir_all(bin.parent().unwrap())?;
        symlink(out.path(), &bin)?;
        assert!(checkpoint(&app, &path, true).is_err());
        assert_eq!(fs::read_dir(out.path())?.count(), 0);
        fs::remove_file(&bin)?;
        checkpoint(&app, &path, true)?;
        let id = latest(&app)?;
        let snapshot = store_for(&app, REL)?.versions()?.remove(0).path;
        let redirected = out.path().join("snapshot");
        fs::rename(&snapshot, &redirected)?;
        symlink(&redirected, &snapshot)?;
        assert!(read(&app, REL, &id).is_err());
        assert!(restore(&app, &request(&path, &id)?).is_err());
        Ok(())
    }
    #[test]
    fn restoring_changes_only_draft_even_with_comments_and_crlf() -> Result<()> {
        let raw = "\u{feff}---\r\n# 保留\r\ndraft: false  # 暂不发布\r\nslug: custom\r\n---\r\n\r\n内容\r\n";
        let restored = restore_source(raw.to_owned(), false, true)?;
        assert_eq!(restored, raw.replace("draft: false", "draft: true"));
        let no_status = raw.replace("draft: false  # 暂不发布\r\n", "");
        let restored = restore_source(no_status.clone(), false, true)?;
        assert_eq!(
            restored,
            no_status.replacen("\r\n", "\r\ndraft: true\r\n", 1)
        );
        let plain = "\n无前言\n";
        let restored = restore_source(plain.to_string(), false, true)?;
        assert_eq!(split_markdown(&restored)?.1, plain);
        let flow = "---\n{draft: true, slug: unchanged}\n---\n\n正文";
        let restored = restore_source(flow.into(), true, false)?;
        let (values, body) = split_markdown(&restored)?;
        assert_eq!(values["slug"], "unchanged");
        assert_eq!(values["draft"], false);
        assert_eq!(body, "正文");
        Ok(())
    }

    #[test]
    fn history_routes_save_old_and_manual_versions_then_restore() -> Result<()> {
        let (dir, app) = test_blog()?;
        let path = dir.path().join(REL);
        let call = |method: &str, target: &str, data: Value| -> Result<Value> {
            let route = target.split('?').next().unwrap();
            let Response::Json(200, value) =
                dispatch(&app, method, route, target, &serde_json::to_vec(&data)?)?
            else {
                bail!("版本接口返回异常")
            };
            Ok(value)
        };
        let raw = fs::read(&path)?;
        let mut doc = doc_json(&app, REL)?;
        let original_body = doc["body"].clone();
        doc["body"] = json!("第二版");
        let save = call("PUT", "/api/doc", doc)?;
        assert!(save["history_warning"].is_null());
        let records = call("GET", "/api/history?path=pages%2Fabout.md", Value::Null)?;
        let id = text(&records["items"][0], "id");
        let info = call(
            "GET",
            &format!("/api/history?path=pages%2Fabout.md&id={id}"),
            Value::Null,
        )?;
        assert_eq!(info["body"], original_body);
        let versions = call(
            "POST",
            "/api/history",
            json!({"path":REL,"revision":save["revision"]}),
        )?;
        assert_eq!(versions["items"][0]["manual"], true);
        call(
            "POST",
            "/api/history/restore",
            json!({"path":REL,"id":id,"revision":save["revision"]}),
        )?;
        assert_eq!(fs::read(path)?, raw);
        Ok(())
    }
}
