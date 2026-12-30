//! The AST as JSON and as a small, block-style YAML. Both hold the same tree:
//! `{"_type": kind, "_position": {...}, field: value, ...}`.

use crate::api::{Error, Result};
use crate::ast::*;
use crate::{Position, SharedString};
use serde_json::{json, Map, Value};

// -- To JSON ---------------------------------------------------------------

struct Writer {
    map: Map<String, Value>,
    positions: bool,
}
impl Writer {
    fn put(&mut self, key: &str, v: impl Into<Value>) {
        self.map.insert(key.into(), v.into());
    }
    fn node(&mut self, key: &str, n: &Node) {
        let v = ast_to_json(n, self.positions);
        self.put(key, v);
    }
    fn list(&mut self, key: &str, list: &[NodeRef]) {
        let v = ast_list_to_json(list, self.positions);
        self.put(key, v);
    }
    fn typed<T: NodeType>(&mut self, key: &str, list: &[Typed<T>]) {
        let v: Vec<Value> = list.iter().map(|n| ast_to_json(n.node(), self.positions)).collect();
        self.put(key, v);
    }
}

pub fn ast_to_json(node: &Node, include_position: bool) -> Value {
    use NodeData as D;
    let mut j = Writer { map: Map::new(), positions: include_position };
    j.put("_type", node.kind().name());
    if include_position {
        let p = &node.position;
        j.put(
            "_position",
            json!({"origin": p.origin.as_str(), "line": p.line, "column": p.column,
                   "start_offset": p.start_offset, "end_offset": p.end_offset}),
        );
    }
    match &node.data {
        D::BlankLine | D::UndefinedLiteral => {}
        D::CommentLine(n) => j.put("text", n.text.as_str()),
        D::CommentSpan(n) => j.put("text", n.text.as_str()),
        D::CommentedExpr(n) => {
            j.list("leading_comments", &n.leading_comments);
            j.list("trailing_comments", &n.trailing_comments);
            j.node("expr", &n.expr);
        }
        D::Identifier(n) => j.put("name", n.name.as_str()),
        D::StringLiteral(n) => j.put("val", n.val.as_str()),
        D::NumberLiteral(n) => j.put("val", n.val),
        D::BooleanLiteral(n) => j.put("val", n.val),
        D::RangeLiteral(n) => {
            j.node("start", &n.start);
            j.node("end", &n.end);
            j.node("step", &n.step);
            if n.implicit_step {
                j.put("implicitStep", true);
            }
        }
        D::ParameterDeclaration(n) => {
            j.node("name", n.name.node());
            match &n.default_value {
                Some(d) => j.node("default", d),
                None => j.put("default", Value::Null),
            }
            j.typed("leading_comments", &n.leading_comments);
            j.typed("trailing_comments", &n.trailing_comments);
        }
        D::PositionalArgument(n) => j.node("expr", &n.expr),
        D::NamedArgument(n) => {
            j.node("name", n.name.node());
            j.node("expr", &n.expr);
        }
        D::Assignment(n) => {
            j.node("name", n.name.node());
            j.node("expr", &n.expr);
        }
        D::LetOp(n) => {
            j.typed("assignments", &n.assignments);
            j.node("body", &n.body);
        }
        D::ArgsBody(n) => {
            j.list("arguments", &n.arguments);
            j.node("body", &n.body);
        }
        D::Reference(n) => j.put("name", n.name.as_str()),
        D::ModuleLiteral(n) => j.node("decl", n.decl.node()),
        D::FunctionLiteral(n) => {
            j.typed("parameters", &n.parameters);
            j.node("body", &n.body);
        }
        D::UnaryOp(n) => j.node("expr", &n.expr),
        D::BinaryOp(n) => {
            j.node("left", &n.left);
            j.node("right", &n.right);
        }
        D::TernaryOp(n) => {
            j.node("condition", &n.condition);
            j.node("true_expr", &n.true_expr);
            j.node("false_expr", &n.false_expr);
        }
        D::PrimaryCall(n) => {
            j.node("left", &n.left);
            j.list("arguments", &n.arguments);
        }
        D::PrimaryIndex(n) => {
            j.node("left", &n.left);
            j.node("index", &n.index);
        }
        D::PrimaryMember(n) => {
            j.node("left", &n.left);
            j.node("member", n.member.node());
        }
        D::ListCompLet(n) => {
            j.typed("assignments", &n.assignments);
            j.node("body", &n.body);
        }
        D::ListCompEach(n) => j.node("body", &n.body),
        D::ListCompCFor(n) => {
            j.typed("inits", &n.inits);
            j.node("condition", &n.condition);
            j.typed("incrs", &n.incrs);
            j.node("body", &n.body);
        }
        D::ListCompIf(n) => {
            j.node("condition", &n.condition);
            j.node("true_expr", &n.true_expr);
        }
        D::ListCompIfElse(n) => {
            j.node("condition", &n.condition);
            j.node("true_expr", &n.true_expr);
            j.node("false_expr", &n.false_expr);
        }
        D::ListComprehension(n) => j.list("elements", &n.elements),
        D::RenderExpression(n) => {
            j.list("arguments", &n.arguments);
            j.list("children", &n.children);
        }
        D::ModularCall(n) => {
            j.node("name", n.name.node());
            if let Some(r) = &n.receiver {
                j.node("receiver", r);
            }
            j.list("arguments", &n.arguments);
            j.list("children", &n.children);
        }
        D::ModularFor(n) => {
            j.typed("assignments", &n.assignments);
            j.list(if node.kind() == NodeKind::ModularLet { "children" } else { "body" }, &n.body);
        }
        D::ModularArgs(n) => {
            j.list("arguments", &n.arguments);
            j.list("children", &n.children);
        }
        D::ModularIf(n) => {
            j.node("condition", &n.condition);
            j.list("true_branch", &n.true_branch);
        }
        D::ModularIfElse(n) => {
            j.node("condition", &n.condition);
            j.list("true_branch", &n.true_branch);
            j.list("false_branch", &n.false_branch);
        }
        D::Modifier(n) => j.node("child", &n.child),
        D::ModuleDeclaration(n) => {
            j.node("name", n.name.node());
            j.typed("parameters", &n.parameters);
            j.list("children", &n.children);
            j.typed("pre_name_comments", &n.pre_name_comments);
            j.typed("post_name_comments", &n.post_name_comments);
            j.typed("post_params_comments", &n.post_params_comments);
        }
        D::FunctionDeclaration(n) => {
            j.node("name", n.name.node());
            j.typed("parameters", &n.parameters);
            j.node("expr", &n.expr);
            j.typed("pre_name_comments", &n.pre_name_comments);
            j.typed("post_name_comments", &n.post_name_comments);
            j.typed("post_params_comments", &n.post_params_comments);
        }
        D::FileStatement(n) => j.node("filepath", n.filepath.node()),
    }
    Value::Object(j.map)
}

