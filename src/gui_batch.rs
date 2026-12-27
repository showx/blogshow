use super::*;
use crate::content::split_markdown;
use serde::Deserialize;
use serde_yaml::Mapping;
use std::collections::HashSet;
use std::time::SystemTime;
use tempfile::{NamedTempFile, TempPath};

#[derive(Deserialize, serde::Serialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
struct Item {
    path: String,
    revision: String,
}

// One in-memory undo record per changed file. Keep only the original
// front matter, never a second copy of the whole library or open handles.
pub(super) struct UndoEntry {
    expected: Item,
    header: String,
    modified: SystemTime,
    category: String,
    tags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    items: Vec<Item>,
    category: Option<String>,
    #[serde(default)]
    add_tags: Vec<String>,
    #[serde(default)]
    remove_tags: Vec<String>,
}

impl Request {
    fn validate(&mut self) -> Result<()> {
        if self.items.is_empty() {
            bail!("请先选择要整理的文章");
        }
        if let Some(category) = &mut self.category {
            *category = category.trim().to_owned();
            if category.contains(char::is_control) {
                bail!("分类中不能包含换行或控制字符");
            }
        }
        for tags in [&mut self.add_tags, &mut self.remove_tags] {
            for tag in tags.iter_mut() {
                *tag = tag.trim().to_owned();
                if tag.contains([',', '，']) || tag.contains(char::is_control) {
                    bail!("请用逗号分隔标签，每个标签不能包含换行或控制字符");
                }
            }
            tags.retain(|tag| !tag.is_empty());
        }
        if self.category.is_none() && self.add_tags.is_empty() && self.remove_tags.is_empty() {
            bail!("请选择分类或填写要添加、移除的标签");
        }
        if let Some(tag) = self.add_tags.iter().find(|t| self.remove_tags.contains(t)) {
            bail!("不能同时添加和移除标签「{tag}」");
        }
        Ok(())
    }

    fn update(&self, doc: &mut Document) -> Result<Option<(String, String)>> {
        let old = fs::read_to_string(&doc.source_path)?;
        let (before, body) = split_markdown(&old)?;
        let mut after = before.clone();
        if let Some(category) = &self.category {
            if category != &doc.category {
                doc.category.clone_from(category);
                if category.is_empty() {
                    after.remove("category");
                } else {
                    after.insert("category".into(), category.as_str().into());
                }
            }
        }
        if !self.add_tags.is_empty() || !self.remove_tags.is_empty() {
            let mut seen = HashSet::new();
            let tags: Vec<_> = doc
                .tags
                .iter()
                .chain(&self.add_tags)
                .filter(|tag| !self.remove_tags.contains(tag) && seen.insert(*tag))
                .cloned()
                .collect();
            if tags != doc.tags {
                doc.tags = tags;
                if doc.tags.is_empty() {
                    after.remove("tags");
                } else {
                    after.insert("tags".into(), serde_yaml::to_value(&doc.tags)?);
                }
            }
        }
        if before == after {
            return Ok(None);
        }
        // Files without an explicit date may be dated by mtime. A metadata
        // change must not move an old article to the top of the blog.
        if !before.contains_key("date")
            && crate::util::mtime_date(&doc.source_path) == Some(doc.date)
        {
            after.insert("date".into(), doc.date.to_string().into());
        }
        let head = &old[..old.len() - body.len()];
        let new = rewrite(head, body, &before, &after)?;
        Ok(Some((new, head.to_owned())))
    }
}

