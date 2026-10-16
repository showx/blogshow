use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Local;
use minijinja::Environment;
use serde::Serialize;

use crate::config::{load_config, Config};
use crate::content::{load_documents, DocKind, Document};
use crate::markdown::{render_markdown, Highlighter};
use crate::media::{absolutize_refs, copy_file, copy_tree, first_image, CopiedFile, MediaSession};
use crate::theme::{environment, install_assets};
use crate::util::{
    absolute_url, display_date, encode_segment, escape_html, is_remote_url, is_video_src,
};

pub struct BuildReport {
    pub posts: usize,
    pub pages: usize,
    pub output: PathBuf,
    pub warnings: Vec<String>,
}

pub fn print_report(report: &BuildReport) {
    println!(
        "已生成 {} 篇文章、{} 个页面 → {}",
        report.posts,
        report.pages,
        report.output.display()
    );
    for warning in &report.warnings {
        eprintln!("注意: {warning}");
    }
}

pub fn build_site(root: &Path, include_drafts: bool) -> Result<BuildReport> {
    let config = load_config(root)?;
    let mut warnings = Vec::new();
    let mut posts = load_documents(root, &config, DocKind::Post)?;
    let mut pages = load_documents(root, &config, DocKind::Page)?;
    if !include_drafts {
        posts.retain(|doc| !doc.draft);
        pages.retain(|doc| !doc.draft);
    }
    posts.sort_by(|left, right| {
        right
            .date
            .cmp(&left.date)
            .then_with(|| left.slug.cmp(&right.slug))
    });
    pages.sort_by(|left, right| left.title.cmp(&right.title));
    guard_page_slugs(&mut pages, &mut warnings);

    let highlighter = Highlighter::new();
    let mut copies = Vec::new();
    render_docs(
        &mut posts,
        root,
        &config,
        &highlighter,
        &mut copies,
        &mut warnings,
    );
    render_docs(
        &mut pages,
        root,
        &config,
        &highlighter,
        &mut copies,
        &mut warnings,
    );

    let output = config.output_dir(root);
    prepare_output(&output)?;
    copy_tree(&root.join(&config.static_dir), &output, &mut warnings)?;
    copy_tree(
        &root.join(&config.media_dir),
        &output.join(&config.media_dir),
        &mut warnings,
    )?;
    write_copies(&output, &copies, &mut warnings)?;
    install_assets(&root.join(&config.theme_dir), &output.join("assets"))?;

    let env = environment(&root.join(&config.theme_dir));
    let site = site_view(root, &config, &mut copies, &mut warnings)?;
    write_copies(&output, &copies, &mut warnings)?;
    let cards = posts
        .iter()
        .map(|post| card(&config, post))
        .collect::<Vec<_>>();
    write_indexes(&env, &output, &site, &pages, &cards, &config)?;
    write_posts(&env, &output, &site, &pages, &posts, &config)?;
    write_pages(&env, &output, &site, &pages, &config)?;
    write_taxonomy(&env, &output, &site, &pages, &cards, &config)?;
    write_archive(&env, &output, &site, &pages, &cards, &config)?;
    write_feed(&output, &config, &posts)?;
    write_sitemap(&output, &config, &posts, &pages, &cards)?;
    fs::write(output.join(".nojekyll"), "")?;
    if !config.cname.is_empty() {
        fs::write(output.join("CNAME"), format!("{}\n", config.cname))?;
    }
    render_template(
        &env,
        "notfound.html",
        &SimplePage {
            shell: shell(
                &config,
                &site,
                &pages,
                "404",
                "找不到这一页",
                "页面不存在",
                "website",
                "",
                &absolute_url(&config.origin, &config.base_url),
            ),
        },
        &output.join("404.html"),
    )?;

    warnings.sort();
    warnings.dedup();
    Ok(BuildReport {
        posts: posts.len(),
        pages: pages.len(),
        output,
        warnings,
    })
}

