//! A small XML reader for SVG files. It refuses what libxml2 refuses, as OpenSCAD reads them with it.

use crate::import_text::{is_space, MAX_IMPORT_DEPTH};
use std::collections::HashMap;
use std::rc::Rc;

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

/// The root element; `None` when the file is not well-formed. Around it there may be only white
/// space, comments and processing instructions, before it one DOCTYPE, and at the very start the
/// XML declaration.
pub fn parse_xml(text: &str) -> Option<XmlNode<'_>> {
    let mut parser = Parser { s: text.strip_prefix('\u{feff}').unwrap_or(text), i: 0 };
    let mut entities = Entities { general: HashMap::new(), parameter: HashMap::new(), budget: 16 << 20, may_miss: false };
    let (mut root, mut has_doctype) = (None, false);
    if parser.s.strip_prefix("<?xml").is_some_and(|rest| rest.bytes().next().is_some_and(is_space)) {
        parser.skip_past("?>")?;
    }
    loop {
        parser.skip_space();
        if parser.rest().is_empty() {
            return root;
        }
        if parser.skip_misc()? {
            continue;
        }
        if root.is_some() {
            return None;
        }
        if !has_doctype && parser.eat("<!DOCTYPE") {
            parser.doctype(&mut entities)?;
            has_doctype = true;
        } else {
            root = Some(parser.element(&mut entities, 0)?);
        }
    }
}

/// What <!ENTITY declares.
struct Entity {
    /// Its character references are decoded, others are not.
    text: Rc<str>,
    /// SYSTEM or PUBLIC: never read.
    external: bool,
}
struct Entities {
    /// `&name;` and `%name;`.
    general: HashMap<String, Entity>,
    parameter: HashMap<String, Entity>,
    /// What expanding them may still cost, in bytes read. Entities that name others multiply, even
    /// ones that come to nothing in the end.
    budget: usize,
    /// A DTD outside the file, or a parameter entity, may declare more: XML then takes an
    /// undeclared entity for an empty one.
    may_miss: bool,
}
impl Entities {
    /// `depth` counts the entities (and, in text, elements) around this one.
    fn text_of(&mut self, name: &str, is_parameter: bool, depth: usize) -> Option<Rc<str>> {
        let entities = if is_parameter { &self.parameter } else { &self.general };
        let text = match entities.get(name) {
            Some(e) => e.text.clone(),
            None if self.may_miss => "".into(),
            None => return None,
        };
        self.budget = self.budget.checked_sub(text.len() + 1).filter(|_| depth < MAX_IMPORT_DEPTH)?;
        Some(text)
    }
}
enum Reference<'a> {
    Char(char),
    Name(&'a str),
}
/// The five names that need no declaration.
fn predefined(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => return None,
    })
}
/// Adds an attribute value to `out`, its references replaced. A line break here is a space; one
/// written as &#10; stays.
fn decode(text: &str, entities: &mut Entities, depth: usize, out: &mut String) -> Option<()> {
    let mut parser = Parser { s: text, i: 0 };
    loop {
        let plain = parser.take_until(|b| matches!(b, b'&' | b'<'));
        out.push_str(&plain.replace(['\t', '\n', '\r'], " "));
        if parser.rest().is_empty() {
            return Some(());
        }
        match parser.reference('&')? {
            Reference::Char(c) => out.push(c),
            Reference::Name(name) => match predefined(name) {
                Some(c) => out.push(c),
                None if entities.general.get(name).is_some_and(|e| e.external) => return None,
                None => decode(&entities.text_of(name, false, depth)?, entities, depth + 1, out)?,
            },
        }
    }
}