// Keep comments, key order, CRLF and unrelated formatting for ordinary YAML.
// Check the entire parsed result before accepting a textual change. Flow maps,
// quoted keys and other complex forms can use the editor's YAML serializer.
fn rewrite(head: &str, body: &str, before: &Mapping, after: &Mapping) -> Result<String> {
    let bom = if head.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    let eol = if head.contains("\r\n")
        || head.trim_start_matches('\u{feff}').is_empty() && body.contains("\r\n")
    {
        "\r\n"
    } else {
        "\n"
    };
    let mut edits = Vec::new();
    for key in ["category", "tags", "date"] {
        if before.get(key) != after.get(key) {
            let line = match after.get(key) {
                Some(value) => format!("{key}: {}{eol}", serde_json::to_string(value)?),
                None => String::new(),
            };
            edits.push((key, line));
        }
    }
    if let Some((first, rest)) = head.split_once('\n') {
        let mut updated = String::new();
        let mut lines = rest.split_inclusive('\n').peekable();
        while let Some(line) = lines.next() {
            if let Some(index) = edits.iter().position(|(key, _)| {
                line.strip_prefix(key)
                    .is_some_and(|suffix| suffix.starts_with(':'))
            }) {
                let (key, replacement) = edits.remove(index);
                updated.push_str(&replacement);
                if key == "tags" {
                    while lines
                        .peek()
                        .is_some_and(|v| v.trim_start().starts_with("- "))
                    {
                        lines.next();
                    }
                }
            } else {
                updated.push_str(line);
            }
        }
        let mut candidate = format!("{first}\n");
        for (_, line) in edits {
            candidate.push_str(&line);
        }
        candidate.push_str(&updated);
        candidate.push_str(body);
        if split_markdown(&candidate).is_ok_and(|(map, text)| map == *after && text == body) {
            return Ok(candidate);
        }
    }
    let yaml = serde_yaml::to_string(after)?.replace('\n', eol);
    let serialized = format!("{bom}---{eol}{yaml}---{eol}{eol}{body}");
    if !split_markdown(&serialized).is_ok_and(|(map, text)| map == *after && text == body) {
        bail!("文章前言格式特殊，无法安全地批量整理");
    }
    Ok(serialized)
}

struct Change {
    path: PathBuf,
    original: TempPath,
    replacement: TempPath,
    update: Update,
}

#[derive(serde::Serialize)]
struct Update {
    #[serde(flatten)]
    item: Item,
    category: String,
    tags: Vec<String>,
}

fn stage(doc: &Document, item: &Item, new: &str, modified: Option<SystemTime>) -> Result<Change> {
    let path = &doc.source_path;
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.permissions().readonly() {
        bail!("无法写入「{}」", item.path);
    }
    let dir = path.parent().context("文章路径无效")?;
    let mut original = NamedTempFile::new_in(dir)?;
    std::io::copy(&mut fs::File::open(path)?, &mut original)?;
    original.as_file().set_modified(meta.modified()?)?;
    original.as_file().set_permissions(meta.permissions())?;
    let mut replacement = NamedTempFile::new_in(dir)?;
    replacement.write_all(new.as_bytes())?;
    if let Some(time) = modified {
        // Plain Markdown may rely on its original mtime for the post date.
        replacement.as_file().set_modified(time)?;
    }
    replacement.as_file().set_permissions(meta.permissions())?;
    // Close handles after staging so large selections don't exhaust open files.
    let replacement = replacement.into_temp_path();
    Ok(Change {
        path: path.clone(),
        original: original.into_temp_path(),
        update: Update {
            item: Item {
                path: item.path.clone(),
                revision: revision(&replacement)?,
            },
            category: doc.category.clone(),
            tags: doc.tags.clone(),
        },
        replacement,
    })
}

fn verify(path: &Path, item: &Item) -> Result<()> {
    check_revision(path, &item.revision)
        .with_context(|| format!("「{}」已变化，本次操作已取消，请重新载入文库。", item.path))
}

fn commit(changes: &[(Change, &Item)]) -> Result<()> {
    for (i, (change, item)) in changes.iter().enumerate() {
        let result = verify(&change.path, item).and_then(|()| {
            fs::rename(&change.replacement, &change.path)
                .with_context(|| format!("无法写入「{}」", item.path))
        });
        if let Err(error) = result {
            // An external editor may have saved again after our rename. Never
            // overwrite such edits, even to roll back a failed batch.
            let mut failed = 0;
            for (old, _) in changes[..i].iter().rev() {
                if check_revision(&old.path, &old.update.item.revision).is_err()
                    || fs::rename(&old.original, &old.path).is_err()
                {
                    failed += 1;
                }
            }
            if failed != 0 {
                bail!("整理中断，{failed} 篇未能回退，请刷新文库并核对版本历史。{error}");
            }
            return Err(error);
        }
    }
    Ok(())
}

