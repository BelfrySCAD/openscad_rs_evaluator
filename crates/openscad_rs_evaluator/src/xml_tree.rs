//! A small XML reader for SVG files. It refuses what libxml2 refuses, as OpenSCAD reads them with it.

use crate::import_text::{is_space, MAX_IMPORT_DEPTH};
use std::borrow::Cow;
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct XmlNode<'a> {
    /// With its prefix: <svg:rect> is no rect.
    pub tag: &'a str,
    attrs: HashMap<&'a str, String>,
    pub children: Vec<XmlNode<'a>>,
}
impl XmlNode<'_> {
    pub fn find_attr(&self, name: &str) -> Option<&str> {
        self.attrs.get(name).map(String::as_str)
    }
    /// "" when it is missing.
    pub fn attr(&self, name: &str) -> &str {
        self.find_attr(name).unwrap_or("")
    }
}

/// The root element; `None` when the file is not well-formed.
pub fn parse_xml(text: &str) -> Option<XmlNode<'_>> {
    let s = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut parser = Parser { s, i: 0, entities: HashMap::new(), decoded: 0 };
    let mut root = None;
    loop {
        parser.skip_space();
        let rest = parser.rest();
        if rest.is_empty() {
            return root;
        }
        // Around the root there may be only comments and declarations.
        if !rest.starts_with('<') || root.is_some() && !rest.starts_with("<!") && !rest.starts_with("<?") {
            return None;
        }
        if !parser.skip_markup() {
            root = Some(parser.element(0)?);
        }
    }
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
    /// What the DOCTYPE declares: <!ENTITY name "text">.
    entities: HashMap<&'a str, &'a str>,
    /// The bytes of all attribute values so far.
    decoded: usize,
}
impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.i..]
    }
    fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.i).copied()
    }
    fn take_until(&mut self, stop: impl Fn(u8) -> bool) -> &'a str {
        let rest = self.rest();
        let len = rest.bytes().position(stop).unwrap_or(rest.len());
        self.i += len;
        &rest[..len]
    }
    fn skip_space(&mut self) {
        self.take_until(|b| !is_space(b));
    }
    /// To after `what`, or to the end when it does not come.
    fn skip_past(&mut self, what: &str) {
        self.i += self.rest().find(what).map_or(self.rest().len(), |at| at + what.len());
    }
    /// Passes over a comment, a declaration and the like; false when an element or its end is here.
    fn skip_markup(&mut self) -> bool {
        let rest = self.rest();
        if rest.starts_with("<!--") {
            self.skip_past("-->");
        } else if rest.starts_with("<![CDATA[") {
            self.skip_past("]]>");
        } else if rest.starts_with("<?") {
            self.skip_past("?>");
        } else if rest.starts_with("<!") {
            // A DOCTYPE may hold declarations in [ ], with a ">" of their own.
            let end = rest.find('>').unwrap_or(rest.len());
            if let Some(open) = rest[..end].find('[') {
                let subset = rest[open..].split(']').next().unwrap_or("");
                self.scan_entities(subset);
                self.i += open + subset.len();
            }
            self.skip_past(">");
        } else {
            return false;
        }
        true
    }
    /// Notes each <!ENTITY name "value">; the first one of a name counts.
    fn scan_entities(&mut self, subset: &'a str) {
        const OPEN: &str = "<!ENTITY";
        for (at, _) in subset.match_indices(OPEN) {
            if let Some((name, value)) = entity(&subset[at + OPEN.len()..]) {
                self.entities.entry(name).or_insert(value);
            }
        }
    }
    /// What `&name;` stands for.
    fn reference(&self, name: &str) -> Option<Cow<'a, str>> {
        let known = match name {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            _ => self.entities.get(name).copied().unwrap_or(""),
        };
        if !known.is_empty() || self.entities.contains_key(name) {
            return Some(known.into());
        }
        let number = name.strip_prefix('#')?;
        let (digits, radix) = number.strip_prefix('x').map_or((number, 10), |hex| (hex, 16));
        let digits = digits.trim_start_matches('0');
        if digits.is_empty() || digits.len() > 8 || !digits.chars().all(|c| c.is_digit(radix)) {
            return None;
        }
        let c = char::from_u32(u32::from_str_radix(digits, radix).ok()?)?;
        let allowed = c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}') || matches!(c, '\t' | '\n' | '\r');
        allowed.then(|| c.to_string().into())
    }
    /// `text` with its references replaced. `None`: it has a bad one, or a "&" alone.
    fn decode(&self, text: &str, out: &mut String) -> Option<()> {
        let mut parts = text.split('&');
        // A line break here is a space; one written as &#10; stays.
        let plain = |s: &str, out: &mut String| out.push_str(&s.replace(['\t', '\n', '\r'], " "));
        plain(parts.next()?, out);
        for part in parts {
            let (name, after) = part.split_once(';')?;
            out.push_str(&self.reference(name)?);
            plain(after, out);
        }
        Some(())
    }
    fn element(&mut self, depth: usize) -> Option<XmlNode<'a>> {
        self.i += 1; // '<'
        if depth >= MAX_IMPORT_DEPTH {
            return None;
        }
        let tag = self.take_until(|b| is_space(b) || matches!(b, b'>' | b'/'));
        let mut node = XmlNode { tag, ..Default::default() };
        loop {
            self.skip_space();
            if self.rest().starts_with("/>") {
                self.i += 2;
                return Some(node);
            }
            if self.peek()? == b'>' {
                self.i += 1;
                break;
            }
            let (name, value) = self.attribute()?;
            if node.attrs.insert(name, value).is_some() {
                return None;
            }
        }
        loop {
            let text = self.take_until(|b| b == b'<');
            self.decode(text, &mut String::new())?;
            if self.rest().starts_with("</") {
                let (name, _) = self.rest()[2..].split_once('>')?;
                self.skip_past(">");
                return (name.trim_end_matches([' ', '\t', '\r', '\n']) == tag).then_some(node);
            }
            if self.rest().is_empty() {
                return None;
            }
            if !self.skip_markup() {
                node.children.push(self.element(depth + 1)?);
            }
        }
    }
    /// name="value". White space, ">" or "/" must come after it.
    fn attribute(&mut self) -> Option<(&'a str, String)> {
        let name = self.take_until(|b| is_space(b) || matches!(b, b'=' | b'>' | b'/'));
        self.skip_space();
        if name.is_empty() || self.peek()? != b'=' {
            return None;
        }
        self.i += 1;
        self.skip_space();
        let quote = self.peek().filter(|q| matches!(q, b'"' | b'\''))?;
        self.i += 1;
        let text = self.take_until(|b| b == quote || b == b'<');
        if self.peek()? != quote {
            return None;
        }
        self.i += 1;
        if self.peek().is_some_and(|b| !is_space(b) && b != b'>' && b != b'/') {
            return None;
        }
        let mut value = String::new();
        self.decode(text, &mut value)?;
        // A long entity named in every attribute would make a small file huge.
        self.decoded += value.len();
        (self.decoded <= self.s.len() + (16 << 20)).then_some((name, value))
    }
}
/// Reads ` name "value">`, or with '.
fn entity(s: &str) -> Option<(&str, &str)> {
    let skip_space = |s: &'_ str| s.len() - s.trim_start_matches(|c: char| c.is_ascii() && is_space(c as u8)).len();
    let start = Some(skip_space(s)).filter(|n| *n > 0)?;
    let s = &s[start..];
    let name = &s[..s.bytes().position(|b| is_space(b) || b == b'%')?];
    let s = &s[name.len()..];
    let space = Some(skip_space(s)).filter(|n| *n > 0 && !name.is_empty())?;
    let s = &s[space..];
    let quote = s.chars().next().filter(|q| matches!(q, '"' | '\''))?;
    let (value, after) = s[1..].split_once(quote)?;
    after[skip_space(after)..].starts_with('>').then_some((name, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_decoded_and_bad_files_refused() {
        let text = "\u{feff}<?xml?><!DOCTYPE a [<!ENTITY w \"5>\"> <!ENTITY w '6'>]>\
                    <a b='&w;&#x41;\t&#10;&lt;'><!-- < --><c/>x&amp;</a >";
        let root = parse_xml(text).unwrap();
        assert_eq!((root.attr("b"), root.children.len()), ("5>A \n<", 1));
        let bad = [
            "", "<a>", "<a></b>", "<a b/>", "<a b=c/>", "<a b='&x;'/>", "<a b='&'/>", "<a>&</a>", "<a b='1' b='2'/>",
            "<a b='1'c='2'/>", "<a/>x", "<a/><b/>", "<a b='<'/>", "<a b='&#0;'/>", "<a b='&#X41;'/>", "<a / b='1'/>",
        ];
        for s in bad {
            assert!(parse_xml(s).is_none(), "{s}");
        }
    }
}