fn render_docs(
    docs: &mut [Document],
    root: &Path,
    config: &Config,
    highlighter: &Highlighter,
    copies: &mut Vec<CopiedFile>,
    warnings: &mut Vec<String>,
) {
    for doc in docs.iter_mut() {
        let rendered = render_markdown(&doc.body, highlighter);
        let mut session = MediaSession {
            root,
            source_dir: &doc.source_dir,
            slug: &doc.slug,
            base_url: &config.base_url,
            media_dir: &config.media_dir,
            static_dir: &config.static_dir,
            warnings,
            copies,
        };
        let mut cover = String::new();
        if !doc.cover_raw.is_empty() && !is_video_src(&doc.cover_raw) {
            let resolved = session.resolve(&doc.cover_raw);
            if usable_cover(&resolved, &config.base_url) {
                cover = resolved;
            }
        }
        doc.html = session.rewrite_html(&rendered);
        if cover.is_empty() {
            let discovered = first_image(&doc.html);
            if usable_cover(&discovered, &config.base_url) {
                cover = discovered;
            }
        }
        doc.cover_url = cover;
    }
}

fn usable_cover(url: &str, base: &str) -> bool {
    if url.is_empty() || is_video_src(url) {
        return false;
    }
    is_remote_url(url) || url.starts_with(base) || url.starts_with('/')
}

fn site_view(
    root: &Path,
    config: &Config,
    copies: &mut Vec<CopiedFile>,
    warnings: &mut Vec<String>,
) -> Result<SiteView> {
    let mut avatar = config.avatar.clone();
    if !avatar.is_empty() && !is_remote_url(&avatar) {
        let mut session = MediaSession {
            root,
            source_dir: root,
            slug: "avatar",
            base_url: &config.base_url,
            media_dir: &config.media_dir,
            static_dir: &config.static_dir,
            warnings,
            copies,
        };
        let resolved = session.resolve(&avatar);
        if usable_cover(&resolved, &config.base_url) {
            avatar = resolved;
        }
    }
    let github = github_url(&config.github);
    Ok(SiteView {
        title: config.title.clone(),
        subtitle: config.subtitle.clone(),
        author: config.author.clone(),
        language: config.language.clone(),
        base_url: config.base_url.clone(),
        has_github: !github.is_empty(),
        github,
        has_avatar: !avatar.is_empty(),
        avatar,
        year: Local::now().format("%Y").to_string(),
    })
}

fn write_indexes(
    env: &Environment<'_>,
    output: &Path,
    site: &SiteView,
    pages: &[Document],
    cards: &[PostCard],
    config: &Config,
) -> Result<()> {
    let per_page = config.per_page.max(1);
    let total_pages = if cards.is_empty() {
        1
    } else {
        cards.len().div_ceil(per_page)
    };
    for page in 1..=total_pages {
        let start = (page - 1) * per_page;
        let end = (start + per_page).min(cards.len());
        let slice = if cards.is_empty() {
            &[][..]
        } else {
            &cards[start..end]
        };
        let path = if page == 1 {
            output.join("index.html")
        } else {
            output
                .join("page")
                .join(page.to_string())
                .join("index.html")
        };
        let canonical = absolute_url(&config.origin, &page_href(config, page));
        render_template(
            env,
            "index.html",
            &IndexPage {
                shell: shell(
                    config,
                    site,
                    pages,
                    "home",
                    "",
                    &description_of(&config.subtitle, &config.title),
                    "website",
                    "",
                    &canonical,
                ),
                posts: slice.to_vec(),
                page,
                total_pages,
                newer_url: if page > 1 {
                    page_href(config, page - 1)
                } else {
                    String::new()
                },
                older_url: if page < total_pages {
                    page_href(config, page + 1)
                } else {
                    String::new()
                },
            },
            &path,
        )?;
    }
    Ok(())
}

fn write_posts(
    env: &Environment<'_>,
    output: &Path,
    site: &SiteView,
    pages: &[Document],
    posts: &[Document],
    config: &Config,
) -> Result<()> {
    for (index, post) in posts.iter().enumerate() {
        let card = card(config, post);
        let newer = index
            .checked_sub(1)
            .map(|pos| neighbor(&posts[pos], config));
        let older = posts.get(index + 1).map(|doc| neighbor(doc, config));
        let og_image = absolute_media(&config.origin, &post.cover_url);
        render_template(
            env,
            "post.html",
            &PostPage {
                shell: shell(
                    config,
                    site,
                    pages,
                    "post",
                    &post.title,
                    &description_of(&post.summary, &post.title),
                    "article",
                    &og_image,
                    &absolute_url(&config.origin, &post_href(config, &post.slug)),
                ),
                post: PostBody {
                    card,
                    html: post.html.clone(),
                },
                newer,
                older,
            },
            &output.join("posts").join(&post.slug).join("index.html"),
        )?;
    }
    Ok(())
}