pub(super) fn apply(app: &App, body: &[u8]) -> Result<Value> {
    let mut request: Request = serde_json::from_slice(body).context("批量整理信息不完整")?;
    request.validate()?;
    let root = require_root(app)?;
    let config = load_config(&root)?;
    let mut seen = HashSet::new();
    let mut changes = Vec::new();
    let mut undo = Vec::new();
    for item in &request.items {
        let path = inside(&root, &item.path)?;
        if relative(&root, &path) != item.path {
            bail!("文章路径无效");
        }
        verify(&path, item)?;
        let mut doc = load_document(&root, &config, &path)?;
        if doc.kind != DocKind::Post {
            bail!("只能批量整理文章和草稿");
        }
        if !seen.insert(path.canonicalize()?) {
            bail!("重复选择了「{}」", item.path);
        }
        let (category, tags) = (doc.category.clone(), doc.tags.clone());
        if let Some((new, header)) = request.update(&mut doc)? {
            let change = stage(&doc, item, &new, None)?;
            undo.push(UndoEntry {
                expected: change.update.item.clone(),
                header,
                modified: fs::metadata(&path)?.modified()?,
                category,
                tags,
            });
            changes.push((change, item));
        }
    }
    let result = finish(app, &root, &request.items, changes)?;
    *app.last_batch.lock().expect("last batch") = undo;
    Ok(result)
}

pub(super) fn undo(app: &App, body: &[u8]) -> Result<Value> {
    let items: Vec<Item> = serde_json::from_slice(body)?;
    let root = require_root(app)?;
    let config = load_config(&root)?;
    let mut last = app.last_batch.lock().expect("last batch");
    if items.is_empty() || !last.iter().map(|entry| &entry.expected).eq(&items) {
        bail!("这次整理已无法撤销，请在文章历史中查看原稿。");
    }
    let mut changes = Vec::new();
    for (entry, item) in last.iter().zip(&items) {
        let path = inside(&root, &item.path)?;
        verify(&path, item)?;
        let mut doc = load_document(&root, &config, &path)?;
        if doc.kind != DocKind::Post {
            bail!("文库设置已变化，无法撤销");
        }
        let raw = fs::read_to_string(&path)?;
        let (_, body) = split_markdown(&raw)?;
        let restored = format!("{}{body}", entry.header);
        doc.category.clone_from(&entry.category);
        doc.tags.clone_from(&entry.tags);
        changes.push((stage(&doc, item, &restored, Some(entry.modified))?, item));
    }
    let result = finish(app, &root, &items, changes)?;
    last.clear();
    Ok(result)
}

fn finish(app: &App, root: &Path, items: &[Item], changes: Vec<(Change, &Item)>) -> Result<Value> {
    // No source is replaced until every backup exists and all selected
    // revisions, including unchanged items, have been rechecked.
    for (change, item) in &changes {
        history::checkpoint(app, &change.path, true)
            .with_context(|| format!("无法为「{}」保存历史版本，整理已取消", item.path))?;
    }
    for item in items {
        verify(&inside(root, &item.path)?, item)?;
    }
    commit(&changes)?;
    let updates: Vec<_> = changes.into_iter().map(|(c, _)| c.update).collect();
    Ok(json!({"ok":true, "changed":updates.len(), "updates":updates}))
}

#[cfg(test)]
mod tests {
    use super::super::tests::test_blog;
    use super::*;

    const A: &str = "posts/小灯.md";
    const B: &str = "posts/b.markdown";

    fn item(root: &Path, rel: &str) -> Result<Value> {
        Ok(json!({"path":rel, "revision":revision(&root.join(rel))?}))
    }

