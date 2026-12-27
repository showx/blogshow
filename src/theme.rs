use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use minijinja::{Environment, Error, ErrorKind};

pub fn environment(theme_dir: &Path, builtin: bool) -> Environment<'static> {
    let theme_dir = theme_dir.to_path_buf();
    let mut env = Environment::new();
    env.set_loader(move |name| {
        let path = theme_dir.join(name);
        if !builtin && path.is_file() {
            return fs::read_to_string(&path)
                .map(Some)
                .map_err(|err| Error::new(ErrorKind::InvalidOperation, err.to_string()));
        }
        Ok(embedded_template(name).map(str::to_string))
    });
    env
}

pub fn install_assets(theme_dir: &Path, output_assets: &Path, builtin: bool) -> Result<()> {
    fs::create_dir_all(output_assets)?;
    let bundled = theme_dir.join("assets");
    if !builtin && bundled.is_dir() {
        crate::media::copy_tree(&bundled, output_assets, &mut Vec::new())?;
    }
    for name in ["style.css", "favicon.svg"] {
        let destination = output_assets.join(name);
        if builtin || !destination.exists() {
            if let Some(bytes) = embedded_asset(name) {
                fs::write(&destination, bytes)
                    .with_context(|| format!("无法写入 {}", destination.display()))?;
            }
        }
    }
    Ok(())
}

pub fn write_default_theme(theme_dir: &Path) -> Result<()> {
    let templates = theme_dir;
    fs::create_dir_all(templates)?;
    for name in TEMPLATE_NAMES {
        let Some(source) = embedded_template(name) else {
            continue;
        };
        fs::write(templates.join(name), source)?;
    }
    let assets = theme_dir.join("assets");
    fs::create_dir_all(&assets)?;
    for name in ["style.css", "favicon.svg"] {
        if let Some(bytes) = embedded_asset(name) {
            fs::write(assets.join(name), bytes)?;
        }
    }
    Ok(())
}

const TEMPLATE_NAMES: &[&str] = &[
    "base.html",
    "index.html",
    "post.html",
    "page.html",
    "archive.html",
    "term.html",
    "terms.html",
    "notfound.html",
];

fn embedded_template(name: &str) -> Option<&'static str> {
    Some(match name {
        "base.html" => include_str!("../themes/default/base.html"),
        "index.html" => include_str!("../themes/default/index.html"),
        "post.html" => include_str!("../themes/default/post.html"),
        "page.html" => include_str!("../themes/default/page.html"),
        "archive.html" => include_str!("../themes/default/archive.html"),
        "term.html" => include_str!("../themes/default/term.html"),
        "terms.html" => include_str!("../themes/default/terms.html"),
        "notfound.html" => include_str!("../themes/default/notfound.html"),
        _ => return None,
    })
}

fn embedded_asset(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "style.css" => include_str!("../themes/default/assets/style.css").as_bytes(),
        "favicon.svg" => include_str!("../themes/default/assets/favicon.svg").as_bytes(),
        _ => return None,
    })
}

pub fn embedded_style() -> &'static str {
    include_str!("../themes/default/assets/style.css")
}

pub fn sample_svg() -> &'static str {
    include_str!("../themes/default/sample/hello.svg")
}

pub fn sample_video() -> &'static [u8] {
    include_bytes!("../themes/default/sample/demo.mp4")
}
