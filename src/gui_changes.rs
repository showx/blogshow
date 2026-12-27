use std::fs::{self, File, OpenOptions};

use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};

use super::{current_root, relative, revision, App};
use crate::config::load_config;
use crate::content::{collect_markdown, document_dir, DocKind};

// Poll the same files and revision tokens as the library, without reading
// Markdown or requiring externally edited front matter to be valid yet.
pub(super) fn list(app: &App) -> Result<Value> {
    let Some(root) = current_root(app) else {
        return Ok(json!({"ok":true, "root":null, "revisions":{}}));
    };
    let config = load_config(&root)?;
    let mut files = Vec::new();
    for kind in [DocKind::Post, DocKind::Page] {
        collect_markdown(&document_dir(&root, &config, kind)?, &mut files)?;
    }
    let mut revisions = Map::new();
    for file in files {
        let version = match revision(&file) {
            Ok(version) => version,
            // Another editor can move a document between read_dir and stat.
            Err(_) if !file.try_exists()? => continue,
            Err(error) => return Err(error),
        };
        revisions.insert(relative(&root, &file), Value::String(version));
    }
    if current_root(app).as_ref() != Some(&root) {
        bail!("文库已切换");
    }
    Ok(json!({"ok":true, "root":root.display().to_string(), "revisions":revisions}))
}

const LOCK_NAME: &str = "documents.lock";

// Hold the returned handle across the revision check and the final rename.
// Keep the empty lock file in place so waiting processes use the same inode.
pub(super) fn write_lock(app: &App) -> Result<Option<File>> {
    let Some(dir) = app.workspace_file.as_ref().and_then(|path| path.parent()) else {
        return Ok(None);
    };
    // A missing or unwritable preferences folder must not disable local saves.
    // The in-process mutex and revision checks still apply in this case.
    if dir.as_os_str().is_empty() || dir.is_symlink() || fs::create_dir_all(dir).is_err() {
        return Ok(None);
    }
    let path = dir.join(LOCK_NAME);
    if path.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
        return Ok(None);
    }
    let Ok(file) = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
    else {
        return Ok(None);
    };
    file.lock().context("无法锁定文稿写入，请稍后重试")?;
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::{doc_json, save_from_json, session_json, switch_root, tests::test_blog};

    #[test]
    fn metadata_matches_the_library_and_tracks_unparseable_external_edits() -> Result<()> {
        let (temp, app) = test_blog()?;
        let root = temp.path();
        let session = session_json(&app)?;
        let before = list(&app)?;
        assert_eq!(before["root"], session["root"]);
        for kind in ["posts", "pages"] {
            for item in session[kind].as_array().unwrap() {
                let path = item["path"].as_str().unwrap();
                assert_eq!(before["revisions"][path], item["revision"]);
            }
        }

        fs::write(
            root.join("blogshow.toml"),
            "[build]\nposts_dir='entries'\npages_dir='notes/pages'\n",
        )?;
        fs::create_dir_all(root.join("entries/nested"))?;
        fs::create_dir_all(root.join("notes/pages/.blogshow-trash"))?;
        let post = root.join("entries/nested/海.MD");
        let page = root.join("notes/pages/about.markdown");
        fs::write(&post, "---\ntitle: 编辑中")?;
        fs::write(&page, [0xff, 0xfe])?;
        fs::write(root.join("entries/.pending.md"), "hidden")?;
        fs::write(root.join("entries/other.txt"), "other")?;
        fs::write(root.join("notes/pages/.blogshow-trash/old.md"), "old")?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&page, root.join("entries/link.md"))?;
            std::os::unix::fs::symlink(root.join("notes"), root.join("entries/linked"))?;
        }
        let first = list(&app)?;
        assert_eq!(
            first["revisions"],
            json!({
                "entries/nested/海.MD": revision(&post)?,
                "notes/pages/about.markdown": revision(&page)?,
            })
        );
        fs::write(&post, "新版")?;
        fs::remove_file(&page)?;
        let second = list(&app)?;
        assert_ne!(second["revisions"], first["revisions"]);
        assert_eq!(
            second["revisions"],
            json!({"entries/nested/海.MD":revision(&post)?})
        );
        switch_root(&app, None);
        assert_eq!(list(&app)?, json!({"ok":true,"root":null,"revisions":{}}));
        Ok(())
    }

    #[test]
    fn writer_guard_excludes_other_handles_until_drop() -> Result<()> {
        let (blog, mut app) = test_blog()?;
        let home = tempfile::tempdir()?;
        let dir = home.path().join(".blogshow");
        app.workspace_file = Some(dir.join("workspace.json"));
        let guard = write_lock(&app)?.unwrap();
        let peer = OpenOptions::new().write(true).open(dir.join(LOCK_NAME))?;
        assert!(matches!(peer.try_lock(), Err(fs::TryLockError::WouldBlock)));
        drop(guard);
        peer.try_lock().unwrap();
        assert!(!blog.path().join(LOCK_NAME).exists());
        Ok(())
    }

    #[test]
    fn unavailable_profile_does_not_prevent_a_revision_checked_save() -> Result<()> {
        let (_blog, mut app) = test_blog()?;
        app.workspace_file = None;
        assert!(write_lock(&app)?.is_none());
        let home = tempfile::tempdir()?;
        let invalid_dir = home.path().join(".blogshow");
        fs::write(&invalid_dir, "keep")?;
        app.workspace_file = Some(invalid_dir.join("workspace.json"));
        assert!(write_lock(&app)?.is_none());
        let mut page = doc_json(&app, "pages/about.md")?;
        page["body"] = json!("保留新正文");
        let request = serde_json::to_vec(&page)?;
        assert_eq!(save_from_json(&app, &request)?["ok"], true);
        assert!(save_from_json(&app, &request).is_err());
        assert_eq!(fs::read_to_string(invalid_dir)?, "keep");
        Ok(())
    }
}