/// Every reader below gives `None` where the text stops being well-formed.
struct Parser<'a> {
    s: &'a str,
    i: usize,
}
impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.i..]
    }
    fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.i).copied()
    }
    fn at_space(&self) -> bool {
        self.peek().is_some_and(is_space)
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
    fn require_space(&mut self) -> Option<()> {
        (!self.take_until(|b| !is_space(b)).is_empty()).then_some(())
    }
    fn eat(&mut self, what: &str) -> bool {
        let found = self.rest().starts_with(what);
        self.i += if found { what.len() } else { 0 };
        found
    }
    fn expect(&mut self, what: &str) -> Option<()> {
        self.eat(what).then_some(())
    }
    /// Gives what comes before `what`.
    fn skip_past(&mut self, what: &str) -> Option<&'a str> {
        let (before, _) = self.rest().split_once(what)?;
        self.i += before.len() + what.len();
        Some(before)
    }
    fn name(&mut self) -> Option<&'a str> {
        let starts = |b: u8| b.is_ascii_alphabetic() || matches!(b, b'_' | b':') || b >= 0x80;
        self.peek().filter(|b| starts(*b))?;
        Some(self.take_until(|b| !starts(b) && !b.is_ascii_digit() && !matches!(b, b'-' | b'.')))
    }
    /// A string in quotes of either kind.
    fn literal(&mut self) -> Option<&'a str> {
        if self.eat("\"") { self.skip_past("\"") } else { self.expect("'").and_then(|()| self.skip_past("'")) }
    }
    /// `&#N;`, `&#xH;` (with a small x only) or `&name;`. A parameter entity's begins with "%".
    fn reference(&mut self, sign: char) -> Option<Reference<'a>> {
        let found = if self.eat("&#") {
            let radix = if self.eat("x") { 16 } else { 10 };
            let digits = self.take_until(|b| !(b as char).is_digit(radix)).trim_start_matches('0');
            let c = char::from_u32(u32::from_str_radix(digits, radix).ok()?)?;
            let allowed = c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}') || matches!(c, '\t' | '\n' | '\r');
            Reference::Char(Some(c).filter(|_| allowed)?)
        } else {
            self.expect(sign.encode_utf8(&mut [0; 4]))?;
            Reference::Name(self.name()?)
        };
        self.expect(";")?;
        Some(found)
    }
    /// Passes over a comment or a processing instruction; false when neither is here. "--" may only
    /// end a comment, and only the XML declaration, which is none of these, is named xml.
    fn skip_misc(&mut self) -> Option<bool> {
        if self.eat("<!--") {
            self.skip_past("--")?;
            self.expect(">")?;
            return Some(true);
        }
        if !self.eat("<?") {
            return Some(false);
        }
        let target = self.name()?;
        let spaced = self.at_space();
        let more = self.skip_past("?>")?;
        (!target.eq_ignore_ascii_case("xml") && (spaced || more.is_empty())).then_some(true)
    }
    /// SYSTEM or PUBLIC.
    fn external(&mut self) -> Option<()> {
        self.name().filter(|kind| matches!(*kind, "SYSTEM" | "PUBLIC")).map(|_| ())
    }
    /// To after the ">" of a declaration. One in quotes is not it.
    fn end_declaration(&mut self) -> Option<()> {
        loop {
            self.take_until(|b| matches!(b, b'"' | b'\'' | b'>'));
            if self.eat(">") {
                return Some(());
            }
            self.literal()?;
        }
    }
    /// An entity declaration past its `<!ENTITY`. The first one of a name counts.
    fn entity(&mut self, entities: &mut Entities) -> Option<()> {
        self.require_space()?;
        let is_parameter = self.eat("%");
        if is_parameter {
            self.require_space()?;
        }
        let name = self.name()?;
        self.require_space()?;
        let (mut text, mut external) = (String::new(), false);
        if matches!(self.peek()?, b'"' | b'\'') {
            let mut value = Parser { s: self.literal()?, i: 0 };
            loop {
                text.push_str(value.take_until(|b| matches!(b, b'&' | b'%')));
                if value.rest().is_empty() {
                    break;
                }
                match value.reference('&')? {
                    Reference::Char(c) => text.push(c),
                    Reference::Name(name) => text += &format!("&{name};"),
                }
            }
            self.skip_space();
            self.expect(">")?;
        } else {
            self.external()?;
            external = true;
            self.end_declaration()?;
        }
        let known = if is_parameter { &mut entities.parameter } else { &mut entities.general };
        known.entry(name.to_string()).or_insert(Entity { text: text.into(), external });
        Some(())
    }
    /// The declarations inside a DOCTYPE, up to its "]" or the end of the text.
    fn subset(&mut self, entities: &mut Entities, depth: usize) -> Option<()> {
        loop {
            self.skip_space();
            match self.peek() {
                None | Some(b']') => return Some(()),
                Some(b'%') => {
                    let Reference::Name(name) = self.reference('%')? else { unreachable!("only `&` begins `&#`") };
                    let text = entities.text_of(name, true, depth)?;
                    let mut inner = Parser { s: &text, i: 0 };
                    inner.subset(entities, depth + 1)?;
                    inner.is_at_end()?;
                    entities.may_miss = true;
                }
                _ if self.eat("<!ENTITY") => self.entity(entities)?,
                _ if self.skip_misc()? => {}
                // Of no use here.
                _ if self.eat("<!ELEMENT") || self.eat("<!ATTLIST") || self.eat("<!NOTATION") => {
                    self.require_space()?;
                    self.end_declaration()?;
                }
                _ => return None,
            }
        }
    }
    fn is_at_end(&self) -> Option<()> {
        self.rest().is_empty().then_some(())
    }
    /// A DOCTYPE past its `<!DOCTYPE`.
    fn doctype(&mut self, entities: &mut Entities) -> Option<()> {
        self.skip_space();
        self.name()?;
        loop {
            self.skip_space();
            if self.eat(">") {
                return Some(());
            }
            if self.eat("[") {
                self.subset(entities, 0)?;
                self.expect("]")?;
            } else if matches!(self.peek()?, b'"' | b'\'') {
                self.literal()?;
            } else {
                self.external()?;
                entities.may_miss = true;
            }
        }
    }
    /// `depth` counts what is open around the element.
    fn element(&mut self, entities: &mut Entities, depth: usize) -> Option<XmlNode<'a>> {
        self.expect("<").filter(|()| depth < MAX_IMPORT_DEPTH)?;
        let tag = self.name()?;
        let mut node = XmlNode { tag, ..Default::default() };
        loop {
            self.skip_space();
            if self.eat("/>") {
                return Some(node);
            }
            if self.eat(">") {
                break;
            }
            let (name, value) = self.attribute(entities)?;
            if node.attrs.insert(name, value).is_some() {
                return None;
            }
        }
        node.children = self.content(entities, depth + 1)?;
        self.expect("</")?;
        self.name().filter(|name| *name == tag)?;
        self.skip_space();
        self.expect(">")?;
        Some(node)
    }
    /// The elements among the text up to a closing tag or the end.
    fn content(&mut self, entities: &mut Entities, depth: usize) -> Option<Vec<XmlNode<'a>>> {
        let mut children = vec![];
        loop {
            self.take_until(|b| matches!(b, b'<' | b'&' | b']'));
            let rest = self.rest();
            if rest.is_empty() || rest.starts_with("</") {
                return Some(children);
            }
            if rest.starts_with("]]>") {
                return None;
            }
            if self.eat("]") {
                continue;
            }
            if rest.starts_with('&') {
                if let Reference::Name(name) = self.reference('&')? {
                    if predefined(name).is_none() {
                        // Its text must be well-formed too, but OpenSCAD draws nothing of it.
                        let text = entities.text_of(name, false, depth)?;
                        let mut inner = Parser { s: &text, i: 0 };
                        inner.content(entities, depth + 1)?;
                        inner.is_at_end()?;
                    }
                }
            } else if self.eat("<![CDATA[") {
                self.skip_past("]]>")?;
            } else if !self.skip_misc()? {
                children.push(self.element(entities, depth)?);
            }
        }
    }
    /// name="value". White space, ">" or "/" must come after it.
    fn attribute(&mut self, entities: &mut Entities) -> Option<(&'a str, String)> {
        let name = self.name()?;
        self.skip_space();
        self.expect("=")?;
        self.skip_space();
        let text = self.literal()?;
        if self.peek().is_some_and(|b| !is_space(b) && b != b'>' && b != b'/') {
            return None;
        }
        let mut value = String::new();
        decode(text, entities, 0, &mut value)?;
        Some((name, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_decoded_and_bad_files_refused() {
        let text = "\u{feff}<?xml version='1.0'?><!DOCTYPE a [<!ENTITY w \"5>\"> <!ENTITY w '6'>]>\
                    <a b='&w;&#x41;\t&#10;&lt;'><!-- < --><c/>x&amp;</a >";
        let root = parse_xml(text).unwrap();
        assert_eq!((root.attr("b"), root.children.len()), ("5>A \n<", 1));
        let text = "<!DOCTYPE a [<!NOTATION n SYSTEM 'x'><!ELEMENT a ANY><!ATTLIST a b CDATA ''>]><a>x]&#65;]]y<c/></a>";
        assert_eq!(parse_xml(text).unwrap().children.len(), 1);
        let bad = [
            "", "<a>", "<a></b>", "<a b/>", "<a b=c/>", "<a b='&x;'/>", "<a b='&'/>", "<a>&</a>", "<a b='1' b='2'/>",
            "<a b='1'c='2'/>", "<a/>x", "<a/><b/>", "<a b='<'/>", "<a b='&#0;'/>", "<a b='&#X41;'/>", "<a / b='1'/>",
            "<a>&#xFFFE;</a>",
        ];
        for s in bad {
            assert!(parse_xml(s).is_none(), "{s}");
        }
    }
}
