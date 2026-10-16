use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::util::join_base;

#[derive(Debug, Clone)]
pub struct Config {
    pub title: String,
    pub subtitle: String,
    pub author: String,
    pub language: String,
    pub avatar: String,
    pub github: String,
    pub cname: String,
    #[allow(dead_code)]
    pub site_url: String,
    pub origin: String,
    pub base_url: String,
    pub output: String,
    pub posts_dir: String,
    pub pages_dir: String,
    pub media_dir: String,
    pub static_dir: String,
    pub theme_dir: String,
    pub per_page: usize,
    pub repository: String,
    pub branch: String,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct FileConfig {
    site: SiteFile,
    build: BuildFile,
    publish: PublishFile,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct SiteFile {
    #[serde(default)]
    title: String,
    #[serde(default)]
    subtitle: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    avatar: String,
    #[serde(default)]
    github: String,
    #[serde(default)]
    cname: String,
    #[serde(default)]
    base: String,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct BuildFile {
    #[serde(default)]
    output: String,
    #[serde(default)]
    posts_dir: String,
    #[serde(default)]
    pages_dir: String,
    #[serde(default)]
    media_dir: String,
    #[serde(default)]
    static_dir: String,
    #[serde(default)]
    theme_dir: String,
    #[serde(default = "default_per_page")]
    per_page: usize,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct PublishFile {
    #[serde(default)]
    repository: String,
    #[serde(default)]
    branch: String,
}

fn default_per_page() -> usize {
    10
}

impl Default for FileConfig {
    fn default() -> Self {
        Self {
            site: SiteFile::default(),
            build: BuildFile::default(),
            publish: PublishFile::default(),
        }
    }
}

impl Default for SiteFile {
    fn default() -> Self {
        Self {
            title: "我的博客".to_string(),
            subtitle: String::new(),
            author: String::new(),
            url: "http://127.0.0.1:8080".to_string(),
            language: "zh-CN".to_string(),
            avatar: String::new(),
            github: String::new(),
            cname: String::new(),
            base: String::new(),
        }
    }
}

impl Default for BuildFile {
    fn default() -> Self {
        Self {
            output: "public".to_string(),
            posts_dir: "posts".to_string(),
            pages_dir: "pages".to_string(),
            media_dir: "media".to_string(),
            static_dir: "static".to_string(),
            theme_dir: "theme".to_string(),
            per_page: 10,
        }
    }
}

impl Default for PublishFile {
    fn default() -> Self {
        Self {
            repository: String::new(),
            branch: "main".to_string(),
        }
    }
}

impl Config {
    pub fn output_dir(&self, root: &Path) -> std::path::PathBuf {
        root.join(&self.output)
    }

    pub fn rooted(&self, rel: &str) -> String {
        join_base(&self.base_url, rel)
    }
}

pub fn load_config(root: &Path) -> Result<Config> {
    let path = root.join("blogshow.toml");
    let raw = if path.is_file() {
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("无法读取 {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("无法解析 {}", path.display()))?
    } else {
        FileConfig::default()
    };
    Ok(normalize(raw))
}

fn normalize(file: FileConfig) -> Config {
    let site_url = file.site.url.trim().trim_end_matches('/').to_string();
    let site_url = if site_url.is_empty() {
        "http://127.0.0.1:8080".to_string()
    } else {
        site_url
    };
    let per_page = if file.build.per_page == 0 {
        usize::MAX
    } else {
        file.build.per_page
    };
    Config {
        title: fallback(file.site.title, "我的博客"),
        subtitle: file.site.subtitle,
        author: file.site.author,
        language: fallback(file.site.language, "zh-CN"),
        avatar: file.site.avatar.trim().to_string(),
        github: file.site.github.trim().to_string(),
        cname: file.site.cname.trim().to_string(),
        origin: origin_of(&site_url),
        base_url: normalize_base(&file.site.base, &site_url),
        site_url,
        output: fallback(file.build.output, "public"),
        posts_dir: fallback(file.build.posts_dir, "posts"),
        pages_dir: fallback(file.build.pages_dir, "pages"),
        media_dir: fallback(file.build.media_dir, "media"),
        static_dir: fallback(file.build.static_dir, "static"),
        theme_dir: fallback(file.build.theme_dir, "theme"),
        per_page,
        repository: file.publish.repository.trim().to_string(),
        branch: fallback(file.publish.branch, "main"),
    }
}

fn fallback(value: String, default: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        default.to_string()
    } else {
        value.to_string()
    }
}

fn origin_of(url: &str) -> String {
    if let Some(index) = url.find("://") {
        let host_start = index + 3;
        if let Some(slash) = url[host_start..].find('/') {
            return url[..host_start + slash].to_string();
        }
    }
    url.to_string()
}

fn normalize_base(explicit: &str, site_url: &str) -> String {
    let explicit = explicit.trim();
    let raw = if explicit.is_empty() {
        url_path(site_url)
    } else {
        explicit.to_string()
    };
    let raw = raw.trim();
    if raw.is_empty() || raw == "/" {
        "/".to_string()
    } else {
        format!("/{}/", raw.trim_matches('/'))
    }
}

fn url_path(url: &str) -> String {
    let Some(rest) = url.split("://").nth(1) else {
        return "/".to_string();
    };
    match rest.find('/') {
        Some(index) => rest[index..].to_string(),
        None => "/".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_site_base_comes_from_url() {
        let config = normalize(FileConfig {
            site: SiteFile {
                url: "https://example.github.io/notes/".to_string(),
                ..SiteFile::default()
            },
            ..FileConfig::default()
        });
        assert_eq!(config.base_url, "/notes/");
        assert_eq!(config.origin, "https://example.github.io");
        assert_eq!(config.rooted("posts/a/"), "/notes/posts/a/");
    }
}