fn write_pages(
    env: &Environment<'_>,
    output: &Path,
    site: &SiteView,
    pages: &[Document],
    config: &Config,
) -> Result<()> {
    for page in pages {
        render_template(
            env,
            "page.html",
            &PostPage {
                shell: shell(
                    config,
                    site,
                    pages,
                    &page.slug,
                    &page.title,
                    &description_of(&page.summary, &page.title),
                    "website",
                    "",
                    &absolute_url(&config.origin, &page_public_href(config, &page.slug)),
                ),
                post: PostBody {
                    card: card(config, page),
                    html: page.html.clone(),
                },
                newer: None,
                older: None,
            },
            &output.join(&page.slug).join("index.html"),
        )?;
    }
    Ok(())
}

fn write_taxonomy(
    env: &Environment<'_>,
    output: &Path,
    site: &SiteView,
    pages: &[Document],
    cards: &[PostCard],
    config: &Config,
) -> Result<()> {
    let categories = group_terms(cards, true);
    let tags = group_terms(cards, false);
    write_term_index(
        env,
        output,
        site,
        pages,
        config,
        "categories",
        "分类",
        &categories,
    )?;
    write_term_index(env, output, site, pages, config, "tags", "标签", &tags)?;
    for term in categories.iter().chain(&tags) {
        let prefix = if term.kind == "category" {
            "categories"
        } else {
            "tags"
        };
        let current = if term.kind == "category" {
            "categories"
        } else {
            "tags"
        };
        render_template(
            env,
            "term.html",
            &TermPage {
                shell: shell(
                    config,
                    site,
                    pages,
                    current,
                    &term.name,
                    &format!("{} · {}", term.name, config.title),
                    "website",
                    "",
                    &absolute_url(
                        &config.origin,
                        &config.rooted(&format!("{prefix}/{}/", encode_segment(&term.slug))),
                    ),
                ),
                heading: term.name.clone(),
                intro: format!("{} 篇", term.posts.len()),
                posts: term.posts.clone(),
            },
            &output.join(prefix).join(&term.slug).join("index.html"),
        )?;
    }
    Ok(())
}

fn write_term_index(
    env: &Environment<'_>,
    output: &Path,
    site: &SiteView,
    pages: &[Document],
    config: &Config,
    folder: &str,
    heading: &str,
    terms: &[TermGroup],
) -> Result<()> {
    render_template(
        env,
        "terms.html",
        &TermsPage {
            shell: shell(
                config,
                site,
                pages,
                folder,
                heading,
                &format!("{heading} · {}", config.title),
                "website",
                "",
                &absolute_url(&config.origin, &config.rooted(&format!("{folder}/"))),
            ),
            heading: heading.to_string(),
            terms: terms
                .iter()
                .map(|term| TermLink {
                    name: term.name.clone(),
                    url: config.rooted(&format!("{folder}/{}/", encode_segment(&term.slug))),
                    count: term.posts.len(),
                })
                .collect(),
        },
        &output.join(folder).join("index.html"),
    )
}

fn write_archive(
    env: &Environment<'_>,
    output: &Path,
    site: &SiteView,
    pages: &[Document],
    cards: &[PostCard],
    config: &Config,
) -> Result<()> {
    let mut groups = Vec::<YearGroup>::new();
    for post in cards {
        let year = post.date_iso.chars().take(4).collect::<String>();
        if groups.last().map(|group| group.year.as_str()) != Some(year.as_str()) {
            groups.push(YearGroup {
                year,
                posts: Vec::new(),
            });
        }
        groups
            .last_mut()
            .expect("year group")
            .posts
            .push(post.clone());
    }
    render_template(
        env,
        "archive.html",
        &ArchivePage {
            shell: shell(
                config,
                site,
                pages,
                "archives",
                "归档",
                &format!("归档 · {}", config.title),
                "website",
                "",
                &absolute_url(&config.origin, &config.rooted("archives/")),
            ),
            total: cards.len(),
            groups,
        },
        &output.join("archives").join("index.html"),
    )
}

