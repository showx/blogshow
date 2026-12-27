use pulldown_cmark::{html, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use syntect::highlighting::ThemeSet;
use syntect::html::highlighted_html_for_string;
use syntect::parsing::SyntaxSet;

use crate::util::{escape_html, is_image_src, is_video_src};

pub struct Highlighter {
    syntax: SyntaxSet,
    themes: ThemeSet,
}

impl Highlighter {
    pub fn new() -> Self {
        Self {
            syntax: SyntaxSet::load_defaults_newlines(),
            themes: ThemeSet::load_defaults(),
        }
    }

    fn highlight(&self, lang: &str, code: &str) -> String {
        let token = lang.split_whitespace().next().unwrap_or("").trim();
        let syntax = if token.is_empty() {
            self.syntax.find_syntax_plain_text()
        } else {
            self.syntax
                .find_syntax_by_token(token)
                .or_else(|| self.syntax.find_syntax_by_extension(token))
                .unwrap_or_else(|| self.syntax.find_syntax_plain_text())
        };
        let theme = self
            .themes
            .themes
            .get("base16-ocean.dark")
            .or_else(|| self.themes.themes.values().next());
        if let Some(theme) = theme {
            if let Ok(html) = highlighted_html_for_string(code, &self.syntax, syntax, theme) {
                return html;
            }
        }
        let class = if token.is_empty() { "text" } else { token };
        format!(
            "<pre><code class=\"language-{}\">{}</code></pre>",
            escape_html(class),
            escape_html(code)
        )
    }
}

fn parser(input: &str) -> Parser<'_> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    Parser::new_ext(input, options)
}

#[derive(serde::Serialize)]
pub struct Heading {
    level: u8,
    title: String,
    offset: usize,
}

// Convert ordered parser byte positions to textarea UTF-16 offsets in one pass.
fn editor_offsets(input: &str) -> impl FnMut(usize) -> usize + '_ {
    let (mut byte, mut offset) = (0, 0);
    move |start| {
        offset += input[byte..start].encode_utf16().count();
        byte = start;
        offset
    }
}

pub fn outline(input: &str) -> Vec<Heading> {
    let mut headings = Vec::new();
    let mut active = None;
    let mut offset = editor_offsets(input);
    for (event, range) in parser(input).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                active = Some(Heading {
                    level: level as u8,
                    title: String::new(),
                    offset: offset(range.start),
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(heading) = active.take() {
                    headings.push(heading);
                }
            }
            _ => {
                if let Some(heading) = &mut active {
                    match event {
                        Event::Text(s) | Event::Code(s) => heading.title.push_str(&s),
                        Event::SoftBreak | Event::HardBreak => heading.title.push(' '),
                        _ => {}
                    }
                }
            }
        }
    }
    headings
}

pub fn render_markdown(input: &str, highlighter: &Highlighter) -> String {
    render_events(input, Some(highlighter), false)
}

pub fn render_preview(input: &str, highlighter: &Highlighter) -> String {
    render_events(input, Some(highlighter), true)
}

// The media scanner only needs references. Avoid loading syntect or expanding
// large code examples into thousands of highlighted spans.
pub(crate) fn render_for_media(input: &str) -> String {
    render_events(input, None, false)
}

