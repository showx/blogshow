use super::*;
use tempfile::TempDir;

// Construct the editor without starting a window, server or touching the last-opened blog.
pub(super) fn test_blog() -> Result<(TempDir, App)> {
    let dir = tempfile::tempdir()?;
    let root = init_site(dir.path())?;
    let app = App {
        root: Mutex::new(Some(root)),
        workspace_file: Some(dir.path().join(".test/workspace.json")),
        checked_site: Mutex::new(None),
        last_batch: Mutex::new(Vec::new()),
        highlighter: Mutex::new(Highlighter::new()),
        preview: Mutex::new(None),
        editing: Mutex::new(()),
        preview_files: Mutex::new(HashMap::new()),
        pick_proxy: Mutex::new(None),
        port: Mutex::new(0),
    };
    Ok((dir, app))
}

#[test]
fn workspace_is_local_scoped_and_ignores_damaged_records() -> Result<()> {
    let (_dir, app) = test_blog()?;
    let root = require_root(&app)?;
    let file = app.workspace_file.as_ref().unwrap();
    let mut state = json!({
        "path":"pages/about.md","start":6,"top":4.25,"preview":23.0,
        "revision":"123","mode":"split","split":58,"phone":false,"sync":true
    });
    let mut request = state.clone();
    request["body"] = json!("正文不会进入偏好设置");
    remember_workspace(&app, &serde_json::to_vec(&request)?)?;
    assert_eq!(session_json(&app)?["workspace"], state);
    assert!(!fs::read_to_string(file)?.contains("正文"));
    assert!(last_workspace(&app, &root.join("another")).is_none());
    state["start"] = json!(7);
    remember_workspace(&app, &serde_json::to_vec(&state)?)?;
    assert_eq!(session_json(&app)?["workspace"], state);
    fs::write(file, b"{")?;
    assert!(session_json(&app)?["workspace"].is_null());
    Ok(())
}

#[test]
fn editor_saves_current_revision_and_refuses_external_changes() -> Result<()> {
    let (dir, app) = test_blog()?;
    let created = create_doc(&app, &serde_json::to_vec(&json!({"title": "海边散步"}))?)?;
    let rel = text(&created, "path");
    let mut draft = doc_json(&app, &rel)?;
    assert_eq!(draft["draft"], true);
    draft["body"] = json!("今天的海面很平静。\n");
    let saved = save_from_json(&app, &serde_json::to_vec(&draft)?)?;
    assert_ne!(saved["revision"], draft["revision"]);
    assert_eq!(saved["item"]["summary"], "今天的海面很平静。");
    draft = doc_json(&app, &rel)?;
    assert_eq!(saved["revision"], draft["revision"]);
    assert_eq!(draft["body"], "今天的海面很平静。\n");
    assert_eq!(draft["summary"], "");

    let path = dir.path().join(&rel);
    let external = "其他编辑器写入的内容";
    fs::write(&path, external)?;
    let body = serde_json::to_vec(&draft)?;
    let conflict = save_from_json(&app, &body)
        .unwrap_err()
        .downcast::<EditConflict>()?;
    assert_eq!(conflict.observed, Some(revision(&path)?));
    assert!(trash::delete(&app, &rel, &text(&draft, "revision")).is_err());
    assert_eq!(fs::read_to_string(&path)?, external);
    fs::remove_file(&path)?;
    let deleted = save_from_json(&app, &body)
        .unwrap_err()
        .downcast::<EditConflict>()?;
    assert!(deleted.observed.is_none());
    assert!(!path.exists());
    Ok(())
}

#[test]
fn delete_can_be_undone_without_overwriting_new_file() -> Result<()> {
    let (dir, app) = test_blog()?;
    let rel = "pages/about.md";
    let path = dir.path().join(rel);
    let original = fs::read(&path)?;
    let page = doc_json(&app, rel)?;
    let id = trash::delete(&app, rel, &text(&page, "revision"))?;
    assert!(!path.exists());
    assert!(session_json(&app)?["pages"].as_array().unwrap().is_empty());
    fs::write(&path, "同名新页面")?;
    let request = serde_json::to_vec(&json!({"id":id}))?;
    let restored = trash::restore(&app, &request)?;
    assert_eq!(fs::read_to_string(&path)?, "同名新页面");
    assert_eq!(restored["renamed"], true);
    assert_eq!(restored["path"], "pages/about-2.md");
    assert_eq!(fs::read(dir.path().join("pages/about-2.md"))?, original);
    assert!(trash::restore(&app, &request).is_err());
    Ok(())
}

