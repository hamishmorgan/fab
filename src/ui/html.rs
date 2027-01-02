//! HTML that the UI builds. Text from the store and the run files goes in only through
//! [`Html::text`], which removes the token of the agent and escapes the text. Markup goes in only
//! as a literal of the code.

use crate::sandbox::redact;

/// A page in the making.
pub struct Html<'a> {
    out: String,
    token: &'a str,
}

impl<'a> Html<'a> {
    pub fn new(token: &'a str) -> Html<'a> {
        Html {
            out: String::new(),
            token,
        }
    }

    /// Adds markup. Only a literal of the code is markup.
    pub fn raw(&mut self, markup: &'static str) -> &mut Self {
        self.out.push_str(markup);
        self
    }

    /// Adds text, without the token, and escaped.
    pub fn text(&mut self, text: &str) -> &mut Self {
        self.out.push_str(&escape(&redact(text, self.token)));
        self
    }

    /// Adds a link to a path of the UI, or to a URL, with text.
    pub fn link(&mut self, href: &str, text: &str) -> &mut Self {
        self.raw("<a href=\"")
            .text(href)
            .raw("\">")
            .text(text)
            .raw("</a>")
    }

    /// The HTML of a whole page, with a title, a menu, and the body.
    pub fn page(&self, title: &str) -> String {
        let mut page = Html::new(self.token);
        page.raw("<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>")
            .text(title)
            .raw("</title><style>")
            .raw(STYLE)
            .raw("</style></head><body><nav><a href=\"/\">Overview</a> <a href=\"/tasks\">Tasks</a> <a href=\"/decisions\">Decisions</a> <a href=\"/merged\">Merged</a> <a href=\"/routines\">Routines</a> <a href=\"/projects\">Projects</a> <a href=\"/events\">Events</a></nav><h1>")
            .text(title)
            .raw("</h1>\n");
        page.out.push_str(&self.out);
        page.raw("</body></html>\n");
        page.out
    }

    /// The HTML so far.
    #[cfg(test)]
    pub fn finish(self) -> String {
        self.out
    }
}

const STYLE: &str = "body{font-family:sans-serif;max-width:70em;margin:1em auto;padding:0 1em}\
nav a{margin-right:1em}pre{white-space:pre-wrap;word-break:break-word;background:#f4f4f4;padding:.5em}\
table{border-collapse:collapse}td,th{border-bottom:1px solid #ddd;padding:.2em .5em;text-align:left;vertical-align:top}\
.text{white-space:pre-wrap;word-break:break-word}details{margin:.3em 0}summary{cursor:pointer}.role{font-weight:bold;margin-top:1em}\
.note{color:#666;margin:.3em 0}.alert{color:#b00;font-weight:bold}";

/// Escapes text for HTML, in text and in the value of an attribute in quotes.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped() {
        let mut html = Html::new("");
        html.text("<script>alert('x') & \"y\"</script>");
        assert_eq!(
            html.finish(),
            "&lt;script&gt;alert(&#39;x&#39;) &amp; &quot;y&quot;&lt;/script&gt;"
        );
    }

    #[test]
    fn text_has_no_token() {
        let mut html = Html::new("TOKEN-VALUE");
        html.text("a TOKEN-VALUE b")
            .link("/x?TOKEN-VALUE", "TOKEN-VALUE");
        let out = html.finish();
        assert!(!out.contains("TOKEN-VALUE"), "{out}");
        assert!(out.starts_with("a [the token of the agent] b"), "{out}");
    }

    #[test]
    fn a_page_escapes_its_title() {
        let page = Html::new("").page("<b>");
        assert!(page.contains("<title>&lt;b&gt;</title>"), "{page}");
        assert!(!page.contains("<b>"), "{page}");
    }
}
