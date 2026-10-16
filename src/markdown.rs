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

pub fn render_markdown(input: &str, highlighter: &Highlighter) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    let parser = Parser::new_ext(input, options);
    let mut events = Vec::new();
    let mut in_image = false;
    let mut in_code = false;
    let mut alt = String::new();
    let mut dest = String::new();
    let mut title = String::new();
    let mut code = String::new();
    let mut lang = String::new();

    for event in parser {
        match event {
            Event::Start(Tag::Image {
                dest_url,
                title: image_title,
                ..
            }) => {
                in_image = true;
                alt.clear();
                dest = dest_url.to_string();
                title = image_title.to_string();
            }
            Event::End(TagEnd::Image) => {
                in_image = false;
                events.push(Event::Html(render_media(&dest, &title, &alt).into()));
            }
            Event::Text(text) if in_image => alt.push_str(&text),
            Event::Code(text) if in_image => alt.push_str(&text),
            Event::Start(Tag::CodeBlock(kind)) => {
                in_code = true;
                code.clear();
                lang = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code = false;
                events.push(Event::Html(highlighter.highlight(&lang, &code).into()));
            }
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

fn render_media(dest: &str, title: &str, alt: &str) -> String {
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
    if caption.is_empty() {
        format!("<span class=\"media-block\">{media}</span>")
    } else {
        format!(
            "<span class=\"media-block\">{media}<span class=\"caption\">{}</span></span>",
            escape_html(caption)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::render_media;

    #[test]
    fn video_extension_becomes_player() {
        let html = render_media("../media/demo.mp4", "演示", "片子");
        assert!(html.contains("<video"));
        assert!(html.contains("controls"));
        assert!(html.contains("preload=\"metadata\""));
        assert!(html.contains("演示"));
        let with_poster = render_media("clip.mp4", "cover.jpg", "说明");
        assert!(with_poster.contains("poster=\"cover.jpg\""));
        assert!(with_poster.contains("说明"));
    }

    #[test]
    fn image_stays_image() {
        let html = render_media("../media/hello.svg", "", "示例图");
        assert!(html.contains("<img"));
        assert!(!html.contains("<video"));
        assert!(html.contains("alt=\"示例图\""));
    }
}
