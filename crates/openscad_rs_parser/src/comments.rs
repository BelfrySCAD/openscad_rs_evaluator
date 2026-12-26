//! Puts comments back into a parsed tree. The lexer drops them, so the source is scanned again:
//! comments on their own lines go into the top-level list with the blank lines between them;
//! inline ones wrap the nearest expression (inline_comment_attach.rs).

use crate::ast::*;
use crate::inline_comment_attach::{attach_declaration_comments, attach_inline_comments};
use crate::{Position, SharedString};

fn text(bytes: &[u8]) -> SharedString {
    String::from_utf8_lossy(bytes).as_ref().into()
}

fn line_start(code: &[u8], at: usize) -> usize {
    code[..at].iter().rposition(|c| *c == b'\n').map_or(0, |nl| nl + 1)
}

/// Every comment in the source. A `//` inside a string literal is not one.
fn extract_comments(code: &[u8], origin: &SharedString) -> NodeList {
    let n = code.len();
    let mut comments = vec![];
    let mut add = |kind, start: usize, end: usize, data: NodeData| {
        let line = 1 + code[..start].iter().filter(|c| **c == b'\n').count();
        let column = start - line_start(code, start) + 1;
        let pos = Position::new(origin.clone(), line as i32, column as i32, start as i32, end as i32);
        comments.push(Node::new(kind, pos, data));
    };
    let mut i = 0;
    while i < n {
        if code[i] == b'"' {
            i += 1;
            while i < n && code[i] != b'"' {
                i += if code[i] == b'\\' && i + 1 < n { 2 } else { 1 };
            }
            i = (i + 1).min(n);
        } else if code[i..].starts_with(b"//") {
            let end = code[i..].iter().position(|c| *c == b'\n').map_or(n, |k| i + k);
            add(NodeKind::CommentLine, i, end, CommentLine { text: text(&code[i + 2..end]) }.into());
            i = end;
        } else if code[i..].starts_with(b"/*") {
            let close = code[i + 2..].windows(2).position(|w| w == b"*/").map(|k| i + 2 + k);
            let end = close.map_or(n, |k| k + 2);
            add(NodeKind::CommentSpan, i, end, CommentSpan { text: text(&code[i + 2..close.unwrap_or(n)]) }.into());
            i = end;
        } else {
            i += 1;
        }
    }
    comments
}

/// Whether a comment shares its line with code.
fn is_inline_comment(comment: &Node, code: &[u8]) -> bool {
    let start = comment.position.start_offset as usize;
    let end = comment.position.end_offset as usize;
    if !code[line_start(code, start)..start].trim_ascii().is_empty() {
        return true;
    }
    if comment.kind() != NodeKind::CommentSpan {
        return false;
    }
    let after = code[end..].split(|c| *c == b'\n').next().unwrap_or(&[]).trim_ascii();
    !after.is_empty() && !after.starts_with(b"//") && !after.starts_with(b"/*")
}

/// Merges the standalone comments into the top-level list in source order.
fn inject_comments(nodes: NodeList, comments: NodeList, code: &[u8], origin: &SharedString) -> NodeList {
    if comments.is_empty() {
        return nodes;
    }
    let lines: Vec<&[u8]> = code.split(|c| *c == b'\n').collect();
    let mut result = vec![];
    let mut comments = comments.into_iter().peekable();
    let mut prev_end_line = 0;
    for node in nodes {
        while let Some(comment) = comments.next_if(|c| c.position.line < node.position.line) {
            let line = comment.position.line;
            if prev_end_line > 0 {
                for gap in prev_end_line + 1..line {
                    if lines.get(gap as usize - 1).is_none_or(|l| l.trim_ascii().is_empty()) {
                        let pos = Position::new(origin.clone(), gap, 1, 0, 0);
                        result.push(Node::new(NodeKind::BlankLine, pos, NodeData::BlankLine));
                    }
                }
            }
            let extra = comment.cast::<CommentSpan>().map_or(0, |c| c.text.matches('\n').count());
            prev_end_line = line + extra as i32;
            result.push(comment);
        }
        let mut end_line = node.position.line;
        if node.position.end_offset > 0 {
            let end = (node.position.end_offset as usize).min(code.len());
            end_line = 1 + code[..end].iter().filter(|c| **c == b'\n').count() as i32;
        }
        prev_end_line = prev_end_line.max(end_line);
        result.push(node);
    }
    result.extend(comments);
    result
}

pub fn attach_comments(mut nodes: NodeList, code: &[u8], origin: &str) -> NodeList {
    let origin: SharedString = origin.into();
    let mut comments: Vec<Option<NodeRef>> = extract_comments(code, &origin).into_iter().map(Some).collect();
    attach_declaration_comments(&mut nodes, code, &mut comments);
    let (inline, standalone) = comments.into_iter().flatten().partition(|c| is_inline_comment(c, code));
    attach_inline_comments(&mut nodes, inline);
    inject_comments(nodes, standalone, code, &origin)
}