pub fn ast_list_to_json(nodes: &[NodeRef], include_position: bool) -> Value {
    nodes.iter().map(|n| ast_to_json(n, include_position)).collect()
}

/// A double as nlohmann's dump() writes it: plain up to 15 digits before the
/// point and 4 zeros after it, else with an exponent of at least two digits.
fn json_double(v: f64) -> String {
    if !v.is_finite() {
        return "null".into();
    }
    let sci = format!("{v:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if (-4..15).contains(&exp) {
        format!("{v:?}")
    } else {
        format!("{mantissa}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

/// `v` as text with sorted keys. A negative `indent` puts it all on one line.
pub fn dump_json(v: &Value, indent: i32) -> String {
    fn go(v: &Value, indent: i32, at: usize, out: &mut String) {
        let line = |out: &mut String, at: usize| {
            if indent >= 0 {
                out.push('\n');
                out.extend(std::iter::repeat_n(' ', at));
            }
        };
        let deeper = at + indent.max(0) as usize;
        match v {
            Value::Object(m) if !m.is_empty() => {
                out.push('{');
                for (i, (k, v)) in m.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    line(out, deeper);
                    *out += &Value::from(k.as_str()).to_string();
                    *out += if indent >= 0 { ": " } else { ":" };
                    go(v, indent, deeper, out);
                }
                line(out, at);
                out.push('}');
            }
            Value::Array(a) if !a.is_empty() => {
                out.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    line(out, deeper);
                    go(v, indent, deeper, out);
                }
                line(out, at);
                out.push(']');
            }
            Value::Number(n) if n.is_f64() => *out += &json_double(n.as_f64().unwrap()),
            _ => *out += &v.to_string(),
        }
    }
    let mut out = String::new();
    go(v, indent, 0, &mut out);
    out
}

pub fn ast_to_json_string(nodes: &[NodeRef], include_position: bool, indent: i32) -> String {
    dump_json(&ast_list_to_json(nodes, include_position), indent)
}

// -- From JSON -------------------------------------------------------------

fn bad(msg: impl Into<String>) -> Error {
    Error::Runtime(msg.into())
}

struct Reader<'a>(&'a Value);
impl Reader<'_> {
    fn at(&self, key: &str) -> Result<&Value> {
        self.0.get(key).ok_or_else(|| bad(format!("key '{key}' not found")))
    }
    fn str(&self, key: &str) -> Result<SharedString> {
        self.at(key)?.as_str().map(Into::into).ok_or_else(|| bad(format!("'{key}' must be a string")))
    }
    fn opt(&self, key: &str) -> Result<Option<NodeRef>> {
        self.0.get(key).filter(|v| !v.is_null()).map(ast_from_json).transpose()
    }
    fn node(&self, key: &str) -> Result<NodeRef> {
        self.opt(key)?.ok_or_else(|| bad(format!("missing node '{key}'")))
    }
    fn typed<T: NodeType>(&self, key: &str) -> Result<Typed<T>> {
        Typed::try_new(&self.node(key)?).ok_or_else(|| bad(format!("wrong node type for '{key}'")))
    }
    fn list(&self, key: &str) -> Result<NodeList> {
        self.0.get(key).map_or(Ok(vec![]), ast_from_json_array)
    }
    fn typed_list<T: NodeType>(&self, key: &str) -> Result<Vec<Typed<T>>> {
        let list = self.list(key)?;
        list.iter().map(|n| Typed::try_new(n).ok_or_else(|| bad(format!("wrong node type in '{key}'")))).collect()
    }
    fn position(&self) -> Result<Position> {
        let Some(p) = self.0.get("_position").filter(|p| !p.is_null()) else {
            return Ok(Position::new("<unknown>", 0, 0, 0, 0));
        };
        let int = |key: &str| p.get(key).and_then(Value::as_f64).map(|v| v as i32);
        let need = |key: &str| int(key).ok_or_else(|| bad(format!("key '{key}' not found")));
        Ok(Position {
            origin: Reader(p).str("origin")?,
            line: need("line")?,
            column: need("column")?,
            start_offset: int("start_offset").unwrap_or(0),
            end_offset: int("end_offset").unwrap_or(0),
        })
    }
}

