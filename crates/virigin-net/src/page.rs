//! A page fetched from the web, as the recovery's browser shows it: the
//! words the markup holds, in the order they are read, and where the links
//! among them lead. Nothing of a page's look is kept: the words and the
//! places are what a page can be worked with here.

/// The most lines a page shows. What lies past them is left out; a page
/// that long is one to read in a browser, not here.
pub const MAX_LINES: usize = 400;

/// The most characters a line shows. The rest of it is cut.
pub const MAX_CHARS: usize = 220;

/// The most characters of a link's address kept.
const MAX_LINK: usize = 2000;

/// The most of a page's markup read. Past it a page is cut.
const MAX_HTML: usize = 4 << 20;

/// A page as the browser shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// Where it was fetched from, as it was asked for.
    pub url: String,
    /// What its title says, where the markup names one.
    pub title: String,
    /// Its words, a line at a time.
    pub lines: Vec<Line>,
}

/// One line of a page's words, and the links among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub links: Vec<Link>,
    /// How the line stands in the page's own structure: a heading, a list
    /// item, or the running words of a paragraph.
    pub kind: Kind,
    /// The line's words split where their look changes: a link's words, the
    /// words of bold text, and plain words. Empty for plain lines, whose
    /// `text` alone carries everything.
    pub spans: Vec<Span>,
}

/// A run of a line's words that share one look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    /// Where these words lead, when they are a link.
    pub url: Option<String>,
    /// Whether the words stand as bold text.
    pub bold: bool,
}

/// The words being read with one look, and the runs finished so far.
#[derive(Default)]
struct Runs {
    done: Vec<Span>,
    text: String,
    url: Option<String>,
    bold: bool,
}

impl Runs {
    /// The words read so far stand as one run, of the look they carry.
    fn flush(&mut self) {
        if !self.text.is_empty() {
            self.done.push(Span {
                text: words(&self.text),
                url: self.url.clone(),
                bold: self.bold,
            });
            self.text = String::new();
        }
    }

    /// The runs finished, the one being read ended with them.
    fn take(&mut self) -> Vec<Span> {
        self.flush();
        std::mem::take(&mut self.done)
    }

    /// Words of one look join the run being read; a change of look ends it.
    fn put(&mut self, text: &str, url: Option<String>, bold: bool) {
        if !self.text.is_empty() && (url != self.url || bold != self.bold) {
            self.flush();
            self.url = url.clone();
            self.bold = bold;
        }
        if self.text.is_empty() {
            self.url = url.clone();
            self.bold = bold;
        }
        self.text.push_str(text);
    }
}

/// How a line stands in the page's structure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The running words of a paragraph.
    Text,
    /// A heading, of the level its tag names (h1 = 1 … h6 = 6).
    Heading(u8),
    /// A list item, `depth` lists deep.
    Bullet(usize),
}

/// A link among a line's words: what it says, and where it leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub text: String,
    pub url: String,
}

impl Page {
    /// The places its links lead to, each once, in the order they are read.
    pub fn places(&self) -> Vec<Link> {
        let mut out: Vec<Link> = Vec::new();
        for line in &self.lines {
            for link in &line.links {
                if !out.iter().any(|kept| kept.url == link.url) {
                    out.push(link.clone());
                }
            }
        }
        out
    }
}

/// The words the markup holds, read as the page at the address asked for
/// shows them: tags that end a line end one, a link's words lead where its
/// address does, and the rest of the markup is left out.
pub fn parse(asked: &str, html: &str) -> Page {
    let mut page = Page { url: asked.to_string(), title: String::new(), lines: Vec::new() };
    if html.len() > MAX_HTML {
        // A page cut short still shows what of it came.
        let mut cut = MAX_HTML;
        while cut > 0 && !html.is_char_boundary(cut) {
            cut -= 1;
        }
        return read(&mut page, &html[..cut]);
    }
    read(&mut page, html)
}

