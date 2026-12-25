pub const HTML_BYTES_MAX: usize = 2 * 1024 * 1024;
pub const TEXT_CHARS_MAX: usize = 16_384;
pub const HEADINGS_MAX: usize = 50;
pub const LINKS_MAX: usize = 100;

const LINE_CHARS_MAX: usize = 300;
const ENTITY_BYTES_MAX: usize = 10;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Page {
    pub title: Option<String>,
    pub description: Option<String>,
    pub language: Option<String>,
    pub headings: Vec<String>,
    pub links: Vec<String>,
    pub text: String,
    pub cut: bool,
    pub redacted: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tag<'a> {
    name: &'a str,
    closing: bool,
    attributes: &'a str,
}

fn hides_content(name: &str) -> bool {
    ["script", "style", "noscript", "template", "svg", "textarea"]
        .iter()
        .any(|hidden| name.eq_ignore_ascii_case(hidden))
}

fn is_heading(name: &str) -> bool {
    ["h1", "h2", "h3"].iter().any(|heading| name.eq_ignore_ascii_case(heading))
}

fn is_inline(name: &str) -> bool {
    ["a", "abbr", "b", "code", "em", "i", "small", "span", "strong", "sub", "sup", "u"]
        .iter()
        .any(|inline| name.eq_ignore_ascii_case(inline))
}

fn tag_end(html: &str) -> Option<usize> {
    let mut quote = None;
    for (index, byte) in html.bytes().enumerate() {
        match (quote, byte) {
            (None, b'>') => return Some(index),
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(open), _) if open == byte => quote = None,
            _ => {},
        }
    }
    None
}

fn tag(inner: &str) -> Tag<'_> {
    let (closing, inner) = inner.strip_prefix('/').map_or((false, inner), |rest| (true, rest));
    let end = inner
        .find(|found: char| found.is_ascii_whitespace() || found == '/')
        .unwrap_or(inner.len());
    Tag { name: &inner[..end], closing, attributes: &inner[end..] }
}

fn attribute(attributes: &str, wanted: &str) -> Option<String> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start_matches(|found: char| found.is_ascii_whitespace() || found == '/');
        if rest.is_empty() {
            return None;
        }
        let name_end = rest
            .char_indices()
            .skip(1)
            .find(|(_, found)| found.is_ascii_whitespace() || matches!(found, '=' | '/'))
            .map_or(rest.len(), |(index, _)| index);
        let name = &rest[..name_end];
        rest = rest[name_end..].trim_start();
        let value = match rest.strip_prefix('=') {
            None => "",
            Some(after) => {
                let after = after.trim_start();
                let quoted = ['"', '\'']
                    .iter()
                    .find_map(|quote| Some((after.strip_prefix(*quote)?, *quote)));
                let (value, left) = match quoted {
                    Some((inner, quote)) => inner.split_once(quote).unwrap_or((inner, "")),
                    None => after.split_at(
                        after
                            .find(|found: char| found.is_ascii_whitespace())
                            .unwrap_or(after.len()),
                    ),
                };
                rest = left;
                value
            },
        };
        if name.eq_ignore_ascii_case(wanted) {
            return Some(decoded(value));
        }
    }
}

fn entity(name: &str) -> Option<char> {
    let numeric = name.strip_prefix('#').map(|digits| match digits.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => digits.parse(),
    });
    match numeric {
        Some(code) => code.ok().and_then(char::from_u32).filter(|found| !found.is_control()),
        None => match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => None,
        },
    }
}

