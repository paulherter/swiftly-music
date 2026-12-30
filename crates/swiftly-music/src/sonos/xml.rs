//! A small XML tree for the answers of a Sonos speaker: SOAP envelopes, `device_description.xml`,
//! `ZoneGroupState` and DIDL-Lite (`SonosKnoten`).
//!
//! Namespaces do not count: `s:Envelope`, `u:PlayResponse` and `dc:title` are `Envelope`,
//! `PlayResponse` and `title` here. Sonos mixes the prefixes by firmware; the meaning is the same.
//! The parser is strict about well-formedness (mismatched tags, an open element, text after the
//! root, an unknown entity are all `None`) and never resolves external entities.

use std::collections::BTreeMap;

/// How deep elements may nest before the document counts as broken.
const MAX_DEPTH: usize = 128;

/// One element with its attributes, children and the text directly inside it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Node {
    /// The name without prefix.
    pub name: String,
    /// The attributes, names without prefix.
    pub attrs: BTreeMap<String, String>,
    /// The child elements in document order.
    pub children: Vec<Node>,
    /// The text inside, all pieces joined (CDATA included).
    pub text: String,
}

impl Node {
    /// The first direct child with this name.
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    /// All direct children with this name.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The first node with this name anywhere below (or this node itself).
    pub fn find(&self, name: &str) -> Option<&Node> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(name))
    }

    /// The text of the first node with this name below, trimmed.
    pub fn value(&self, name: &str) -> Option<String> {
        self.find(name).map(|n| n.text.trim().to_owned())
    }

    /// An attribute by name (without prefix).
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.get(name).map(String::as_str)
    }

    /// Reads a document; `None` when it is not well-formed XML.
    pub fn parse(text: &str) -> Option<Node> {
        let mut p = Parser { s: text, i: 0 };
        p.document()
    }

    /// Reads a document from bytes (UTF-8).
    pub fn parse_bytes(bytes: &[u8]) -> Option<Node> {
        std::str::from_utf8(bytes).ok().and_then(Self::parse)
    }
}

/// Escapes text or an attribute value: the five characters XML knows. An address with `&` in it
/// would not be XML any more otherwise (`SonosText.maskieren`).
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn without_prefix(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn unescape(raw: &str) -> Option<String> {
    if !raw.contains('&') {
        return Some(raw.to_owned());
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let end = after.find(';')?;
        let entity = &after[..end];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let number = entity.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                out.push(char::from_u32(code)?);
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.s[self.i..]
    }

    fn skip_space(&mut self) {
        let trimmed = self.rest().trim_start();
        self.i = self.s.len() - trimmed.len();
    }

    /// Skips a comment, a processing instruction or a declaration at the cursor; `Some(false)`
    /// when there is none, `None` when it does not end.
    fn skip_misc(&mut self) -> Option<bool> {
        let rest = self.rest();
        let end = if rest.starts_with("<!--") {
            "-->"
        } else if rest.starts_with("<?") {
            "?>"
        } else if rest.starts_with("<!") && !rest.starts_with("<![CDATA[") {
            ">"
        } else {
            return Some(false);
        };
        let at = rest.find(end)?;
        self.i += at + end.len();
        Some(true)
    }

    fn document(&mut self) -> Option<Node> {
        if self.rest().starts_with('\u{feff}') {
            self.i += '\u{feff}'.len_utf8();
        }
        loop {
            self.skip_space();
            if !self.skip_misc()? {
                break;
            }
        }
        let root = self.element(0)?;
        loop {
            self.skip_space();
            if self.rest().is_empty() {
                return Some(root);
            }
            if !self.skip_misc()? {
                return None;
            }
        }
    }

    fn name(&mut self) -> Option<&str> {
        let rest = self.rest();
        let len = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '>' | '='))
            .unwrap_or(rest.len());
        if len == 0 {
            return None;
        }
        self.i += len;
        Some(&self.s[self.i - len..self.i])
    }

    fn element(&mut self, depth: usize) -> Option<Node> {
        if depth > MAX_DEPTH || !self.rest().starts_with('<') {
            return None;
        }
        self.i += 1;
        let raw_name = self.name()?.to_owned();
        let mut node = Node {
            name: without_prefix(&raw_name).to_owned(),
            ..Node::default()
        };
        // Attributes up to `>` or `/>`.
        loop {
            self.skip_space();
            let rest = self.rest();
            if rest.starts_with("/>") {
                self.i += 2;
                return Some(node);
            }
            if rest.starts_with('>') {
                self.i += 1;
                break;
            }
            let key = without_prefix(self.name()?).to_owned();
            self.skip_space();
            if !self.rest().starts_with('=') {
                return None;
            }
            self.i += 1;
            self.skip_space();
            let quote = self
                .rest()
                .chars()
                .next()
                .filter(|c| matches!(c, '"' | '\''))?;
            self.i += 1;
            let end = self.rest().find(quote)?;
            let value = unescape(&self.rest()[..end])?;
            self.i += end + 1;
            node.attrs.insert(key, value);
        }
        // Content up to the closing tag.
        loop {
            let rest = self.rest();
            if rest.is_empty() {
                return None;
            }
            if rest.starts_with("</") {
                self.i += 2;
                let close = self.name()?.to_owned();
                self.skip_space();
                if !self.rest().starts_with('>') || close != raw_name {
                    return None;
                }
                self.i += 1;
                return Some(node);
            }
            if let Some(cdata) = rest.strip_prefix("<![CDATA[") {
                let end = cdata.find("]]>")?;
                node.text.push_str(&cdata[..end]);
                self.i += "<![CDATA[".len() + end + 3;
            } else if rest.starts_with('<') {
                if self.skip_misc()? {
                    continue;
                }
                let child = self.element(depth + 1)?;
                node.children.push(child);
            } else {
                let end = rest.find('<').unwrap_or(rest.len());
                node.text.push_str(&unescape(&rest[..end])?);
                self.i += end;
            }
        }
    }
}