    #[test]
    fn changes_only_requested_fields_and_snapshots_changed_posts() -> Result<()> {
        let (dir, app) = test_blog()?;
        let root = dir.path();
        let header = "\u{feff}---\r\n# 注释\r\nslug: my-lamp\r\nsource: 321.html\r\ndate: 2020-01-01T03:00:00+08:00\r\nupdated: 2020-01-03\r\ncover: ./a.jpg\r\ndraft: true\r\nextra: [1, 2]\r\n";
        let body = "\r\n## 灯\r\n\r\n不动正文  ";
        let raw = format!(
            "{header}category: 生活\r\ntags:\r\n- 旧\r\n- diy\r\n- diy\r\n---\r\n\r\n{body}"
        );
        let unchanged = "---\ncategory: '生活: 记录'\ntags: diy，图文, DIY\n---\n正文";
        fs::write(root.join(A), &raw)?;
        fs::write(root.join(B), unchanged)?;
        let request = || -> Result<_> {
            Ok(serde_json::to_vec(&json!({
                "items":[item(root,A)?,item(root,B)?],
                "category":" 生活: 记录 ", "add_tags":["图文"," 图文 ","DIY",""],
                "remove_tags":["旧"]
            }))?)
        };
        let result = apply(&app, &request()?)?;
        assert_eq!(result["changed"], 1);
        assert_eq!(
            result["updates"],
            json!([{
                "path":A, "category":"生活: 记录", "tags":["diy","图文","DIY"],
                "revision":revision(&root.join(A))?,
            }])
        );
        let changed = fs::read_to_string(root.join(A))?;
        assert!(changed.starts_with(header));
        let (map, actual) = split_markdown(&changed)?;
        assert_eq!(actual, body);
        assert_eq!(map["tags"], serde_yaml::to_value(["diy", "图文", "DIY"])?);
        assert_eq!(map["category"], "生活: 记录");
        assert_eq!(fs::read_to_string(root.join(B))?, unchanged);
        assert_eq!(apply(&app, &request()?)?["updates"], json!([]));
        let versions = history::list(&app, A)?;
        let id = text(&versions["items"][0], "id");
        assert_eq!(versions["items"][0]["manual"], true);
        assert_eq!(history::list(&app, B)?["items"], json!([]));
        history::restore(
            &app,
            &serde_json::to_vec(&json!({
                "path":A,"revision":revision(&root.join(A))?,"id":id
            }))?,
        )?;
        assert_eq!(fs::read_to_string(root.join(A))?, raw);
        Ok(())
    }

