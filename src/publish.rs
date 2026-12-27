use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

use anyhow::{bail, Context, Result};
use chrono::Local;

use crate::build::{build_configured_site, print_report};
use crate::config::load_config;

static PUBLISHING: Mutex<()> = Mutex::new(());

pub fn publish_site(root: &Path, drafts: bool) -> Result<()> {
    let _guard = PUBLISHING
        .try_lock()
        .map_err(|_| anyhow::anyhow!("正在发布，请等待完成"))?;
    if !root.join("blogshow.toml").is_file() {
        bail!("这个文件夹还不是博客");
    }
    let config = load_config(root)?;
    if config.repository.is_empty() {
        bail!(
            "还没有配置发布仓库。请在 blogshow.toml 的 [publish].repository 填写 GitHub Pages 地址，例如 git@github.com:yourname/yourname.github.io.git"
        );
    }
    if config.repository.starts_with('-') || config.repository.contains(['\n', '\r']) {
        bail!("请检查发布仓库地址");
    }
    git(root, &["check-ref-format", "--branch", &config.branch]).context("发布分支名称无效")?;
    // Use one configuration from build through push, even if settings change.
    let report = build_configured_site(root, drafts, &config)?;
    print_report(&report);
    let output = report.output;
    ensure_repo(&output, &config.repository, &config.branch)?;
    git(&output, &["add", "-A"])?;
    let status = git(&output, &["status", "--porcelain"])?;
    let porcelain = String::from_utf8_lossy(&status.stdout);
    if !porcelain.trim().is_empty() {
        let message = format!("发布站点 {}", Local::now().format("%Y-%m-%d %H:%M"));
        git(&output, &["commit", "-m", &message])?;
        println!("已提交：{message}");
    } else {
        println!("生成结果没有新改动。");
    }
    git(
        &output,
        &[
            "push",
            "-u",
            "origin",
            &format!("HEAD:refs/heads/{}", config.branch),
        ],
    )?;
    println!("已推送到 {} 的 {} 分支", config.repository, config.branch);
    Ok(())
}

fn ensure_repo(output: &Path, repository: &str, branch: &str) -> Result<()> {
    if !output.join(".git").exists() {
        git(output, &["init", "-b", branch])?;
        git(output, &["remote", "add", "origin", repository])?;
        return Ok(());
    }
    let remotes = git(output, &["remote"])?;
    let names = String::from_utf8_lossy(&remotes.stdout);
    if !names.split_whitespace().any(|name| name == "origin") {
        git(output, &["remote", "add", "origin", repository])?;
        return Ok(());
    }
    let current = git(output, &["remote", "get-url", "origin"])?;
    let current = String::from_utf8_lossy(&current.stdout).trim().to_string();
    // The push URL can differ from the fetch URL, or list several remotes.
    let push = git(output, &["remote", "get-url", "--push", "--all", "origin"])?;
    if current != repository || String::from_utf8_lossy(&push.stdout).trim() != repository {
        bail!(
            "{} 里的 origin 或推送地址与站点设置不一致。请核对发布仓库，blogshow 不会修改远程地址。",
            output.display()
        );
    }
    Ok(())
}

fn git(dir: &Path, args: &[&str]) -> Result<std::process::Output> {
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .current_dir(dir)
        .output()
        .with_context(|| format!("无法执行 git {}", args.join(" ")))?;
    if output.status.success() {
        return Ok(output);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    if stderr.contains("user.name") || stderr.contains("user.email") || stderr.contains("author") {
        bail!(
            "git 还没有用户名或邮箱，所以无法提交。blogshow 不会修改 git config。可以先执行：\n  git config --global user.name \"你的名字\"\n  git config --global user.email \"you@example.com\"\n\n{stderr}"
        );
    }
    bail!("git {} 失败\n{stdout}{stderr}", args.join(" "));
}
