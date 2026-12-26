//! Formats a parsed AST back into source text.

use crate::ast::*;

const LINE_LIMIT: usize = 80;

fn pad(n: usize) -> String {
    " ".repeat(n)
}
fn join(items: &[String], sep: &str) -> String {
    items.join(sep)
}
fn show<T: std::fmt::Display>(items: &[T], sep: &str) -> String {
    Joined(items, sep).to_string()
}
fn any_newline(items: &[String]) -> bool {
    items.iter().any(|s| s.contains('\n'))
}
fn last_line(s: &str) -> usize {
    s.rfind('\n').map_or(0, |i| i + 1)
}
/// Whether the last line holds a `//` comment: nothing may follow it on that line.
fn ends_with_line_comment(s: &str) -> bool {
    s[last_line(s)..].contains("//")
}
fn any_line_comment(items: &[String]) -> bool {
    items.iter().any(|s| ends_with_line_comment(s))
}
/// Adds `end` before a trailing `//` comment, not into it.
fn terminate(s: &str, end: &str) -> String {
    let line = last_line(s);
    match s[line..].find("//") {
        None => format!("{s}{end}"),
        Some(i) => format!("{}{end} {}", &s[..line + i], &s[line + i..]),
    }
}

fn assign(a: &Assignment, indent: usize, w: usize) -> String {
    format!("{} = {}", a.name.name, expr(&a.expr, indent, w))
}
fn assigns(list: &Assignments, indent: usize, w: usize) -> Vec<String> {
    list.iter().map(|a| assign(a, indent, w)).collect()
}
fn argument(arg: &Node, indent: usize, w: usize) -> String {
    match &arg.data {
        NodeData::PositionalArgument(a) => expr(&a.expr, indent, w),
        NodeData::NamedArgument(a) => format!("{}={}", a.name.name, expr(&a.expr, indent, w)),
        _ => arg.to_string(),
    }
}
fn arguments(list: &[NodeRef], indent: usize, w: usize) -> Vec<String> {
    list.iter().map(|a| argument(a, indent, w)).collect()
}
fn parameter(p: &ParameterDeclaration) -> String {
    let mut s = String::new();
    for c in &p.leading_comments {
        s += &format!("{c} ");
    }
    s += &p.name.name;
    if let Some(d) = p.default_value.as_ref().filter(|d| d.kind() != NodeKind::UndefinedLiteral) {
        s += &format!("={d}");
    }
    for c in &p.trailing_comments {
        s += &format!(" {c}");
    }
    s
}

/// `head(` with one item per line. An item that starts with a `//` line puts that line at the
/// end of the item before it: alone on a line it would read back as a standalone comment.
fn multiline_args(head: &str, args: &[String], indent: usize, w: usize) -> String {
    let inner = pad(indent + w);
    let mut lines: Vec<String> = vec![];
    for (i, item) in args.iter().enumerate() {
        let end = if i + 1 < args.len() { "," } else { "" };
        if !item.starts_with("//") {
            lines.push(inner.clone() + &terminate(item, end));
            continue;
        }
        let (comment, rest) = item.split_once('\n').unwrap_or((item, ""));
        match lines.last_mut() {
            Some(l) => *l += &format!("  {comment}"),
            None => lines.push(inner.clone() + comment),
        }
        if rest.is_empty() {
            let l = lines.last_mut().unwrap();
            *l = terminate(l, end);
        } else {
            lines.push(terminate(rest, end)); // already indented
        }
    }
    format!("{head}(\n{}\n{})", join(&lines, "\n"), pad(indent))
}

fn commented(n: &Node) -> Option<&CommentedExpr> {
    n.cast()
}

fn branch(n: &Node, indent: usize, w: usize) -> String {
    expr(n, indent + w + if n.kind() == NodeKind::TernaryOp { 0 } else { 2 }, w)
}