pub fn ast_from_json(data: &Value) -> Result<NodeRef> {
    use NodeKind as K;
    let j = Reader(data);
    let name = j.0.get("_type").ok_or_else(|| bad("Missing '_type' field in node data"))?;
    let name = name.as_str().ok_or_else(|| bad("'_type' must be a string"))?;
    let kind = *K::ALL.iter().find(|k| k.name() == name).ok_or_else(|| bad(format!("Unknown node type: {name}")))?;
    let data: NodeData = match kind {
        K::BlankLine => NodeData::BlankLine,
        K::UndefinedLiteral => NodeData::UndefinedLiteral,
        K::CommentLine => CommentLine { text: j.str("text")? }.into(),
        K::CommentSpan => CommentSpan { text: j.str("text")? }.into(),
        K::CommentedExpr => CommentedExpr {
            leading_comments: j.list("leading_comments")?,
            trailing_comments: j.list("trailing_comments")?,
            expr: j.node("expr")?,
        }
        .into(),
        K::Identifier => Identifier { name: j.str("name")? }.into(),
        K::StringLiteral => StringLiteral { val: j.str("val")? }.into(),
        K::NumberLiteral => {
            NumberLiteral { val: j.at("val")?.as_f64().ok_or_else(|| bad("'val' must be a number"))? }.into()
        }
        K::BooleanLiteral => {
            BooleanLiteral { val: j.at("val")?.as_bool().ok_or_else(|| bad("'val' must be a boolean"))? }.into()
        }
        K::RangeLiteral => RangeLiteral {
            start: j.node("start")?,
            end: j.node("end")?,
            step: j.node("step")?,
            implicit_step: j.0.get("implicitStep").and_then(Value::as_bool).unwrap_or(false),
        }
        .into(),
        K::ParameterDeclaration => ParameterDeclaration {
            name: j.typed("name")?,
            default_value: j.opt("default")?,
            leading_comments: j.typed_list("leading_comments")?,
            trailing_comments: j.typed_list("trailing_comments")?,
        }
        .into(),
        K::PositionalArgument => PositionalArgument { expr: j.node("expr")? }.into(),
        K::NamedArgument => NamedArgument { name: j.typed("name")?, expr: j.node("expr")? }.into(),
        K::Assignment => Assignment { name: j.typed("name")?, expr: j.node("expr")? }.into(),
        K::LetOp => LetOp { assignments: j.typed_list("assignments")?, body: j.node("body")? }.into(),
        K::EchoOp | K::AssertOp | K::ProfileTimeOp => {
            ArgsBody { arguments: j.list("arguments")?, body: j.node("body")? }.into()
        }
        K::FunctionLiteral => {
            FunctionLiteral { parameters: j.typed_list("parameters")?, body: j.node("body")? }.into()
        }
        K::FunctionReference | K::ModuleReference => Reference { name: j.str("name")? }.into(),
        K::ModuleLiteral => ModuleLiteral { decl: j.typed("decl")? }.into(),
        K::UnaryMinusOp | K::LogicalNotOp | K::BitwiseNotOp => UnaryOp { expr: j.node("expr")? }.into(),
        K::AdditionOp | K::SubtractionOp | K::MultiplicationOp | K::DivisionOp | K::ModuloOp | K::ExponentOp
        | K::BitwiseAndOp | K::BitwiseOrOp | K::BitwiseShiftLeftOp | K::BitwiseShiftRightOp | K::LogicalAndOp
        | K::LogicalOrOp | K::EqualityOp | K::InequalityOp | K::GreaterThanOp | K::GreaterThanOrEqualOp
        | K::LessThanOp | K::LessThanOrEqualOp => {
            BinaryOp { left: j.node("left")?, right: j.node("right")? }.into()
        }
        K::TernaryOp => TernaryOp {
            condition: j.node("condition")?,
            true_expr: j.node("true_expr")?,
            false_expr: j.node("false_expr")?,
        }
        .into(),
        K::PrimaryCall => PrimaryCall { left: j.node("left")?, arguments: j.list("arguments")? }.into(),
        K::PrimaryIndex => PrimaryIndex { left: j.node("left")?, index: j.node("index")? }.into(),
        K::PrimaryMember => PrimaryMember { left: j.node("left")?, member: j.typed("member")? }.into(),
        K::RenderExpression => {
            RenderExpression { arguments: j.list("arguments")?, children: j.list("children")? }.into()
        }
        K::ListCompLet | K::ListCompFor => {
            ListCompLet { assignments: j.typed_list("assignments")?, body: j.node("body")? }.into()
        }
        K::ListCompEach => ListCompEach { body: j.node("body")? }.into(),
        K::ListCompCFor => ListCompCFor {
            inits: j.typed_list("inits")?,
            condition: j.node("condition")?,
            incrs: j.typed_list("incrs")?,
            body: j.node("body")?,
        }
        .into(),
        K::ListCompIf => ListCompIf { condition: j.node("condition")?, true_expr: j.node("true_expr")? }.into(),
        K::ListCompIfElse => ListCompIfElse {
            condition: j.node("condition")?,
            true_expr: j.node("true_expr")?,
            false_expr: j.node("false_expr")?,
        }
        .into(),
        K::ListComprehension => ListComprehension { elements: j.list("elements")? }.into(),
        K::ModularCall => ModularCall {
            name: j.typed("name")?,
            arguments: j.list("arguments")?,
            children: j.list("children")?,
            receiver: j.opt("receiver")?,
        }
        .into(),
        K::ModularFor | K::ModularIntersectionFor => {
            ModularFor { assignments: j.typed_list("assignments")?, body: j.list("body")? }.into()
        }
        K::ModularLet => ModularFor { assignments: j.typed_list("assignments")?, body: j.list("children")? }.into(),
        K::ModularEcho | K::ModularAssert => {
            ModularArgs { arguments: j.list("arguments")?, children: j.list("children")? }.into()
        }
        K::ModularIf => ModularIf { condition: j.node("condition")?, true_branch: j.list("true_branch")? }.into(),
        K::ModularIfElse => ModularIfElse {
            condition: j.node("condition")?,
            true_branch: j.list("true_branch")?,
            false_branch: j.list("false_branch")?,
        }
        .into(),
        K::ModularModifierShowOnly | K::ModularModifierHighlight | K::ModularModifierBackground
        | K::ModularModifierDisable => Modifier { child: j.node("child")? }.into(),
        K::ModuleDeclaration => ModuleDeclaration {
            name: j.typed("name")?,
            parameters: j.typed_list("parameters")?,
            children: j.list("children")?,
            pre_name_comments: j.typed_list("pre_name_comments")?,
            post_name_comments: j.typed_list("post_name_comments")?,
            post_params_comments: j.typed_list("post_params_comments")?,
        }
        .into(),
        K::FunctionDeclaration => FunctionDeclaration {
            name: j.typed("name")?,
            parameters: j.typed_list("parameters")?,
            expr: j.node("expr")?,
            pre_name_comments: j.typed_list("pre_name_comments")?,
            post_name_comments: j.typed_list("post_name_comments")?,
            post_params_comments: j.typed_list("post_params_comments")?,
        }
        .into(),
        K::UseStatement | K::IncludeStatement => FileStatement { filepath: j.typed("filepath")? }.into(),
    };
    Ok(Node::new(kind, j.position()?, data))
}