fn decoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let found = rest
            .bytes()
            .take(ENTITY_BYTES_MAX + 1)
            .position(|byte| byte == b';')
            .and_then(|end| Some((entity(&rest[..end])?, end)));
        match found {
            Some((character, end)) => {
                out.push(character);
                rest = &rest[end + 1..];
            },
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Reader {
    page: Page,
    text: String,
    captured: Option<(String, String)>,
}

impl Reader {
    fn clean(&mut self, raw: &str) -> String {
        let clean = sentinel::redact::redact(&collapsed(raw));
        self.page.redacted += clean.count;
        crate::answer::clipped(&clean.text, LINE_CHARS_MAX)
    }

    fn words(&mut self, raw: &str) {
        let words = decoded(raw);
        self.text.push_str(&words);
        if let Some((_, captured)) = &mut self.captured {
            captured.push_str(&words);
        }
    }

    fn close_capture(&mut self) {
        let Some((name, words)) = self.captured.take() else {
            return;
        };
        let words = self.clean(&words);
        if words.is_empty() {
            return;
        }
        if name.eq_ignore_ascii_case("title") {
            self.page.title.get_or_insert(words);
        } else if self.page.headings.len() < HEADINGS_MAX {
            self.page.headings.push(format!("{}: {words}", name.to_ascii_lowercase()));
        } else {
            self.page.cut = true;
        }
    }

    fn meta(&mut self, attributes: &str) {
        let named = attribute(attributes, "name")
            .is_some_and(|name| name.eq_ignore_ascii_case("description"));
        if named && let Some(content) = attribute(attributes, "content") {
            let content = self.clean(&content);
            self.page.description.get_or_insert(content);
        }
    }

    fn link(&mut self, attributes: &str) {
        let Some(target) = attribute(attributes, "href") else {
            return;
        };
        let target = self.clean(&target);
        if target.is_empty() || self.page.links.contains(&target) {
            return;
        }
        if self.page.links.len() < LINKS_MAX {
            self.page.links.push(target);
        } else {
            self.page.cut = true;
        }
    }

    fn tag(&mut self, tag: Tag<'_>) {
        if !is_inline(tag.name) {
            self.text.push('\n');
        }
        let captures = is_heading(tag.name) || tag.name.eq_ignore_ascii_case("title");
        if captures {
            self.close_capture();
            if !tag.closing {
                self.captured = Some((tag.name.to_owned(), String::new()));
            }
            return;
        }
        if tag.closing {
            return;
        }
        if tag.name.eq_ignore_ascii_case("html") {
            let language = attribute(tag.attributes, "lang").map(|found| self.clean(&found));
            self.page.language = language;
        } else if tag.name.eq_ignore_ascii_case("meta") {
            self.meta(tag.attributes);
        } else if tag.name.eq_ignore_ascii_case("a") {
            self.link(tag.attributes);
        }
    }

    fn finish(mut self) -> Page {
        self.close_capture();
        let lines: Vec<String> =
            self.text.lines().map(collapsed).filter(|line| !line.is_empty()).collect();
        let clean = sentinel::redact::redact(&lines.join("\n"));
        self.page.redacted += clean.count;
        self.page.cut |= clean.text.chars().nth(TEXT_CHARS_MAX).is_some();
        self.page.text = crate::answer::clipped(&clean.text, TEXT_CHARS_MAX);
        self.page
    }
}

fn after_closing<'a>(html: &'a str, name: &str) -> &'a str {
    let mut rest = html;
    while let Some(at) = rest.find("</") {
        rest = &rest[at + 2..];
        let matches = rest.get(..name.len()).is_some_and(|found| found.eq_ignore_ascii_case(name));
        if matches {
            return rest.find('>').map_or("", |end| &rest[end + 1..]);
        }
    }
    ""
}

#[must_use]
pub fn read(html: &str) -> Page {
    let mut reader = Reader::default();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        reader.words(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        if !rest.starts_with(|found: char| found.is_ascii_alphabetic() || "/!?".contains(found)) {
            reader.words("<");
            continue;
        }
        let Some(end) = tag_end(rest) else {
            rest = "";
            break;
        };
        let found = tag(&rest[..end]);
        let selfclosing = found.attributes.trim_end().ends_with('/');
        rest = &rest[end + 1..];
        if hides_content(found.name) && !found.closing && !selfclosing {
            rest = after_closing(rest, found.name);
            reader.text.push('\n');
            continue;
        }
        reader.tag(found);
    }
    reader.words(rest);
    reader.finish()
}

#[must_use]
pub fn read_plain(text: &str) -> Page {
    let mut reader = Reader::default();
    reader.text.push_str(text);
    reader.finish()
}