/// Read the words of a page into it, and give it back with its title found
/// where the markup names none of its own.
fn read(page: &mut Page, html: &str) -> Page {
    let mut line = String::new();
    let mut links: Vec<Link> = Vec::new();
    // Where the link being read leads, and what of it has been said.
    let mut link: Option<String> = None;
    let mut said = String::new();
    let mut in_title = false;
    // The heading level whose words are being read, if any, and how deep
    // the lists being read are nested.
    let mut heading: u8 = 0;
    let mut list_depth: usize = 0;
    let mut item = false;
    // How many bold tags are open around the words being read.
    let mut bold_depth: usize = 0;
    // The words read so far, split where their look changes.
    let mut runs = Runs::default();
    let bytes = html.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let Some(offset) = find(bytes, i + 1, b'>') else { break };
            let end = i + 1 + offset;
            let tag = &html[i + 1..end];
            i = end + 1;
            // A comment holds no words a page shows.
            if tag.starts_with("!--") {
                match find(bytes, i, b'>') {
                    Some(offset) => i += offset + 1,
                    None => i = bytes.len(),
                }
                continue;
            }
            if tag.starts_with('!') || tag.starts_with('?') {
                continue;
            }
            let (closing, body) = match tag.strip_prefix('/') {
                Some(body) => (true, body),
                None => (false, tag),
            };
            let name_end = body.find(|c: char| c.is_ascii_whitespace() || c == '/').unwrap_or(body.len());
            let name = body[..name_end].to_ascii_lowercase();
            // A script, a style and a template hold no words a page shows.
            if !closing && matches!(name.as_str(), "script" | "style" | "template" | "noscript") {
                i = skip_element(html, i, &name);
                continue;
            }
            match name.as_str() {
                "title" => {
                    if closing {
                        in_title = false;
                        page.title = words(&page.title);
                    } else {
                        in_title = true;
                    }
                }
                "a" => {
                    // A link's words stay on the line they are in, which
                    // keeps where the link leads: the words read on, and the
                    // place is one to go to from them.
                    if closing {
                        if let Some(url) = link.take() {
                            links.push(Link { text: words(&said), url });
                        }
                        said.clear();
                    } else if link.is_none() {
                        link = body.find("href").and_then(|at| attribute(&body[at..])).and_then(|href| absolute(&page.url, &href));
                    }
                }
                "b" | "strong" => {
                    if closing {
                        bold_depth = bold_depth.saturating_sub(1);
                    } else {
                        bold_depth += 1;
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    // A heading's words stand as one block of their own, at
                    // the level the tag names.
                    let level: u8 = name[1..].parse().unwrap_or(6);
                    if closing {
                        push(page, &mut line, &mut links, &mut runs, Kind::Heading(level));
                        heading = 0;
                    } else {
                        push(page, &mut line, &mut links, &mut runs, Kind::Text);
                        heading = level;
                    }
                }
                "ul" | "ol" => {
                    push(page, &mut line, &mut links, &mut runs, if item { Kind::Bullet(list_depth) } else { Kind::Text });
                    if closing {
                        list_depth = list_depth.saturating_sub(1);
                    } else {
                        list_depth += 1;
                    }
                }
                "li" => {
                    push(page, &mut line, &mut links, &mut runs, if item { Kind::Bullet(list_depth) } else { Kind::Text });
                    if !closing {
                        heading = 0;
                    }
                }
                _ if closing && is_block(&name) => {
                    push(page, &mut line, &mut links, &mut runs, if item { Kind::Bullet(list_depth) } else { Kind::Text });
                }
                _ if !closing && (is_block(&name) || name == "br" || name == "hr") => {
                    push(page, &mut line, &mut links, &mut runs, Kind::Text);
                }
                _ => {}
            }
            continue;
        }
        let offset = find(bytes, i, b'<').unwrap_or(bytes.len() - i);
        let text = &html[i..i + offset];
        i += offset;
        let text = decode(text);
        if in_title {
            page.title.push_str(&text);
        } else {
            runs.put(&text, link.clone(), bold_depth > 0);
            line.push_str(&text);
            if link.is_some() {
                said.push_str(&text);
            }
        }
    }
    push(page, &mut line, &mut links, &mut runs, if item { Kind::Bullet(list_depth) } else { Kind::Text });
    if page.title.is_empty() {
        page.title = page.lines.iter().map(|l| l.text.as_str()).find(|t| !t.is_empty()).unwrap_or_default().chars().take(80).collect();
    }
    page.lines.truncate(MAX_LINES);
    page.clone()
}

