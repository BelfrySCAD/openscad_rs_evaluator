//! export_as(): names a part for the formats that keep parts apart.

use super::prelude::*;
use std::collections::HashMap;

pub fn resolve_export_as(ev: &mut Evaluator, call: &Call, ctx: &EvalContext) -> EvalResult<CsgParams> {
    let (args, inner) = resolve_call_args(ev, call, ctx)?;
    let mut params = CsgParams::new();
    match args.get(0, "name") {
        Value::Str(s) if !s.is_empty() => {
            params.insert("name", Value::Str(s));
        }
        _ => ev.warn(
            "export_as() needs a non-empty name string; its children are exported unnamed",
            Some(call.position()),
        ),
    }
    super::eval_block(ev, call, &inner)?;
    Ok(params)
}
pub fn generate_export_as(
    _: &mut Evaluator,
    params: &CsgParams,
    children: &[CsgRef],
    _: &NodeRef,
) -> EvalResult<Vec<ColoredBody>> {
    let mut bodies = flatten_bodies(children);
    if let Some(name) = param(params, "name").as_str() {
        for b in &mut bodies {
            match b.export_name {
                None => b.export_name = Some(name.to_string()),
                Some(_) => b.export_owners.insert(0, name.to_string()),
            }
        }
    }
    Ok(bodies)
}

/// Its children's bodies stay apart.
fn keeps_child_bodies(n: &CsgNode) -> bool {
    n.is_group
        || matches!(
            n.kind,
            "translate" | "rotate" | "scale" | "mirror" | "multmatrix" | "resize" | "color" | "highlight"
                | "background" | "show_only" | "render" | "profile_time" | "export_as" | "children"
        )
}
/// Warns of names that are lost in a union or used twice.
pub(crate) fn check_export_names(ev: &mut Evaluator, tree: &[CsgRef]) {
    let mut uses: HashMap<Vec<SharedString>, usize> = HashMap::new();
    // (node, the names around it, what merges it with others)
    let mut stack: Vec<(&CsgRef, Vec<SharedString>, Option<&'static str>)> =
        tree.iter().rev().map(|n| (n, vec![], None)).collect();
    while let Some((n, mut path, mut merger)) = stack.pop() {
        if n.kind == "export_as" {
            if let (Some(name), Some(node)) = (param(&n.params, "name").as_str(), &n.node) {
                let pos = Some(&node.position);
                if let Some(m) = merger {
                    let text = format!(
                        "export_as(\"{name}\") is inside {m}(), which merges it with its siblings, so the name is lost"
                    );
                    ev.warn(&text, pos);
                } else {
                    path.push(name.clone());
                    let count = uses.entry(path.clone()).or_default();
                    *count += 1;
                    if *count == 2 {
                        let text = format!(
                            "export_as(\"{name}\") is used more than once; those parts are merged into one part named \"{name}\""
                        );
                        ev.warn(&text, pos);
                    }
                }
            }
        } else if merger.is_none() && !keeps_child_bodies(n) {
            merger = Some(n.kind);
        }
        stack.extend(n.children.iter().rev().map(|c| (c, path.clone(), merger)));
    }
}