pub fn ast_from_json_array(data: &Value) -> Result<NodeList> {
    match data {
        Value::Array(a) => a.iter().map(ast_from_json).collect(),
        Value::Null => Ok(vec![]),
        _ => Err(bad("expected an array of nodes")),
    }
}

pub fn ast_from_json_string(text: &str) -> Result<NodeList> {
    let mut de = serde_json::Deserializer::from_str(text);
    de.disable_recursion_limit(); // a tree may be 5000 levels deep
    let data = serde::Deserialize::deserialize(&mut de).map_err(|e: serde_json::Error| bad(e.to_string()))?;
    de.end().map_err(|e| bad(e.to_string()))?;
    ast_from_json_array(&data)
}

// -- YAML ------------------------------------------------------------------
// ponytail: exactly the shape the JSON tree has: no anchors, no flow style. It reads back only
// what it writes. For anybody else's YAML, put a YAML crate behind these two functions.

/// `v` as C's `%.{digits}g` writes it, which is also what a C++ stream does.
pub fn format_g(v: f64, digits: usize) -> String {
    if !v.is_finite() {
        return if v.is_nan() { "nan" } else if v > 0.0 { "inf" } else { "-inf" }.into();
    }
    let digits = digits.max(1);
    let sci = format!("{v:.*e}", digits - 1);
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let trim = |s: &str| {
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() }
    };
    if exp < -4 || exp >= digits as i32 {
        return format!("{}e{}{:02}", trim(mantissa), if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    trim(&format!("{v:.*}", (digits as i32 - 1 - exp) as usize))
}

fn yaml_scalar(v: &Value) -> String {
    match v {
        Value::Number(n) if n.is_f64() => format_g(n.as_f64().unwrap(), 6),
        Value::String(s) => {
            // Reading a plain one trims it, and takes what it can for a number.
            let quote = matches!(s.as_str(), "" | "null" | "true" | "false")
                || s.contains([':', '#', '\n', '"', '\'', '{', '}', '[', ']', '&', '*', '!', '|', '>', '%', '@', '`', ','])
                || s.starts_with(|c: char| c.is_ascii_digit() || c <= ' ' || matches!(c, '-' | '+' | '.'))
                || s.ends_with(|c| c <= ' ');
            if !quote {
                return s.clone();
            }
            format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
        }
        _ => v.to_string(),
    }
}

fn yaml_block(v: &Value, indent: usize, out: &mut String) {
    let pad = " ".repeat(indent);
    let mut item = |head: &str, v: &Value| {
        *out += &format!("{pad}{head}");
        let empty = v.as_object().map(|m| m.is_empty()).or(v.as_array().map(|a| a.is_empty()));
        match empty {
            None => *out += &format!(" {}\n", yaml_scalar(v)),
            Some(true) => *out += if v.is_array() { " []\n" } else { " {}\n" },
            Some(false) => {
                *out += "\n";
                yaml_block(v, indent + 2, out);
            }
        }
    };
    match v {
        Value::Array(a) if a.is_empty() => *out += &format!("{pad}[]\n"),
        Value::Array(a) => a.iter().for_each(|v| item("-", v)),
        _ => v.as_object().into_iter().flatten().for_each(|(k, v)| item(&format!("{k}:"), v)),
    }
}

fn parse_scalar(raw: &str) -> Value {
    match raw {
        "null" => return Value::Null,
        "true" => return true.into(),
        "false" => return false.into(),
        "[]" => return json!([]),
        "{}" => return json!({}),
        _ => {}
    }
    if let Some(body) = raw.strip_prefix('"') {
        let body = &body[..body.char_indices().next_back().map_or(0, |(i, _)| i)];
        let mut out = String::new();
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some(c) => out.push(c),
                    None => out.push('\\'),
                },
                c => out.push(c),
            }
        }
        return out.into();
    }
    match raw.parse::<f64>() {
        Ok(v) if v.is_finite() => v.into(),
        _ => raw.into(),
    }
}