/// Where the element named whose words begin at from ends: past its own
/// closing tag's own end.
fn skip_element(html: &str, from: usize, name: &str) -> usize {
    let closing = format!("</{name}");
    let lowered = html.to_ascii_lowercase();
    let Some(at) = lowered.get(from..).and_then(|rest| rest.find(&closing)) else { return html.len() };
    let after = from + at + closing.len();
    match html.as_bytes().get(after..).and_then(|rest| rest.iter().position(|&b| b == b'>')) {
        Some(offset) => after + offset + 1,
        None => html.len(),
    }
}

/// Whether a tag named ends the line it is in.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div" | "li" | "ul" | "ol" | "tr" | "td" | "th" | "table" | "section" | "article" | "header" | "footer" | "blockquote" | "pre"
            | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "form" | "label" | "option" | "select"
    )
}

/// The words of a line as it is shown: its spaces made single, and its
/// ends trimmed.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn push(page: &mut Page, line: &mut String, links: &mut Vec<Link>, runs: &mut Runs, kind: Kind) {
    let text = words(line);
    line.clear();
    let mut links = std::mem::take(links);
    let spans = runs.take();
    if text.is_empty() || page.lines.len() >= MAX_LINES {
        return;
    }
    // A block longer than a line holds is shown on the lines it takes rather
    // than cut where the first ends: a page's paragraphs are seldom short.
    // The break falls on a space where one lies in reach, so no word is split.
    // A line with looks of its own keeps them, and is not wrapped here: its
    // runs are drawn as one row on the screen.
    let mut rest = text.as_str();
    loop {
        let mut cut = rest.char_indices().nth(MAX_CHARS).map_or(rest.len(), |(at, _)| at);
        if cut < rest.len()
            && let Some(space) = rest[..cut].rfind(char::is_whitespace)
            && space > 0
        {
            cut = space + rest[space..].chars().next().map_or(1, char::len_utf8);
        }
        let (head, tail) = rest.split_at(cut);
        let chunk_spans = if rest.len() == text.len() { spans.clone() } else { Vec::new() };
        page.lines.push(Line { text: head.to_string(), links: std::mem::take(&mut links), kind, spans: chunk_spans });
        rest = tail.trim_start();
        if rest.is_empty() || !spans.is_empty() {
            break;
        }
    }
}

/// Where the href attribute of a tag's body points.
fn attribute(body: &str) -> Option<String> {
    let rest = body.strip_prefix("href")?;
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let (quote, rest) = match rest.chars().next()? {
        c @ ('"' | '\'') => (Some(c), &rest[1..]),
        _ => (None, rest),
    };
    let value = match quote {
        Some(quote) => rest.split(quote).next()?,
        None => rest.split_whitespace().next()?,
    };
    Some(decode(value))
}

/// Where a link leads from the page at the address base is, or nothing
/// where it leads nowhere a page can be fetched from.
pub fn absolute(base: &str, link: &str) -> Option<String> {
    let link = link.trim();
    if link.is_empty() || link.len() > MAX_LINK {
        return None;
    }
    if link.starts_with('#') || link.starts_with("javascript:") || link.starts_with("mailto:") || link.starts_with("tel:") {
        return None;
    }
    let scheme = scheme(base)?;
    if let Some(rest) = link.strip_prefix("//") {
        return Some(format!("{scheme}://{}", without_fragment(rest)));
    }
    if link.starts_with("http://") || link.starts_with("https://") {
        return Some(without_fragment(link));
    }
    let host = host(base)?;
    if let Some(path) = link.strip_prefix('/') {
        return Some(format!("{scheme}://{host}/{}", without_fragment(path)));
    }
    // A relative link is read from the folder the page is in, so the folder
    // and the link are taken out of their dot parts together.
    let here = base.split('#').next().unwrap_or(base);
    let here = here.split('?').next().unwrap_or(here);
    let rest = here.strip_prefix(&format!("{scheme}://{host}")).unwrap_or(here);
    let dir = rest.rsplit_once('/').map_or("", |(dir, _)| dir);
    let path = join(&format!("{dir}/{}", without_fragment(link)));
    Some(if path.is_empty() { format!("{scheme}://{host}/") } else { format!("{scheme}://{host}/{path}") })
}

