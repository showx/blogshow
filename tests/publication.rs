// Both ends are disposable local repositories. No credentials or network are needed.
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{ensure, Result};
use blogshow::publish_site;

fn git(directory: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .current_dir(directory)
        .args(args)
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

#[test]
fn successive_publications_exclude_drafts_and_keep_history() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("blog");
    let remote = dir.path().join("pages.git");
    let output = root.join("public");
    fs::create_dir_all(&remote)?;
    fs::create_dir_all(&output)?;
    fs::create_dir(root.join("posts"))?;
    git(&remote, &["init", "--bare", "-b", "main"])?;
    git(&output, &["init", "-b", "main"])?;
    for (name, value) in [
        ("user.name", "Blogshow tests"),
        ("user.email", "test@example.org"),
        ("core.hooksPath", "disabled-hooks"),
        ("commit.gpgSign", "false"),
    ] {
        git(&output, &["config", "--local", name, value])?;
    }
    fs::write(
        root.join("blogshow.toml"),
        format!(
            "[publish]\nrepository = {}\nbranch = 'main'\n",
            toml::Value::String(remote.to_string_lossy().into_owned())
        ),
    )?;
    fs::write(
        root.join("posts/work.md"),
        "---\ntitle: 本机草稿\ndraft: true\n---\n草稿",
    )?;
    for title in ["初版", "更新"] {
        fs::write(root.join("posts/post.md"), format!("# {title}"))?;
        publish_site(&root, false)?;
        let site = git(&remote, &["show", "main:index.html"])?;
        assert!(site.contains(title));
        assert!(!site.contains("本机草稿"));
    }
    assert_eq!(git(&remote, &["rev-list", "--count", "main"])?.trim(), "2");
    git(
        &output,
        &["remote", "set-url", "--push", "origin", "../other.git"],
    )?;
    let error = publish_site(&root, false).unwrap_err();
    assert!(error.to_string().contains("推送地址"));
    Ok(())
}