struct YamlParser<'a> {
    lines: Vec<&'a str>, // blank ones left out
    pos: usize,
}
impl<'a> YamlParser<'a> {
    /// The next line's text if it stands at `indent`.
    fn line(&self, indent: usize) -> Option<&'a str> {
        let line = *self.lines.get(self.pos)?;
        let text = line.trim_start_matches(' ');
        (line.len() - text.len() == indent).then_some(text)
    }
    fn value(&mut self, rest: &str, indent: usize) -> Value {
        self.pos += 1;
        match rest.trim_matches(' ').trim_end_matches([' ', '\r']) {
            "" => self.block(indent + 2),
            rest => parse_scalar(rest),
        }
    }
    fn block(&mut self, indent: usize) -> Value {
        let dash = |s: &'a str| s.strip_prefix('-').filter(|r| r.is_empty() || r.starts_with(' '));
        match self.line(indent) {
            None => Value::Null,
            Some(first) if dash(first).is_some() => {
                let mut arr = vec![];
                while let Some(rest) = self.line(indent).and_then(dash) {
                    arr.push(self.value(rest, indent));
                }
                Value::Array(arr)
            }
            Some(_) => {
                let mut map = Map::new();
                while let Some((key, rest)) = self.line(indent).and_then(|l| l.split_once(':')) {
                    let v = self.value(rest, indent);
                    map.insert(key.into(), v);
                }
                Value::Object(map)
            }
        }
    }
}