fn ternary(t: &TernaryOp, indent: usize, w: usize) -> String {
    let past_comment = |n: &'_ NodeRef| commented(n).map_or(n.clone(), |c| c.expr.clone());
    let inner = pad(indent + w);
    if past_comment(&t.false_expr).kind() != NodeKind::TernaryOp {
        return format!(
            "{}\n{inner}? {}\n{inner}: {}",
            t.condition,
            branch(&t.true_expr, indent, w),
            branch(&t.false_expr, indent, w)
        );
    }
    // A chain: one `cond ?` line and one value line per link.
    let outer = pad(indent);
    let mut lines = vec![];
    let mut link = |t: &TernaryOp, prefix: &str| {
        lines.push(format!("{prefix}{} ?\n{inner}{}", t.condition, expr(&t.true_expr, indent + w, w)));
    };
    link(t, "");
    let mut last = t.false_expr.clone();
    loop {
        let bare = past_comment(&last);
        let Some(next) = bare.cast::<TernaryOp>() else { break };
        link(next, &format!("{outer}: "));
        last = next.false_expr.clone();
    }
    lines.push(format!("{outer}: {}", expr(&last, indent + w, w)));
    join(&lines, "\n")
}

fn commented_expr(e: &CommentedExpr, indent: usize, w: usize) -> String {
    // Everything up to the last `//` comment gets lines of its own.
    let own = e.leading_comments.iter().rposition(|c| c.kind() == NodeKind::CommentLine).map_or(0, |i| i + 1);
    let mut lines: Vec<String> = e.leading_comments[..own].iter().map(|c| c.to_string()).collect();
    let mut body = String::new();
    for c in &e.leading_comments[own..] {
        body += &format!("{c} ");
    }
    body += &expr(&e.expr, indent, w);
    for c in &e.trailing_comments {
        body += &format!(" {c}");
    }
    lines.push(body);
    join(&lines, &format!("\n{}", pad(indent)))
}

/// `word(a, b)` or, over several lines, one item per line.
fn header(word: &str, items: &[String], multiline: bool, indent: usize, w: usize) -> String {
    if multiline {
        let inner = pad(indent + w);
        format!("{word}(\n{inner}{}\n{})", join(items, &format!(",\n{inner}")), pad(indent))
    } else {
        format!("{word}({})", join(items, ", "))
    }
}

/// A list element: the `//` comments before it, and the rest of it as text.
fn list_item(e: &NodeRef, indent: usize, w: usize) -> (Vec<String>, String) {
    if let Some(ce) = commented(e) {
        let (own, rest): (Vec<_>, Vec<_>) =
            ce.leading_comments.iter().partition(|c| c.kind() == NodeKind::CommentLine);
        if !own.is_empty() {
            let own = own.iter().map(|c| c.to_string()).collect();
            if rest.is_empty() && ce.trailing_comments.is_empty() {
                return (own, list_elem(&ce.expr, indent, w));
            }
            let mut s = String::new();
            for c in rest {
                s += &format!("{c} ");
            }
            s += &ce.expr.to_string();
            for c in &ce.trailing_comments {
                s += &format!(" {c}");
            }
            return (own, s);
        }
    }
    (vec![], list_elem(e, indent, w))
}

fn list_comprehension(n: &ListComprehension, indent: usize, w: usize) -> String {
    let inner = pad(indent + w);
    let (comments, items): (Vec<_>, Vec<_>) = n.elements.iter().map(|e| list_item(e, indent + w, w)).unzip();
    if comments.iter().all(Vec::is_empty) && !any_newline(&items) && !any_line_comment(&items) {
        let line = format!("[{}]", join(&items, ", "));
        if line.len() + indent <= LINE_LIMIT {
            return line;
        }
    }
    let mut lines: Vec<String> = vec![];
    for (i, (own, item)) in comments.iter().zip(&items).enumerate() {
        if !own.is_empty() {
            match lines.last_mut() {
                Some(l) => *l += &format!("  {}", join(own, "  ")),
                None => lines.extend(own.iter().map(|c| format!("{inner}{c}"))),
            }
        }
        let comma = if i + 1 == items.len() { "" } else { "," };
        lines.push(inner.clone() + &terminate(item, comma));
    }
    format!("[\n{}\n{}]", join(&lines, "\n"), pad(indent))
}