fn write_feed(output: &Path, config: &Config, posts: &[Document]) -> Result<()> {
    let updated = posts
        .iter()
        .map(|post| post.updated)
        .max()
        .map(feed_time)
        .unwrap_or_else(|| feed_time(Local::now().date_naive()));
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    xml.push_str("<feed xmlns=\"http://www.w3.org/2005/Atom\">\n");
    xml.push_str(&format!(
        "  <title>{}</title>\n",
        escape_html(&config.title)
    ));
    xml.push_str(&format!(
        "  <link href=\"{}\"/>\n",
        escape_html(&absolute_url(&config.origin, &config.base_url))
    ));
    xml.push_str(&format!(
        "  <link rel=\"self\" href=\"{}\"/>\n",
        escape_html(&absolute_url(&config.origin, &config.rooted("atom.xml")))
    ));
    xml.push_str(&format!("  <updated>{updated}</updated>\n"));
    xml.push_str(&format!(
        "  <id>{}</id>\n",
        escape_html(&absolute_url(&config.origin, &config.base_url))
    ));
    xml.push_str(&format!(
        "  <author><name>{}</name></author>\n",
        escape_html(if config.author.is_empty() {
            &config.title
        } else {
            &config.author
        })
    ));
    for post in posts {
        let url = absolute_url(&config.origin, &post_href(config, &post.slug));
        let content = absolutize_refs(&post.html, &config.origin);
        xml.push_str("  <entry>\n");
        xml.push_str(&format!(
            "    <title>{}</title>\n",
            escape_html(&post.title)
        ));
        xml.push_str(&format!("    <link href=\"{}\"/>\n", escape_html(&url)));
        xml.push_str(&format!("    <id>{}</id>\n", escape_html(&url)));
        xml.push_str(&format!(
            "    <updated>{}</updated>\n",
            feed_time(post.updated)
        ));
        xml.push_str(&format!(
            "    <summary>{}</summary>\n",
            escape_html(&post.summary)
        ));
        xml.push_str(&format!(
            "    <content type=\"html\">{}</content>\n",
            escape_html(&content)
        ));
        xml.push_str("  </entry>\n");
    }
    xml.push_str("</feed>\n");
    fs::write(output.join("atom.xml"), xml)?;
    Ok(())
}

fn write_sitemap(
    output: &Path,
    config: &Config,
    posts: &[Document],
    pages: &[Document],
    cards: &[PostCard],
) -> Result<()> {
    let mut urls = vec![
        config.base_url.clone(),
        config.rooted("archives/"),
        config.rooted("categories/"),
        config.rooted("tags/"),
    ];
    for page in pages {
        urls.push(page_public_href(config, &page.slug));
    }
    for post in posts {
        urls.push(post_href(config, &post.slug));
    }
    for card in cards {
        if !card.category_slug.is_empty() {
            urls.push(config.rooted(&format!(
                "categories/{}/",
                encode_segment(&card.category_slug)
            )));
        }
        for tag in &card.tags {
            urls.push(tag.url.clone());
        }
    }
    urls.sort();
    urls.dedup();
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for url in urls {
        xml.push_str(&format!(
            "  <url><loc>{}</loc></url>\n",
            escape_html(&absolute_url(&config.origin, &url))
        ));
    }
    xml.push_str("</urlset>\n");
    fs::write(output.join("sitemap.xml"), xml)?;
    Ok(())
}

fn group_terms(cards: &[PostCard], category: bool) -> Vec<TermGroup> {
    let mut groups: Vec<TermGroup> = Vec::new();
    for card in cards {
        if category {
            if card.category_slug.is_empty() {
                continue;
            }
            push_term(
                &mut groups,
                "category",
                &card.category,
                &card.category_slug,
                card,
            );
        } else {
            for tag in &card.tags {
                push_term(&mut groups, "tag", &tag.name, &tag.slug, card);
            }
        }
    }
    groups.sort_by(|left, right| left.name.cmp(&right.name));
    groups
}

fn push_term(groups: &mut Vec<TermGroup>, kind: &str, name: &str, slug: &str, card: &PostCard) {
    if let Some(group) = groups
        .iter_mut()
        .find(|group| group.kind == kind && group.slug == slug)
    {
        group.posts.push(card.clone());
        return;
    }
    groups.push(TermGroup {
        kind: kind.to_string(),
        name: name.to_string(),
        slug: slug.to_string(),
        posts: vec![card.clone()],
    });
}

