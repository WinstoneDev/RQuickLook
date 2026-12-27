//! Lecteur XML minimal : ni entités externes, ni DTD, ni espaces de noms résolus.
//!
//! Les préfixes d'éléments sont retirés ; ceux des attributs restent, car `r:id` et `id`
//! cohabitent.
use std::borrow::Cow;

const MAX_DEPTH: usize = 200;
/// Au-delà, la fin du document est abandonnée.
const MAX_NODES: usize = 1_500_000;

pub enum Event<'a> {
    /// Nom, attributs bruts, élément vide.
    Start(&'a str, &'a str, bool),
    End(&'a str),
    Text(&'a str, bool),
}

pub struct Reader<'a> {
    rest: &'a str,
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { rest: text }
    }

    fn until(&mut self, end: &str) -> &'a str {
        let at = self.rest.find(end).unwrap_or(self.rest.len());
        let found = &self.rest[..at];
        self.rest = self.rest.get(at + end.len()..).unwrap_or("");
        found
    }
}

impl<'a> Iterator for Reader<'a> {
    type Item = Event<'a>;
    fn next(&mut self) -> Option<Event<'a>> {
        loop {
            if self.rest.is_empty() {
                return None;
            }
            let Some(tag) = self.rest.strip_prefix('<') else {
                let at = self.rest.find('<').unwrap_or(self.rest.len());
                let (text, rest) = self.rest.split_at(at);
                self.rest = rest;
                return Some(Event::Text(text, false));
            };
            if tag.starts_with("!--") {
                self.until("-->");
            } else if let Some(data) = tag.strip_prefix("![CDATA[") {
                self.rest = data;
                return Some(Event::Text(self.until("]]>"), true));
            } else if tag.starts_with(['?', '!']) {
                self.until(">");
            } else if let Some(end) = tag.strip_prefix('/') {
                self.rest = end;
                return Some(Event::End(local(self.until(">").trim())));
            } else {
                // Un « > » est permis entre guillemets.
                let mut quote = None;
                let end = tag.bytes().position(|b| match (quote, b) {
                    (Some(q), b) if b == q => {
                        quote = None;
                        false
                    }
                    (None, b'"' | b'\'') => {
                        quote = Some(b);
                        false
                    }
                    (None, b'>') => true,
                    _ => false,
                })?;
                let inside = &tag[..end];
                self.rest = &tag[end + 1..];
                let (inside, empty) = match inside.strip_suffix('/') {
                    Some(i) => (i, true),
                    None => (inside, false),
                };
                let cut = inside.find(char::is_whitespace).unwrap_or(inside.len());
                return Some(Event::Start(local(&inside[..cut]), &inside[cut..], empty));
            }
        }
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

pub fn attributes(raw: &str) -> impl Iterator<Item = (&str, Cow<'_, str>)> {
    let mut rest = raw;
    std::iter::from_fn(move || {
        let (name, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| "\"'".contains(*c))?;
        let (value, next) = after[1..].split_once(quote)?;
        rest = next;
        Some((name.trim(), unescape(value)))
    })
}

pub fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let known = end.and_then(|end| {
            let c = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                name => {
                    let code = name.strip_prefix('#')?;
                    let value = match code.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => code.parse().ok()?,
                    };
                    char::from_u32(value)?
                }
            };
            Some((c, end + 1))
        });
        let (c, length) = known.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[length..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: Box<str>,
    attributes: Vec<(Box<str>, Box<str>)>,
    pub children: Vec<Node>,
    pub text: String,
}