fn without_fragment(url: &str) -> String {
    url.split('#').next().unwrap_or(url).to_string()
}

fn scheme(url: &str) -> Option<&str> {
    url.split_once("://").map(|(scheme, _)| scheme).filter(|scheme| *scheme == "http" || *scheme == "https")
}

fn host(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    Some(rest.split(['/', '?', '#']).next().unwrap_or(rest))
}

/// A relative path with its own dot parts taken out.
fn join(link: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out.join("/")
}

/// The words the text holds, with the entities a page writes for the marks
/// no tag can hold.
fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let end = tail.find(';').filter(|end| *end <= 10);
        let Some(end) = end else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let name = &tail[1..end];
        let decoded = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" | "mdash" => Some('-'),
            _ => {
                let digits = name.strip_prefix('#').map(|code| code.strip_prefix(['x', 'X']).map_or((code, 10u32), |hex| (hex, 16u32)));
                digits.and_then(|(code, radix)| u32::from_str_radix(code, radix).ok()).and_then(char::from_u32)
            }
        };
        match decoded {
            Some(c) => out.push(c),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Where the byte sought first lies in bytes from the place given.
fn find(bytes: &[u8], from: usize, needle: u8) -> Option<usize> {
    bytes.get(from..)?.iter().position(|&b| b == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_a_page_come_out_a_line_at_a_time() {
        let html = "<html><head><title> A page </title></head><body>\
            <h1>Title</h1><p>One <b>two</b> three</p><div>Four</div><script>var x = '<p>no</p>';</script></body></html>";
        let page = parse("http://example.com/", html);
        assert_eq!(page.title, "A page");
        assert_eq!(page.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["Title", "One two three", "Four"]);
    }

    #[test]
    fn a_link_keeps_where_it_leads_and_the_words_it_holds() {
        let html = "<p>See <a href=\"/a/b?x=1\">the page</a> and <a href=\"https://other.example/y\">that one</a>.</p>";
        let page = parse("https://example.com/dir/here", html);
        assert_eq!(page.lines.len(), 1);
        assert_eq!(page.lines[0].text, "See the page and that one.");
        let places = page.places();
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].url, "https://example.com/a/b?x=1");
        assert_eq!(places[0].text, "the page");
        assert_eq!(places[1].url, "https://other.example/y");
        assert_eq!(places[1].text, "that one");
    }

    #[test]
    fn marks_a_page_writes_for_letters_are_read_back() {
        let page = parse("http://e/", "<p>a &amp; b &lt;c&gt; &#65;&#x42; &nbsp;d</p>");
        assert_eq!(page.lines[0].text, "a & b <c> AB d");
    }

    #[test]
    fn a_link_leads_where_its_address_says_from_the_page_it_is_on() {
        let base = "https://example.com/dir/page.html";
        assert_eq!(absolute(base, "other.html").as_deref(), Some("https://example.com/dir/other.html"));
        assert_eq!(absolute(base, "../up.html").as_deref(), Some("https://example.com/up.html"));
        assert_eq!(absolute(base, "/root.html").as_deref(), Some("https://example.com/root.html"));
        assert_eq!(absolute(base, "//cdn.example/x").as_deref(), Some("https://cdn.example/x"));
        assert_eq!(absolute(base, "#top"), None);
        assert_eq!(absolute(base, "javascript:void(0)"), None);
        assert_eq!(absolute("no-scheme/page", "/a"), None);
    }

    #[test]
    fn a_page_of_only_markup_says_so_with_no_lines() {
        let page = parse("http://e/", "<html><body><script>x</script></body></html>");
        assert!(page.lines.is_empty());
        assert_eq!(page.title, "");
    }

    #[test]
    fn a_long_paragraph_continues_on_the_next_line_instead_of_being_cut() {
        let para = "x".repeat(MAX_CHARS * 2 + 7);
        let page = parse("http://e/", &format!("<p>{para}</p>"));
        assert_eq!(page.lines.len(), 3, "the paragraph takes the three lines it holds");
        let all: String = page.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(all, para, "no word of the paragraph is lost");
        assert!(page.lines.iter().all(|l| l.text.chars().count() <= MAX_CHARS));
    }
}