fn card(config: &Config, doc: &Document) -> PostCard {
    PostCard {
        title: doc.title.clone(),
        url: match doc.kind {
            DocKind::Post => post_href(config, &doc.slug),
            DocKind::Page => page_public_href(config, &doc.slug),
        },
        date_iso: doc.date.format("%Y-%m-%d").to_string(),
        date_display: display_date(doc.date),
        category: doc.category.clone(),
        category_slug: doc.category_slug.clone(),
        category_url: if doc.category_slug.is_empty() {
            String::new()
        } else {
            config.rooted(&format!(
                "categories/{}/",
                encode_segment(&doc.category_slug)
            ))
        },
        summary: doc.summary.clone(),
        reading_minutes: doc.reading_minutes,
        tags: doc
            .tags
            .iter()
            .map(|tag| {
                let slug = crate::util::safe_segment(tag);
                TagLink {
                    name: tag.clone(),
                    slug: slug.clone(),
                    url: config.rooted(&format!("tags/{}/", encode_segment(&slug))),
                }
            })
            .collect(),
        cover: doc.cover_url.clone(),
    }
}

fn neighbor(doc: &Document, config: &Config) -> Neighbor {
    Neighbor {
        title: doc.title.clone(),
        url: post_href(config, &doc.slug),
    }
}

fn post_href(config: &Config, slug: &str) -> String {
    config.rooted(&format!("posts/{}/", encode_segment(slug)))
}

fn page_public_href(config: &Config, slug: &str) -> String {
    config.rooted(&format!("{}/", encode_segment(slug)))
}

fn page_href(config: &Config, page: usize) -> String {
    if page <= 1 {
        config.base_url.clone()
    } else {
        config.rooted(&format!("page/{page}/"))
    }
}

fn feed_time(date: chrono::NaiveDate) -> String {
    format!("{}T00:00:00Z", date.format("%Y-%m-%d"))
}

fn description_of(preferred: &str, fallback: &str) -> String {
    if preferred.trim().is_empty() {
        fallback.to_string()
    } else {
        preferred.to_string()
    }
}

fn absolute_media(origin: &str, url: &str) -> String {
    if url.is_empty() || is_remote_url(url) {
        url.to_string()
    } else {
        absolute_url(origin, url)
    }
}

fn github_url(value: &str) -> String {
    let value = value.trim().trim_matches('/');
    if value.is_empty() {
        return String::new();
    }
    if value.starts_with("http://") || value.starts_with("https://") {
        return value.to_string();
    }
    if let Some(rest) = value.strip_prefix("github.com/") {
        return format!("https://github.com/{rest}");
    }
    format!("https://github.com/{value}")
}

fn guard_page_slugs(pages: &mut [Document], warnings: &mut Vec<String>) {
    const RESERVED: &[&str] = &[
        "posts",
        "post",
        "page",
        "pages",
        "categories",
        "tags",
        "archives",
        "assets",
        "media",
        "static",
        "index",
        "404",
    ];
    let mut seen = std::collections::BTreeSet::new();
    for page in pages.iter_mut() {
        let mut slug = page.slug.clone();
        if RESERVED.contains(&slug.as_str()) {
            let renamed = format!("{slug}-page");
            warnings.push(format!(
                "页面《{}》的地址 {slug} 与站点路径冲突，已改为 {renamed}",
                page.title
            ));
            slug = renamed;
        }
        if seen.contains(&slug) {
            let mut index = 2;
            while seen.contains(&format!("{slug}-{index}")) {
                index += 1;
            }
            slug = format!("{slug}-{index}");
        }
        seen.insert(slug.clone());
        page.slug = slug;
    }
}

fn prepare_output(dir: &Path) -> Result<()> {
    if dir.exists() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if name == ".git" || name == ".gitignore" {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                fs::remove_dir_all(path)?;
            } else {
                fs::remove_file(path)?;
            }
        }
    } else {
        fs::create_dir_all(dir)?;
    }
    Ok(())
}

fn write_copies(output: &Path, copies: &[CopiedFile], warnings: &mut Vec<String>) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    for item in copies {
        let key = item.to_rel.to_string_lossy().to_string();
        if !seen.insert(key) || !item.from.is_file() {
            continue;
        }
        copy_file(&item.from, &output.join(&item.to_rel), warnings)?;
    }
    Ok(())
}