#[test]
fn uploaded_media_round_trips_through_preview() -> Result<()> {
    let (dir, app) = test_blog()?;
    let image = upload::save(&app, "海边 日落.jpg", b"image")?;
    let video = upload::save(&app, "浪花 01.mp4", b"video")?;
    let copy = upload::save(&app, "海边 日落.jpg", b"second")?;
    assert_ne!(image["markdown"], copy["markdown"]);
    assert_eq!(fs::read(dir.path().join("media/海边 日落.jpg"))?, b"image");
    assert!(upload::save(&app, "empty.jpg", b"").is_err());
    assert!(upload::save(&app, "other.txt", b"text").is_err());

    let mut page = doc_json(&app, "pages/about.md")?;
    page["body"] = json!(text(&image, "markdown") + &text(&video, "markdown"));
    let preview = preview_html(&app, &serde_json::to_vec(&page)?)?;
    assert_eq!(preview["warnings"], json!([]));
    let html = text(&preview, "html");
    assert!(html.contains("<img") && html.contains("<video"));
    for name in ["海边 日落.jpg", "浪花 01.mp4"] {
        let src = format!("/files/media/{}", crate::util::encode_segment(name));
        assert!(html.contains(&format!(r#"src="{src}""#)), "{html}");
        let key = decode_percent(src.strip_prefix("/files/").unwrap());
        assert_eq!(
            app.preview_files.lock().unwrap()[&key],
            dir.path().join(key)
        );
    }
    switch_root(&app, None);
    assert!(app.preview_files.lock().unwrap().is_empty());
    Ok(())
}

#[test]
fn builtin_theme_switch_is_reversible_and_keeps_custom_files() -> Result<()> {
    let (dir, app) = test_blog()?;
    let root = dir.path();
    let css = root.join("theme/assets/style.css");
    let index = root.join("theme/index.html");
    let custom_css = "body { color: navy; }";
    let custom_index = "原来的首页";
    fs::write(&css, custom_css)?;
    fs::write(&index, custom_index)?;
    assert_eq!(theme_css(&app), custom_css.as_bytes());

    save_settings(&app, br#"{"builtin_theme":true,"per_page":0}"#)?;
    let settings = settings_json(&app)?;
    assert_eq!(settings["builtin_theme"], true);
    assert_eq!(settings["per_page"], 0);
    assert_eq!(theme_css(&app), embedded_style().as_bytes());
    let output = crate::build_site(root, false)?.output;
    assert_eq!(
        fs::read_to_string(output.join("assets/style.css"))?,
        embedded_style()
    );
    assert_ne!(fs::read_to_string(output.join("index.html"))?, custom_index);
    assert_eq!(fs::read_to_string(&index)?, custom_index);
    assert_eq!(fs::read_to_string(&css)?, custom_css);

    save_settings(&app, br#"{"builtin_theme":false}"#)?;
    assert_eq!(theme_css(&app), custom_css.as_bytes());
    crate::build_site(root, false)?;
    assert_eq!(fs::read_to_string(output.join("index.html"))?, custom_index);
    Ok(())
}

#[test]
fn conflict_can_be_saved_as_an_independent_draft() -> Result<()> {
    let (dir, app) = test_blog()?;
    let mut edit = doc_json(&app, "pages/about.md")?;
    fs::write(dir.path().join("pages/about.md"), "其他编辑器写的版本")?;
    edit["body"] = json!("窗口中尚未保存的版本");
    let body = serde_json::to_vec(&edit)?;
    assert!(save_from_json(&app, &body)
        .unwrap_err()
        .is::<EditConflict>());
    let Response::Json(200, response) = dispatch(&app, "POST", "/api/copy", "/api/copy", &body)?
    else {
        panic!()
    };
    let copy = doc_json(&app, &text(&response, "path"))?;
    assert_eq!(copy["draft"], true);
    assert_eq!(copy["nav"], false);
    assert_eq!(copy["body"], edit["body"]);
    assert_eq!(
        fs::read_to_string(dir.path().join("pages/about.md"))?,
        "其他编辑器写的版本"
    );
    Ok(())
}

fn trash_api(app: &App, method: &str, target: &str, body: Value) -> Result<Value> {
    let path = target.split('?').next().unwrap();
    let Response::Json(200, data) =
        dispatch(app, method, path, target, &serde_json::to_vec(&body)?)?
    else {
        bail!("回收站接口没有返回 JSON")
    };
    assert_eq!(data["ok"], true);
    Ok(data)
}

#[test]
fn trash_survives_restart_and_restores_specific_entries_to_nested_libraries() -> Result<()> {
    let (dir, app) = test_blog()?;
    let root = dir.path();
    fs::write(
        root.join("blogshow.toml"),
        "[build]\nposts_dir='content/posts'\npages_dir='content/info'",
    )?;
    let originals = [
        ("content/posts/随笔/old.markdown", "海边", "post"),
        ("content/info/old.markdown", "关于本站", "page"),
    ];
    let mut ids = Vec::new();
    for (rel, title, _) in originals {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, format!("# {title}\n\n正文\n"))?;
        let target = format!(
            "/api/doc?path={}&revision={}",
            crate::util::encode_segment(rel),
            revision(&path)?
        );
        let response = trash_api(&app, "DELETE", &target, Value::Null)?;
        ids.push(text(&response, "id"));
        assert!(!path.exists());
    }
    assert_ne!(ids[0], ids[1]);
    fs::remove_dir(root.join("content/posts/随笔"))?;
    drop(app);

    let (_other, reopened) = test_blog()?;
    assert!(trash::restore(&reopened, &serde_json::to_vec(&json!({"id":ids[0]}))?).is_err());
    switch_root(&reopened, Some(root.to_owned()));
    let list = trash_api(&reopened, "GET", "/api/trash", Value::Null)?;
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for (index, (rel, title, kind)) in originals.into_iter().enumerate() {
        let item = items.iter().find(|item| item["id"] == ids[index]).unwrap();
        assert_eq!(item["path"], rel);
        assert_eq!(item["kind"], kind);
        assert_eq!(item["title"], title);
        assert_eq!(item["legacy"], false);
        chrono::DateTime::parse_from_rfc3339(&text(item, "deleted_at"))?;
        let result = trash_api(&reopened, "POST", "/api/restore", json!({"id":ids[index]}))?;
        assert_eq!(result["path"], rel);
        assert_eq!(result["renamed"], false);
        assert_eq!(
            fs::read_to_string(root.join(rel))?,
            format!("# {title}\n\n正文\n")
        );
    }
    assert_eq!(trash::list(&reopened)?["items"], json!([]));
    Ok(())
}

#[test]
fn trash_recognizes_legacy_files_and_checks_ids_and_untrusted_metadata() -> Result<()> {
    let (dir, app) = test_blog()?;
    let bin = dir.path().join(".blogshow-trash");
    fs::create_dir(&bin)?;
    fs::write(
        bin.join("页面.md"),
        "---\nnav: false\ntitle: 旧页面\n---\n内容",
    )?;
    fs::write(bin.join("2021-06-01-old.md"), "# 旧文章")?;
    fs::write(bin.join("unrelated.txt"), "不要移动")?;
    let list = trash::list(&app)?;
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let page = items.iter().find(|item| item["kind"] == "page").unwrap();
    assert_eq!(page["title"], "旧页面");
    assert_eq!(page["path"], "pages/页面.md");
    assert_eq!(page["legacy"], true);
    let result = trash_api(
        &app,
        "POST",
        "/api/restore",
        json!({"id":page["id"],"kind":"post"}),
    )?;
    assert_eq!(result["path"], "posts/页面.md");
    assert!(bin.join("2021-06-01-old.md").is_file());
    assert!(trash::restore(&app, br#"{"id":"../pages/about.md"}"#).is_err());

    let rel = "pages/about.md";
    let id = trash::delete(&app, rel, &revision(&dir.path().join(rel))?)?;
    let meta = bin.join(&id).join("record.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&meta)?)?;
    data["file"] = json!("../bad.md");
    fs::write(&meta, serde_json::to_vec(&data)?)?;
    assert!(trash::restore(&app, &serde_json::to_vec(&json!({"id":id}))?).is_err());
    assert!(!dir.path().join("bad.md").exists());
    assert!(bin.join(id).join("document.md").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn trash_refuses_symlinks_without_losing_originals() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (dir, app) = test_blog()?;
    let outside = tempfile::tempdir()?;
    let bin = dir.path().join(".blogshow-trash");
    symlink(outside.path(), &bin)?;
    let rel = "posts/nested/file.md";
    let source = dir.path().join(rel);
    let parent = source.parent().unwrap();
    fs::create_dir_all(parent)?;
    fs::write(&source, "原稿")?;
    let version = revision(&source)?;
    assert!(trash::delete(&app, rel, &version).is_err());
    assert_eq!(fs::read_to_string(&source)?, "原稿");

    fs::remove_file(&bin)?;
    let id = trash::delete(&app, rel, &version)?;
    let request = serde_json::to_vec(&json!({"id":id}))?;
    fs::remove_dir(parent)?;
    symlink(outside.path(), parent)?;
    assert!(trash::restore(&app, &request).is_err());
    assert!(!outside.path().join("file.md").exists());
    fs::remove_file(parent)?;
    fs::create_dir(parent)?;
    symlink(outside.path().join("missing.md"), &source)?;
    assert!(trash::restore(&app, &request).is_err());
    assert!(source.is_symlink());
    fs::remove_file(&source)?;
    symlink(outside.path(), bin.join("entry-1234567890123456"))?;
    symlink(dir.path().join("pages/about.md"), bin.join("linked.md"))?;
    assert_eq!(trash::list(&app)?["items"].as_array().unwrap().len(), 1);
    trash::restore(&app, &request)?;
    assert_eq!(fs::read_to_string(source)?, "原稿");
    Ok(())
}

#[test]
fn publishing_requires_a_fresh_report_for_this_library() -> Result<()> {
    let (temp, app) = test_blog()?;
    assert!(publish(&app, b"{}").is_err());
    let first = check_site(&app)?;
    let path = temp.path().join("pages/about.md");
    fs::write(path, "此稿在检查后发生变化")?;
    let request = serde_json::to_vec(&json!({"check_id":first["check_id"]}))?;
    let err = publish(&app, &request).unwrap_err();
    assert!(err.to_string().contains("重新检查"));
    let next = check_site(&app)?;
    assert_ne!(first["check_id"], next["check_id"]);
    let request = serde_json::to_vec(&json!({"check_id":next["check_id"]}))?;
    save_settings(&app, br#"{"branch":"different"}"#)?;
    let err = publish(&app, &request).unwrap_err();
    assert!(err.to_string().contains("重新检查"));
    assert!(!temp.path().join("public/.git").exists());
    Ok(())
}

#[test]
fn cover_edits_round_trip_even_if_history_is_unavailable() -> Result<()> {
    let (_temp, mut app) = test_blog()?;
    app.workspace_file = None;
    let path = text(&create_doc(&app, br#"{"title":"Notes"}"#)?, "path");
    let mut doc = doc_json(&app, &path)?;
    doc["body"] = json!("还在写作");
    for cover in ["/media/hello.svg", ""] {
        doc["cover"] = json!(cover);
        let saved = save_from_json(&app, &serde_json::to_vec(&doc)?)?;
        assert!(saved["history_warning"].is_string());
        doc = doc_json(&app, &path)?;
        assert_eq!(doc["cover"], cover);
        assert_eq!(doc["body"], "还在写作");
        assert_eq!(doc["draft"], true);
    }
    Ok(())
}

#[test]
fn current_preview_serves_the_saved_document_on_the_same_local_site() -> Result<()> {
    let (dir, app) = test_blog()?;
    let root = dir.path();
    fs::write(
        root.join("blogshow.toml"),
        "[site]\nurl = 'https://example.org/notes'",
    )?;
    let path = "posts/notes.md";
    fs::write(
        root.join(path),
        "---\ntitle: 手作笔记\nslug: 台灯\ndraft: true\n---\n\n初稿",
    )?;
    let home = preview_url(&app, "")?;
    assert!(home.starts_with("http://127.0.0.1:") && home.ends_with("/notes/"));
    let mut draft = doc_json(&app, path)?;
    draft["body"] = json!("新加的开关");
    let saved = save_from_json(&app, &serde_json::to_vec(&draft)?)?;
    assert_eq!(saved["item"]["revision"], saved["revision"]);
    let url = preview_url(&app, path)?;
    assert_eq!(
        url,
        format!("{home}posts/{}/", crate::util::encode_segment("台灯"))
    );
    assert!(ureq::get(&url)
        .call()?
        .into_string()?
        .contains("新加的开关"));
    assert_eq!(
        preview_url(&app, "pages/about.md")?,
        format!("{home}about/")
    );
    assert!(preview_url(&app, "https://example.org").is_err());
    assert!(!root.join("public").exists());
    Ok(())
}
