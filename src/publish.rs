use std::path::Path;
use std::process::Command;

use anyhow::{bail, Context, Result};
use chrono::Local;

use crate::build::{build_site, print_report};
use crate::config::load_config;

pub fn publish_site(root: &Path, drafts: bool) -> Result<()> {
    if !root.join("blogshow.toml").is_file() {
        bail!("这个文件夹还不是博客");
    }
    let report = build_site(root, drafts)?;
    print_report(&report);
    let config = load_config(root)?;
    if config.repository.is_empty() {
        bail!(
            "还没有配置发布仓库。请在 blogshow.toml 的 [publish].repository 填写 GitHub Pages 地址，例如 git@github.com:yourname/yourname.github.io.git"
        );
    }
    let output = config.output_dir(root);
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
        &["push", "-u", "origin", &format!("HEAD:{}", config.branch)],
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
    if current != repository {
        bail!(
            "public 里的 origin 是 {current}，配置里是 {repository}。请确认要发布的仓库，blogshow 不会改远程地址。"
        );
    }
    Ok(())
}

fn git(dir: &Path, args: &[&str]) -> Result<std::process::Output> {
    let output = Command::new("git")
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