fn source_marker(offset: usize) -> String {
    format!(r#"<span hidden data-source="{offset}"></span>"#)
}

fn render_events(input: &str, highlighter: Option<&Highlighter>, preview: bool) -> String {
    let mut events = Vec::new();
    let mut offset = editor_offsets(input);
    let mut section = 0;
    let mut image_offset = None;
    let mut in_image = false;
    let mut in_code = false;
    let mut alt = String::new();
    let mut dest = String::new();
    let mut title = String::new();
    let mut code = String::new();
    let mut lang = String::new();

    for (mut event, range) in parser(input).into_offset_iter() {
        if preview {
            if let Event::Start(Tag::Heading { attrs, .. }) = &mut event {
                attrs.push(("data-section".into(), Some(section.to_string().into())));
                section += 1;
            }
            if matches!(
                event,
                Event::Start(Tag::Paragraph | Tag::Item | Tag::Heading { .. })
            ) {
                events.push(event);
                let marker = source_marker(offset(range.start));
                events.push(Event::InlineHtml(marker.into()));
                continue;
            }
        }
        match event {
            Event::Start(Tag::Image {
                dest_url,
                title: image_title,
                ..
            }) => {
                in_image = true;
                image_offset = preview.then(|| offset(range.start));
                alt.clear();
                dest = dest_url.to_string();
                title = image_title.to_string();
            }
            Event::End(TagEnd::Image) => {
                in_image = false;
                let media = render_media(&dest, &title, &alt, image_offset);
                events.push(Event::Html(media.into()));
            }
            Event::Text(text) if in_image => alt.push_str(&text),
            Event::Code(text) if in_image => alt.push_str(&text),
            Event::Start(Tag::CodeBlock(kind)) => {
                in_code = true;
                if highlighter.is_none() {
                    continue;
                }
                code.clear();
                lang = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code = false;
                if let Some(highlighter) = highlighter {
                    events.push(Event::Html(highlighter.highlight(&lang, &code).into()));
                }
            }
            _ if highlighter.is_none() && (in_code || matches!(event, Event::Code(_))) => {}
            Event::Text(text) if in_code => code.push_str(&text),
            Event::SoftBreak | Event::HardBreak if in_code => code.push('\n'),
            other if in_image || in_code => drop(other),
            other => events.push(other),
        }
    }

    let mut html = String::new();
    html::push_html(&mut html, events.into_iter());
    html
}

fn render_media(dest: &str, title: &str, alt: &str, offset: Option<usize>) -> String {
    let dest = dest.trim();
    if dest.is_empty() {
        return String::new();
    }
    let poster = is_image_src(title);
    let caption = if poster {
        alt.trim()
    } else {
        let title = title.trim();
        if title.is_empty() {
            alt.trim()
        } else {
            title
        }
    };
    let dest_attr = escape_html(dest);
    let alt_attr = escape_html(alt.trim());
    let media = if is_video_src(dest) {
        let poster_attr = if poster {
            format!(" poster=\"{}\"", escape_html(title.trim()))
        } else {
            String::new()
        };
        let label = if alt.trim().is_empty() {
            caption
        } else {
            alt.trim()
        };
        let aria = if label.is_empty() {
            String::new()
        } else {
            format!(" aria-label=\"{}\"", escape_html(label))
        };
        format!(
            "<video controls playsinline preload=\"metadata\" src=\"{dest_attr}\"{poster_attr}{aria}>播放视频</video>"
        )
    } else {
        format!("<img src=\"{dest_attr}\" alt=\"{alt_attr}\" loading=\"lazy\">")
    };
    let marker = offset.map(source_marker).unwrap_or_default();
    if caption.is_empty() {
        format!("<span class=\"media-block\">{marker}{media}</span>")
    } else {
        format!(
            "<span class=\"media-block\">{marker}{media}<span class=\"caption\">{}</span></span>",
            escape_html(caption)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::render_media;

    #[test]
    fn preview_links_blocks_and_media_to_utf16_offsets_without_changing_site_html() {
        let input = "首段🌊\n\n## 小节\n\n- [ ] 任务\n- 第二项\n\n图文🌅 ![海](sea.jpg) ![浪](wave.mp4)\n\n```\n![示例](example.png)\n```\n";
        let highlighter = super::Highlighter::new();
        let preview = super::render_preview(input, &highlighter);
        let mut stripped = preview.replace(r#" data-section="0""#, "");
        for (prefix, text) in [
            ("<p>", "首段"),
            (r#"<h2 data-section="0">"#, "## 小节"),
            ("<li>", "- [ ]"),
            ("<li>", "- 第二项"),
            ("<p>", "图文"),
            (r#"<span class="media-block">"#, "![海]"),
            (r#"<span class="media-block">"#, "![浪]"),
        ] {
            let offset = input[..input.find(text).unwrap()].encode_utf16().count();
            let marker = format!(r#"<span hidden data-source="{offset}"></span>"#);
            assert!(preview.contains(&format!("{prefix}{marker}")), "{preview}");
            stripped = stripped.replace(&marker, "");
        }
        let site = super::render_markdown(input, &highlighter);
        assert!(!site.contains("data-source"));
        assert_eq!(stripped, site);
    }

    #[test]
    fn media_rendering_omits_code_and_preserves_links_and_posters() {
        let input = "`<img src=\"inline.jpg\">`\n\n```html\n<img src=\"block.jpg\">\n```\n\n    ![](indent.jpg)\n\n![视频](clip.mp4 \"still.jpg\") [下载](download.png)\n";
        let html = super::render_for_media(input);
        for excluded in [
            "inline.jpg",
            "block.jpg",
            "indent.jpg",
            "<pre",
            "data-source",
        ] {
            assert!(!html.contains(excluded), "{html}");
        }
        for included in [
            r#"src="clip.mp4""#,
            r#"poster="still.jpg""#,
            r#"href="download.png""#,
        ] {
            assert!(html.contains(included), "{html}");
        }
    }

    #[test]
    fn outline_uses_editor_offsets_and_only_markdown_headings() {
        let md = "海浪🌊\n\n## **海边**的 `代码`\n\n```\n## 示例\n```\n\n[归程](/c)\n====\n";
        let headings = super::outline(md);
        assert_eq!(headings.len(), 2);
        assert_eq!(headings[0].level, 2);
        assert_eq!(headings[0].title, "海边的 代码");
        assert_eq!(headings[0].offset, 6);
        assert_eq!(headings[1].title, "归程");
        assert_eq!(
            headings[1].offset,
            md[..md.find('[').unwrap()].encode_utf16().count()
        );
        let highlighter = super::Highlighter::new();
        assert!(super::render_preview(md, &highlighter).contains(r#"<h1 data-section="1">"#));
        assert!(!super::render_markdown(md, &highlighter).contains("data-section"));
    }

    #[test]
    fn video_extension_becomes_player() {
        let html = render_media("../media/demo.mp4", "演示", "片子", None);
        assert!(html.contains("<video"));
        assert!(html.contains("controls"));
        assert!(html.contains("preload=\"metadata\""));
        assert!(html.contains("演示"));
        let with_poster = render_media("clip.mp4", "cover.jpg", "说明", None);
        assert!(with_poster.contains("poster=\"cover.jpg\""));
        assert!(with_poster.contains("说明"));
    }

    #[test]
    fn image_stays_image() {
        let html = render_media("../media/hello.svg", "", "示例图", None);
        assert!(html.contains("<img"));
        assert!(!html.contains("<video"));
        assert!(html.contains("alt=\"示例图\""));
    }
}