fn expr(node: &Node, indent: usize, w: usize) -> String {
    use NodeData as D;
    let p = pad(indent);
    match &node.data {
        D::CommentedExpr(n) => commented_expr(n, indent, w),
        D::TernaryOp(n) => ternary(n, indent, w),
        D::ArgsBody(n) => {
            let word = match node.kind() {
                NodeKind::AssertOp => "assert",
                NodeKind::EchoOp => "echo",
                _ => "profile_time",
            };
            let head = format!("{word}({})", show(&n.arguments, ", "));
            if n.body.kind() == NodeKind::UndefinedLiteral && node.kind() != NodeKind::ProfileTimeOp {
                return head;
            }
            format!("{head}\n{p}{}", expr(&n.body, indent, w))
        }
        D::LetOp(n) => {
            let items = assigns(&n.assignments, indent + w, w);
            let head = header("let", &items, items.len() > 1 || any_newline(&items), indent, w);
            format!("{head}\n{p}{}", expr(&n.body, indent, w))
        }
        D::PrimaryCall(n) => {
            let line = node.to_string();
            if line.len() + indent > LINE_LIMIT || ends_with_line_comment(&line) {
                return multiline_args(&n.left.to_string(), &arguments(&n.arguments, indent + w, w), indent, w);
            }
            line
        }
        D::BinaryOp(n) => {
            let left = expr(&n.left, indent, w);
            if left.starts_with("[\n") {
                return format!("{left} {} {}", operator_symbol(node.kind()), expr(&n.right, indent, w));
            }
            node.to_string()
        }
        D::ListComprehension(n) => list_comprehension(n, indent, w),
        // Always braced: a lone bare child would swallow the statement's `;`.
        D::RenderExpression(n) => format!("render({}) {}", show(&n.arguments, ", "), block(&n.children, indent, w)),
        D::ModuleLiteral(n) => {
            format!("module({}) {}", show(&n.decl.parameters, ", "), block(&n.decl.children, indent, w))
        }
        _ => node.to_string(),
    }
}

/// A value, and the trailing comments that must come after the statement's `;`.
fn value_before_end(e: &Node, indent: usize, w: usize) -> (String, String) {
    if let Some(ce) = commented(e) {
        if ce.trailing_comments.iter().any(|c| c.kind() == NodeKind::CommentLine) {
            let mut value = String::new();
            for c in &ce.leading_comments {
                value += &format!("{c} ");
            }
            value += &expr(&ce.expr, indent, w);
            return (value, ce.trailing_comments.iter().map(|c| format!(" {c}")).collect());
        }
    }
    (expr(e, indent, w), String::new())
}

fn list_elem(elem: &Node, indent: usize, w: usize) -> String {
    use NodeData as D;
    let p = pad(indent);
    let inner = pad(indent + w);
    match &elem.data {
        D::ListCompLet(n) if elem.kind() == NodeKind::ListCompFor => {
            let items = assigns(&n.assignments, indent + w, w);
            let long = "for (".len() + join(&items, ", ").len() + 1 + indent > LINE_LIMIT;
            let head = header("for ", &items, any_newline(&items) || long, indent, w);
            format!("{head}\n{inner}{}", list_elem(&n.body, indent + w, w))
        }
        D::ListCompCFor(n) => {
            let (inits, incrs) = (assigns(&n.inits, indent + w, w), assigns(&n.incrs, indent + w, w));
            let cond = n.condition.to_string();
            let body = list_elem(&n.body, indent + w, w);
            let (i, c) = (join(&inits, ", "), join(&incrs, ", "));
            let head = format!("for ({i}; {cond}; {c})");
            if any_newline(&inits) || any_newline(&incrs) || cond.contains('\n') || head.len() + indent > LINE_LIMIT {
                return format!("for (\n{inner}{i};\n{inner}{cond};\n{inner}{c}\n{p})\n{inner}{body}");
            }
            format!("{head}\n{inner}{body}")
        }
        D::ListCompLet(n) => {
            let items = assigns(&n.assignments, indent + w, w);
            let head = header("let", &items, items.len() > 1 || any_newline(&items), indent, w);
            format!("{head}\n{p}{}", list_elem(&n.body, indent, w))
        }
        D::LetOp(n) => {
            let items = assigns(&n.assignments, indent + w, w);
            let body = expr(&n.body, indent, w);
            let multiline = items.len() > 1 || any_newline(&items);
            let head = header("let", &items, multiline, indent, w);
            if multiline || body.contains('\n') || head.len() + 1 + body.len() + indent > LINE_LIMIT {
                return format!("{head}\n{p}{body}");
            }
            format!("{head} {body}")
        }
        D::ListComprehension(_) => expr(elem, indent, w),
        D::ListCompIf(n) => format!("if ({})\n{inner}{}", n.condition, list_elem(&n.true_expr, indent + w, w)),
        D::ListCompIfElse(n) => format!(
            "if ({})\n{inner}{}\n{p}else\n{inner}{}",
            n.condition,
            list_elem(&n.true_expr, indent + w, w),
            list_elem(&n.false_expr, indent + w, w)
        ),
        D::ListCompEach(n) => format!("each {}", list_elem(&n.body, indent, w)),
        _ => elem.to_string(),
    }
}