pub fn ast_to_yaml_string(nodes: &[NodeRef], include_position: bool) -> String {
    let mut out = String::new();
    yaml_block(&ast_list_to_json(nodes, include_position), 0, &mut out);
    out
}

pub fn ast_from_yaml_string(text: &str) -> Result<NodeList> {
    let lines: Vec<&str> = text.split('\n').filter(|l| !l.trim_start_matches(' ').is_empty()).collect();
    let indent = lines.first().map_or(0, |l| l.len() - l.trim_start_matches(' ').len());
    ast_from_json_array(&YamlParser { lines, pos: 0 }.block(indent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_doubles_are_written_as_nlohmann_writes_them() {
        for (v, text) in [
            (0.0001, "0.0001"),
            (1e-5, "1e-05"),
            (1.13366e-5, "1.13366e-05"),
            (1e14, "100000000000000.0"),
            (1e15, "1e+15"),
            (-1.5e300, "-1.5e+300"),
            (0.0, "0.0"),
            (f64::INFINITY, "null"),
        ] {
            assert_eq!(json_double(v), text);
        }
    }
    #[test]
    fn empty_containers() {
        let mut yaml = String::new();
        yaml_block(&serde_json::json!({"a": {}, "b": []}), 0, &mut yaml);
        assert_eq!(yaml, "a: {}\nb: []\n");
        assert_eq!(dump_json(&serde_json::json!({"a": {}}), 0), "{\n\"a\": {}\n}");
    }
    #[test]
    fn number_text() {
        for (v, g) in [(0.0, "0"), (1e6, "1e+06"), (123456.0, "123456"), (0.0001, "0.0001"), (1e-5, "1e-05"), (1.23456789, "1.23457")] {
            assert_eq!(format_g(v, 6), g);
        }
        for (v, j) in [(1.0, "1.0"), (1e15, "1e+15"), (1e14, "100000000000000.0"), (0.001, "0.001"), (1e-6, "1e-06"), (0.5, "0.5")] {
            assert_eq!(json_double(v), j);
        }
    }
}