impl Node {
    /// Nom exact d'abord, puis nom sans préfixe.
    pub fn attr(&self, name: &str) -> Option<&str> {
        let exact = self.attributes.iter().find(|(n, _)| &**n == name);
        let found = exact.or_else(|| self.attributes.iter().find(|(n, _)| local(n) == name));
        found.map(|(_, v)| &**v)
    }
    pub fn number(&self, name: &str) -> Option<f32> {
        let value = self.attr(name)?.trim();
        let value = value.trim_end_matches("pt").parse::<f32>().ok()?;
        value.is_finite().then_some(value)
    }
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| &*c.name == name)
    }
    /// Descendant désigné par ses noms successifs.
    pub fn path(&self, names: &[&str]) -> Option<&Node> {
        names.iter().try_fold(self, |node, name| node.child(name))
    }
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |c| &*c.name == name)
    }
    /// Premier descendant de ce nom, à toute profondeur.
    pub fn find(&self, name: &str) -> Option<&Node> {
        self.children.iter().find_map(|c| match &*c.name == name {
            true => Some(c),
            false => c.find(name),
        })
    }
    /// Valeur `val` d'un enfant.
    pub fn val(&self, name: &str) -> Option<&str> {
        self.child(name)?.attr("val")
    }
    /// Bascule : présente sans valeur, elle est vraie.
    pub fn flag(&self, name: &str) -> Option<bool> {
        let node = self.child(name)?;
        Some(!matches!(
            node.attr("val"),
            Some("0" | "false" | "off" | "none")
        ))
    }
    pub fn content(&self) -> String {
        let mut out = self.text.clone();
        for c in &self.children {
            out.push_str(&c.content());
        }
        out
    }
}

/// Extensions dont le contenu principal est compris ; sinon, le contenu de repli sert.
const KNOWN: &[&str] = &[
    "wps", "wpg", "wp14", "w14", "w15", "a14", "p14", "p15", "x14", "x14ac", "c14", "c16r2", "am3d",
];

pub fn parse(text: &str) -> Option<Node> {
    let mut stack: Vec<Node> = vec![Node::default()];
    let mut count = 0;
    for event in Reader::new(text) {
        match event {
            Event::Start(name, raw, empty) => {
                count += 1;
                if count > MAX_NODES {
                    break;
                }
                if stack.len() > MAX_DEPTH {
                    return None;
                }
                let node = Node {
                    name: name.into(),
                    attributes: attributes(raw).map(|(n, v)| (n.into(), v.into())).collect(),
                    ..Default::default()
                };
                if empty {
                    stack.last_mut()?.children.push(node);
                } else {
                    stack.push(node);
                }
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    break;
                }
                let node = stack.pop()?;
                let parent = stack.last_mut()?;
                if &*node.name == "AlternateContent" {
                    parent.children.extend(alternate(node));
                } else {
                    parent.children.push(node);
                }
            }
            Event::Text(text, raw) => {
                let into = &mut stack.last_mut()?.text;
                match raw {
                    true => into.push_str(text),
                    false => into.push_str(&unescape(text)),
                }
            }
        }
    }
    // Un document coupé garde ce qui a été lu.
    while stack.len() > 1 {
        let node = stack.pop()?;
        stack.last_mut()?.children.push(node);
    }
    stack.pop()?.children.into_iter().next()
}

fn alternate(node: Node) -> Vec<Node> {
    let understood = |n: &Node| {
        let needs = n.attr("Requires").unwrap_or_default();
        &*n.name == "Choice" && needs.split_whitespace().all(|r| KNOWN.contains(&r))
    };
    let at = node.children.iter().position(understood);
    let at = at.or_else(|| node.children.iter().position(|n| &*n.name == "Fallback"));
    let mut children = node.children;
    at.map_or(Vec::new(), |i| children.swap_remove(i).children)
}

pub fn decode(bytes: Vec<u8>) -> String {
    match bytes[..] {
        [0xFF, 0xFE, ref rest @ ..] => super::bytes::utf16(rest),
        [0xFE, 0xFF, ref rest @ ..] => {
            let swapped: Vec<u8> = rest.chunks_exact(2).flat_map(|c| [c[1], c[0]]).collect();
            super::bytes::utf16(&swapped)
        }
        _ => String::from_utf8(bytes)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
    }
}