/// What follows a module call: `;`, one child on its own line, or a block.
fn child(nodes: &[NodeRef], indent: usize, w: usize) -> String {
    match nodes {
        [] => ";".into(),
        [one] => format!("\n{}", instantiation(one, indent + w, w, "")),
        many => {
            let inner: Vec<_> = many.iter().map(|n| instantiation(n, indent + w, w, "")).collect();
            format!(" {{\n{}\n{}}}", join(&inner, "\n"), pad(indent))
        }
    }
}

fn block(nodes: &[NodeRef], indent: usize, w: usize) -> String {
    if nodes.is_empty() {
        return "{}".into();
    }
    let inner: Vec<_> = nodes.iter().map(|n| statement(n, indent + w, w)).collect();
    format!("{{\n{}\n{}}}", join(&inner, "\n"), pad(indent))
}

fn instantiation(node: &Node, indent: usize, w: usize, prefix: &str) -> String {
    use NodeData as D;
    let start = pad(indent) + prefix;
    let call = |head: String, args: &[NodeRef]| {
        let line = format!("{head}({})", show(args, ", "));
        if line.len() > LINE_LIMIT || ends_with_line_comment(&line) {
            return multiline_args(&head, &arguments(args, indent + w, w), indent, w);
        }
        line
    };
    match &node.data {
        D::Assignment(_) => statement(node, indent, w),
        // Stacked modifiers print outermost first, as written.
        D::Modifier(n) => instantiation(&n.child, indent, w, &format!("{prefix}{}", operator_symbol(node.kind()))),
        D::ModularCall(n) => {
            let receiver = n.receiver.as_ref().map_or(String::new(), |r| expr(r, indent, w) + ".");
            call(format!("{start}{receiver}{}", n.name.name), &n.arguments) + &child(&n.children, indent, w)
        }
        D::ModularArgs(n) => {
            let word = if node.kind() == NodeKind::ModularEcho { "echo" } else { "assert" };
            call(start + word, &n.arguments) + &child(&n.children, indent, w)
        }
        D::ModularFor(n) => {
            let items = assigns(&n.assignments, indent + w, w);
            let (word, long) = match node.kind() {
                NodeKind::ModularLet => ("let ", items.len() > 1),
                kind => {
                    let word = if kind == NodeKind::ModularFor { "for " } else { "intersection_for " };
                    (word, header(&format!("{start}{word}"), &items, false, indent, w).len() > LINE_LIMIT)
                }
            };
            let multiline = long || any_newline(&items) || any_line_comment(&items);
            header(&format!("{start}{word}"), &items, multiline, indent, w) + &child(&n.body, indent, w)
        }
        D::ModularIf(n) => format!("{start}if ({}){}", n.condition, child(&n.true_branch, indent, w)),
        D::ModularIfElse(n) => {
            let yes = child(&n.true_branch, indent, w);
            let gap = if yes.starts_with(" {") { " ".into() } else { format!("\n{}", pad(indent)) };
            format!("{start}if ({}){yes}{gap}else{}", n.condition, child(&n.false_branch, indent, w))
        }
        _ => format!("{start}{node};"),
    }
}

