// Each new entry has its own directory. The original document is moved only
// after its metadata has been written. No global index needs to be rebuilt.
use super::*;
use crate::config::Config;
use crate::content::{document_dir, split_markdown};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::path::Component;

const DATA: &str = "document.md";
const INFO: &str = "record.json";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Post,
    Page,
}

impl Kind {
    fn library(self, root: &Path, config: &Config) -> Result<PathBuf> {
        let kind = match self {
            Self::Post => DocKind::Post,
            Self::Page => DocKind::Page,
        };
        let dir = document_dir(root, config, kind)?;
        if dir == root
            || dir
                .strip_prefix(root)?
                .iter()
                .any(|part| part.to_string_lossy().starts_with('.'))
        {
            bail!("回收站需要博客内独立的文库目录");
        }
        Ok(dir)
    }
}

#[derive(Deserialize, Serialize)]
struct Record {
    title: String,
    kind: Kind,
    // Relative to the configured post/page directory, including subdirectories.
    file: PathBuf,
    deleted_at: i64,
}

struct Entry {
    id: String,
    record: Record,
    source: PathBuf,
    legacy: bool,
}

fn trash_dir(root: &Path) -> Result<PathBuf> {
    let dir = root.join(".blogshow-trash");
    if dir.is_symlink() || (dir.try_exists()? && !dir.is_dir()) {
        bail!("回收站需要是博客内的普通目录");
    }
    Ok(dir)
}

fn valid_file(file: &Path) -> bool {
    file.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
        && file.components().all(|part| {
            matches!(part, Component::Normal(name)
            if name.to_str().is_some_and(|s| !s.starts_with('.') && !s.contains(['\\', ':'])))
        })
}

pub(super) fn delete(app: &App, rel: &str, expected: &str) -> Result<String> {
    let root = require_root(app)?;
    let path = inside(&root, rel)?;
    let config = load_config(&root)?;
    let doc = load_document(&root, &config, &path)?;
    let kind = match doc.kind {
        DocKind::Post => Kind::Post,
        DocKind::Page => Kind::Page,
    };
    let file = path.strip_prefix(kind.library(&root, &config)?)?.to_owned();
    if !valid_file(&file) {
        bail!("不能将此文件移到回收站");
    }
    check_revision(&path, expected)?;
    let record = Record {
        title: doc.title,
        file,
        kind,
        deleted_at: Utc::now()
            .timestamp_nanos_opt()
            .context("无法记录删除时间")?,
    };
    let dir = trash_dir(&root)?;
    fs::create_dir_all(&dir)?;
    let entry = tempfile::Builder::new()
        .prefix("entry-")
        .rand_bytes(16)
        .tempdir_in(&dir)?;
    fs::write(entry.path().join(INFO), serde_json::to_vec(&record)?)?;
    fs::rename(&path, entry.path().join(DATA)).context("无法移到回收站")?;
    let kept = entry.keep();
    Ok(kept.file_name().unwrap().to_string_lossy().into_owned())
}

// Older versions moved loose Markdown files into the trash with no record of
// the original directory. A page's nav field and the about filename are hints.
fn legacy_record(path: &Path, file: PathBuf) -> Result<Record> {
    let raw = fs::read_to_string(path)?;
    let (map, body) = split_markdown(&raw)?;
    let stem = file.file_stem().unwrap().to_string_lossy();
    let title = map
        .get("title")
        .and_then(serde_yaml::Value::as_str)
        .or_else(|| body.lines().find_map(|line| line.strip_prefix("# ")))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&stem)
        .to_owned();
    let kind = if map.contains_key("nav") || stem == "about" {
        Kind::Page
    } else {
        Kind::Post
    };
    let date = DateTime::<Utc>::from(path.metadata()?.modified()?);
    Ok(Record {
        title,
        file,
        kind,
        deleted_at: date.timestamp_nanos_opt().unwrap_or_default(),
    })
}