fn render_template(
    env: &Environment<'_>,
    name: &str,
    value: &impl Serialize,
    path: &Path,
) -> Result<()> {
    let template = env
        .get_template(name)
        .with_context(|| format!("读取模板 {name}"))?;
    let html = template
        .render(value)
        .with_context(|| format!("渲染模板 {name}"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, html).with_context(|| format!("写入 {}", path.display()))?;
    Ok(())
}

fn shell(
    config: &Config,
    site: &SiteView,
    pages: &[Document],
    current: &str,
    page_title: &str,
    description: &str,
    og_type: &str,
    og_image: &str,
    canonical: &str,
) -> Shell {
    let mut nav = vec![
        nav_item("首页", config.base_url.clone(), current == "home"),
        nav_item("归档", config.rooted("archives/"), current == "archives"),
        nav_item(
            "分类",
            config.rooted("categories/"),
            current == "categories",
        ),
    ];
    for page in pages {
        if page.nav {
            nav.push(nav_item(
                &page.title,
                page_public_href(config, &page.slug),
                current == page.slug,
            ));
        }
    }
    Shell {
        site: site.clone(),
        nav,
        page_title: page_title.to_string(),
        description: description.to_string(),
        canonical: canonical.to_string(),
        og_type: og_type.to_string(),
        og_image: og_image.to_string(),
    }
}

fn nav_item(title: &str, url: String, current: bool) -> NavItem {
    NavItem {
        title: title.to_string(),
        url,
        current,
    }
}

#[derive(Serialize, Clone)]
struct SiteView {
    title: String,
    subtitle: String,
    author: String,
    language: String,
    base_url: String,
    github: String,
    avatar: String,
    year: String,
    has_github: bool,
    has_avatar: bool,
}

#[derive(Serialize, Clone)]
struct NavItem {
    title: String,
    url: String,
    current: bool,
}

#[derive(Serialize, Clone)]
struct Shell {
    site: SiteView,
    nav: Vec<NavItem>,
    page_title: String,
    description: String,
    canonical: String,
    og_type: String,
    og_image: String,
}

#[derive(Serialize, Clone)]
struct TagLink {
    name: String,
    slug: String,
    url: String,
}

#[derive(Serialize, Clone)]
struct PostCard {
    title: String,
    url: String,
    date_iso: String,
    date_display: String,
    category: String,
    category_slug: String,
    category_url: String,
    summary: String,
    reading_minutes: u32,
    tags: Vec<TagLink>,
    cover: String,
}

#[derive(Serialize, Clone)]
struct PostBody {
    #[serde(flatten)]
    card: PostCard,
    html: String,
}

#[derive(Serialize, Clone)]
struct Neighbor {
    title: String,
    url: String,
}

#[derive(Serialize)]
struct IndexPage {
    #[serde(flatten)]
    shell: Shell,
    posts: Vec<PostCard>,
    page: usize,
    total_pages: usize,
    newer_url: String,
    older_url: String,
}

#[derive(Serialize)]
struct PostPage {
    #[serde(flatten)]
    shell: Shell,
    post: PostBody,
    #[serde(skip_serializing_if = "Option::is_none")]
    newer: Option<Neighbor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    older: Option<Neighbor>,
}

#[derive(Serialize)]
struct ArchivePage {
    #[serde(flatten)]
    shell: Shell,
    total: usize,
    groups: Vec<YearGroup>,
}

#[derive(Serialize)]
struct YearGroup {
    year: String,
    posts: Vec<PostCard>,
}

#[derive(Serialize)]
struct TermPage {
    #[serde(flatten)]
    shell: Shell,
    heading: String,
    intro: String,
    posts: Vec<PostCard>,
}

#[derive(Serialize)]
struct TermsPage {
    #[serde(flatten)]
    shell: Shell,
    heading: String,
    terms: Vec<TermLink>,
}

#[derive(Serialize)]
struct TermLink {
    name: String,
    url: String,
    count: usize,
}

#[derive(Clone)]
struct TermGroup {
    kind: String,
    name: String,
    slug: String,
    posts: Vec<PostCard>,
}

#[derive(Serialize)]
struct SimplePage {
    #[serde(flatten)]
    shell: Shell,
}