fn spaced(comments: &Comments) -> String {
    if comments.is_empty() { String::new() } else { format!(" {}", show(comments, " ")) }
}

/// `function name(params)`, over several lines if `tail` would not fit after it.
fn signature(head: String, params: &Parameters, post: &Comments, tail: &str, indent: usize, w: usize) -> String {
    let items: Vec<String> = params.iter().map(|p| parameter(p)).collect();
    let post = spaced(post);
    let line = format!("{head}({}){post}{tail}", join(&items, ", "));
    if line.len() > LINE_LIMIT {
        return multiline_args(&head, &items, indent, w) + &post + tail;
    }
    line
}

fn statement(node: &Node, indent: usize, w: usize) -> String {
    use NodeData as D;
    let p = pad(indent);
    match &node.data {
        D::BlankLine => String::new(),
        D::CommentLine(_) | D::CommentSpan(_) | D::FileStatement(_) => format!("{p}{node}"),
        D::Assignment(n) => {
            let name = &n.name.name;
            let (value, after) = value_before_end(&n.expr, indent, w);
            let line = format!("{p}{name} = {value};{after}");
            let list = value.starts_with("[\n");
            if !list && line.split('\n').next().unwrap().len() <= LINE_LIMIT {
                return line;
            }
            let (value, after) = value_before_end(&n.expr, indent + w, w);
            if list {
                return format!("{p}{name} = {value};{after}");
            }
            format!("{p}{name} =\n{}{value};{after}", pad(indent + w))
        }
        D::FunctionDeclaration(n) => {
            let head =
                format!("{p}function{} {}{}", spaced(&n.pre_name_comments), n.name.name, spaced(&n.post_name_comments));
            let sig = signature(head, &n.parameters, &n.post_params_comments, " =", indent, w);
            let (value, after) = value_before_end(&n.expr, indent + w, w);
            format!("{sig}\n{}{value};{after}", pad(indent + w))
        }
        D::ModuleDeclaration(n) => {
            let head =
                format!("{p}module{} {}{}", spaced(&n.pre_name_comments), n.name.name, spaced(&n.post_name_comments));
            let sig = signature(head, &n.parameters, &n.post_params_comments, "", indent, w);
            format!("{sig} {}", block(&n.children, indent, w))
        }
        _ if node.kind().is_module_instantiation() => instantiation(node, indent, w, ""),
        _ => format!("{p}{node}"),
    }
}

/// Puts a line that is only `)` and the `[` line after it on one line.
fn coalesce_paren_bracket(text: &str) -> String {
    let blank = [' ', '\t'];
    let mut out: Vec<String> = vec![];
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        if line.trim_matches(blank) == ")" {
            if let Some(next) = lines.next_if(|l| l.trim_start_matches(blank).starts_with('[')) {
                let indent = line.len() - line.trim_start_matches(blank).len();
                out.push(format!("{}) {}", pad(indent), next.trim_start_matches(blank)));
                continue;
            }
        }
        out.push(line.into());
    }
    join(&out, "\n")
}

/// Source text that parses back to the same tree, though not always the same text.
pub fn to_openscad(nodes: &[NodeRef], indent_width: usize) -> String {
    let mut parts: Vec<String> = vec![];
    let mut after_declaration = false;
    for node in nodes {
        let blank = node.kind() == NodeKind::BlankLine;
        if after_declaration && !blank {
            parts.extend([String::new(), String::new()]);
        }
        parts.push(statement(node, 0, indent_width));
        if !blank {
            after_declaration = matches!(node.kind(), NodeKind::ModuleDeclaration | NodeKind::FunctionDeclaration);
        }
    }
    coalesce_paren_bracket(&join(&parts, "\n"))
}