fn read_entry(entry: fs::DirEntry) -> Option<Entry> {
    let path = entry.path();
    let name = entry.file_name().into_string().ok()?;
    let kind = entry.file_type().ok()?;
    if kind.is_file() && valid_file(Path::new(&name)) {
        return Some(Entry {
            id: format!("legacy-{}", crate::util::encode_segment(&name)),
            record: legacy_record(&path, name.into()).ok()?,
            source: path,
            legacy: true,
        });
    }
    if !kind.is_dir()
        || !name.strip_prefix("entry-").is_some_and(|suffix| {
            suffix.len() == 16 && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
        })
    {
        return None;
    }
    let info = path.join(INFO);
    let source = path.join(DATA);
    if !info.symlink_metadata().ok()?.is_file() || !source.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let record: Record = serde_json::from_slice(&fs::read(info).ok()?).ok()?;
    valid_file(&record.file).then_some(Entry {
        id: name,
        record,
        source,
        legacy: false,
    })
}

fn entries(root: &Path) -> Result<Vec<Entry>> {
    let dir = trash_dir(root)?;
    let mut items = Vec::new();
    if dir.try_exists()? {
        for entry in fs::read_dir(dir)? {
            // An interrupted operation or malformed record must not hide other entries.
            if let Some(item) = read_entry(entry?) {
                items.push(item);
            }
        }
    }
    Ok(items)
}

pub(super) fn list(app: &App) -> Result<Value> {
    let root = require_root(app)?;
    let config = load_config(&root)?;
    let mut items = entries(&root)?;
    items.sort_by_key(|entry| std::cmp::Reverse(entry.record.deleted_at));
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let record = item.record;
        let path = record.kind.library(&root, &config)?.join(&record.file);
        let time = DateTime::from_timestamp_nanos(record.deleted_at);
        result.push(json!({
            "id": item.id,
            "title": record.title,
            "kind": record.kind,
            "path": relative(&root, &path),
            "deleted_at": time.to_rfc3339_opts(SecondsFormat::Millis, true),
            "legacy": item.legacy,
        }));
    }
    Ok(json!({"ok":true, "items":result}))
}

pub(super) fn restore(app: &App, body: &[u8]) -> Result<Value> {
    #[derive(Deserialize)]
    struct Request {
        id: String,
        kind: Option<Kind>,
    }
    let request: Request = serde_json::from_slice(body).context("请选择要恢复的文稿")?;
    let root = require_root(app)?;
    // Only accept IDs read from this blog, never use input as a filesystem path.
    let item = entries(&root)?
        .into_iter()
        .find(|item| item.id == request.id)
        .context("回收站中没有这篇文稿，可能已经恢复")?;
    let mut record = item.record;
    if item.legacy {
        record.kind = request.kind.unwrap_or(record.kind);
    }
    let mut dir = record.kind.library(&root, &load_config(&root)?)?;
    for part in record.file.parent().unwrap() {
        dir.push(part);
        if dir.is_symlink() {
            bail!("恢复目录包含符号链接，请先检查文库目录");
        }
    }
    fs::create_dir_all(&dir)?;
    let original = record.file.file_name().unwrap().to_string_lossy();
    let name = unique_name(&dir, &original);
    let dest = dir.join(&name);
    // Claim the destination atomically. A failed move must leave the source
    // in the trash, including if a file appeared after unique_name().
    let mut source = tempfile::TempPath::try_from_path(&item.source)?;
    source.disable_cleanup(true);
    source
        .persist_noclobber(&dest)
        .context("无法恢复文稿，请检查目录和同名文件")?;
    if !item.legacy {
        let entry = item.source.parent().unwrap();
        let _ = fs::remove_file(entry.join(INFO));
        let _ = fs::remove_dir(entry);
    }
    Ok(json!({"ok":true, "path": relative(&root,&dest), "renamed":name != original}))
}