    #[test]
    fn supports_plain_markdown_and_flow_maps_and_explicit_clear() -> Result<()> {
        let (dir, app) = test_blog()?;
        let root = dir.path();
        let plain = "\r\n# 正文\r\n  ";
        fs::write(root.join(A), plain)?;
        fs::File::open(root.join(A))?
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(810_000_000))?;
        let date = doc_json(&app, A)?["date"].clone();
        fs::write(
            root.join(B),
            "---\n{title: 灯, category: 生活, tags: [旧], custom: 3}\n---\n正文",
        )?;
        let request = serde_json::to_vec(&json!({
            "items":[item(root,A)?,item(root,B)?],"add_tags":["新"]
        }))?;
        assert_eq!(apply(&app, &request)?["changed"], 2);
        assert_eq!(doc_json(&app, A)?["date"], date);
        assert_eq!(split_markdown(&fs::read_to_string(root.join(A))?)?.1, plain);
        assert_eq!(doc_json(&app, B)?["category"], "生活");
        let clear = serde_json::to_vec(&json!({
            "items":[item(root,B)?],"category":"  ","remove_tags":["旧","新"]
        }))?;
        apply(&app, &clear)?;
        let raw = fs::read_to_string(root.join(B))?;
        let (map, body) = split_markdown(&raw)?;
        assert_eq!(map["custom"], 3);
        assert!(!map.contains_key("category") && !map.contains_key("tags"));
        assert_eq!(body, "正文");
        Ok(())
    }

    #[test]
    fn rejects_invalid_input_stale_revisions_and_missing_history_without_writes() -> Result<()> {
        let (dir, app) = test_blog()?;
        let root = dir.path();
        fs::write(root.join(A), "甲")?;
        fs::write(root.join(B), "乙")?;
        let a = item(root, A)?;
        let b = item(root, B)?;
        for bad in [
            json!({"items":[],"category":"生活"}),
            json!({"items":[a],"add_tags":[" "]}),
            json!({"items":[a],"draft":false}),
            json!({"items":[a,a],"category":"生活"}),
            json!({"items":[a,item(root,"pages/about.md")?],"category":"生活"}),
            json!({"items":[a,item(root,"posts/../posts/b.markdown")?],"category":"生活"}),
            json!({"items":[a],"add_tags":["diy"],"remove_tags":[" diy "]}),
        ] {
            assert!(apply(&app, &serde_json::to_vec(&bad)?).is_err());
        }
        let request = serde_json::to_vec(&json!({"items":[a,b],"category":"生活"}))?;
        fs::write(root.join(B), "来自其他编辑器")?;
        assert!(apply(&app, &request).unwrap_err().is::<EditConflict>());
        assert_eq!(history::list(&app, A)?["items"], json!([]));
        fs::create_dir_all(root.join(".test"))?;
        fs::write(root.join(".test/history"), "历史不可用")?;
        let request = serde_json::to_vec(&json!({"items":[a,item(root,B)?],"category":"生活"}))?;
        assert!(apply(&app, &request).is_err());
        assert_eq!(fs::read_to_string(root.join(A))?, "甲");
        assert_eq!(fs::read_to_string(root.join(B))?, "来自其他编辑器");
        Ok(())
    }

    #[test]
    fn undo_is_exact_single_use_scoped_and_rejects_partial_or_stale_selections() -> Result<()> {
        let (dir, app) = test_blog()?;
        let root = dir.path();
        let first = "\u{feff}---\r\n# 注释\r\ncategory: 生活\r\ntags: [旧]\r\ndraft: true\r\n---\r\n\r\n正文  \r\n";
        let second = "未写日期的文章";
        fs::write(root.join(A), first)?;
        fs::write(root.join(B), second)?;
        fs::File::open(root.join(B))?
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(810_000_000))?;
        let original = doc_json(&app, B)?;
        let organize = || -> Result<_> {
            apply(
                &app,
                &serde_json::to_vec(&json!({
                    "items":[item(root,A)?,item(root,B)?],"category":"旅行","add_tags":["十二月"]
                }))?,
            )?;
            Ok(serde_json::to_vec(&[item(root, A)?, item(root, B)?])?)
        };
        let items = organize()?;
        assert!(undo(&app, &serde_json::to_vec(&[item(root, A)?])?).is_err());
        assert_eq!(doc_json(&app, A)?["category"], "旅行");
        assert_eq!(undo(&app, &items)?["changed"], 2);
        assert_eq!(fs::read_to_string(root.join(A))?, first);
        assert_eq!(doc_json(&app, B)?, original);
        assert!(undo(&app, &items).is_err());
        let items = organize()?;
        fs::write(root.join(B), "更新的正文")?;
        assert!(undo(&app, &items).unwrap_err().is::<EditConflict>());
        assert_eq!(doc_json(&app, A)?["category"], "旅行");
        assert_eq!(fs::read_to_string(root.join(B))?, "更新的正文");
        switch_root(&app, None);
        assert!(app.last_batch.lock().unwrap().is_empty());
        Ok(())
    }

    #[test]
    fn late_conflict_rolls_back_prior_writes() -> Result<()> {
        let (dir, _app) = test_blog()?;
        let root = dir.path();
        let staged = |rel: &str| -> Result<_> {
            let path = root.join(rel);
            fs::write(&path, "初稿")?;
            let item = serde_json::from_value(item(root, rel)?)?;
            let doc = load_document(root, &load_config(root)?, &path)?;
            let change = stage(&doc, &item, "整理后的内容", None)?;
            Ok((change, item))
        };
        let (first, a) = staged(A)?;
        let (second, b) = staged(B)?;
        fs::write(root.join(B), "外部编辑")?;
        assert!(commit(&[(first, &a), (second, &b)])
            .unwrap_err()
            .is::<EditConflict>());
        assert_eq!(fs::read_to_string(root.join(A))?, "初稿");
        assert_eq!(revision(&root.join(A))?, a.revision);
        assert_eq!(fs::read_to_string(root.join(B))?, "外部编辑");
        Ok(())
    }
}
