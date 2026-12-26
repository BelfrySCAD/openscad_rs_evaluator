//! Generated geometry kept from one render to the next.

use crate::colored_body::ColoredBody;
use crate::csg_node::{CacheKey, CsgNode, CsgParams, CsgRef};
use crate::eval_error::EvalResult;
use crate::value::{check_value_depth, Value};
use rustc_hash::FxHashMap;
use std::fmt::Write;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;

#[derive(Clone, Default)]
pub struct CachedSubtree {
    pub bodies: Vec<ColoredBody>,
    /// Already worded; given again on each hit.
    pub warnings: Vec<String>,
    /// (mesh id, preorder place in the subtree of the node that made it).
    pub attribution: Vec<(u32, u32)>,
}

/// Shared by the renders of one document, on any thread.
#[derive(Default)]
pub struct ManifoldCache(Mutex<Inner>);
#[derive(Default)]
struct Inner {
    entries: FxHashMap<Key, (CachedSubtree, u64)>,
    keep_renders: u64,
    generation: u64,
}
type Key = Box<str>;

impl ManifoldCache {
    /// Forgets what the last `keep_renders` renders did not use; 0 keeps everything.
    pub fn new(keep_renders: u32) -> Self {
        ManifoldCache(Mutex::new(Inner { keep_renders: keep_renders.into(), ..Default::default() }))
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn get(&self, key: &str) -> Option<CachedSubtree> {
        let mut c = self.lock();
        let now = c.generation;
        c.entries.get_mut(key).map(|(v, used)| {
            *used = now;
            v.clone()
        })
    }
    pub fn put(&self, key: &str, value: CachedSubtree) {
        let mut c = self.lock();
        let now = c.generation;
        c.entries.insert(key.into(), (value, now));
    }
    pub fn clear(&self) {
        self.lock().entries.clear();
    }
    /// Marks it used, as `get` does.
    pub fn touch(&self, key: &str) {
        let mut c = self.lock();
        let now = c.generation;
        if let Some((_, used)) = c.entries.get_mut(key) {
            *used = now;
        }
    }
    pub fn begin_render(&self) {
        let mut c = self.lock();
        c.generation += 1;
        let (now, keep) = (c.generation, c.keep_renders);
        if keep > 0 {
            c.entries.retain(|_, (_, used)| now - *used <= keep);
        }
    }
    pub fn size(&self) -> usize {
        self.lock().entries.len()
    }
}

/// Appends the value; every different value gives a different text.
fn canon(out: &mut String, v: &Value, depth: usize, has_closure: &mut bool) -> EvalResult<()> {
    let _ = match v {
        Value::Undef => write!(out, "u"),
        Value::Bool(b) => write!(out, "b{}", if *b { 'T' } else { 'F' }),
        Value::Num(d) => write!(out, "d{:016x}", d.to_bits()),
        Value::Str(s) => write!(out, "s{}:{}", s.len(), &**s),
        Value::Range(r) => {
            write!(out, "r{:016x}{:016x}{:016x}", r.start.to_bits(), r.step.to_bits(), r.end.to_bits())
        }
        Value::List(l) => {
            check_value_depth(depth + 1)?;
            let _ = write!(out, "L{}(", l.len());
            for item in l.iter() {
                canon(out, item, depth + 1, has_closure)?;
            }
            write!(out, ")")
        }
        Value::Object(o) => {
            check_value_depth(depth + 1)?;
            let _ = write!(out, "O{}(", o.items().len());
            for (k, item) in o.items() {
                let _ = write!(out, "{}:{}", k.len(), &**k);
                canon(out, item, depth + 1, has_closure)?;
            }
            write!(out, ")")
        }
        Value::Closure(c) => {
            *has_closure = true;
            write!(out, "F{:?};", c.node.as_ref().map(std::sync::Arc::as_ptr))
        }
    };
    Ok(())
}

/// Two independent hashes: a child's key can be long, and a tree of them would be longer still.
fn digest(out: &mut String, s: &str) {
    let mut fx = rustc_hash::FxHasher::default();
    let mut sip = DefaultHasher::new();
    s.hash(&mut fx);
    s.hash(&mut sip);
    let _ = write!(out, "{:016x}{:016x}", sip.finish(), fx.finish());
}

fn key_node(n: &CsgNode) -> EvalResult<CacheKey> {
    let params = |p: &CsgParams, out: &mut String, has_closure: &mut bool| -> EvalResult<()> {
        // What a $-variable was does not matter: what the builtin made of it is a parameter too.
        let own = p.iter().filter(|(k, _)| !k.starts_with('$'));
        let _ = write!(out, "P{}(", own.clone().count());
        // A function counts even in a $-variable.
        for (_, v) in p.iter().filter(|(k, _)| k.starts_with('$')) {
            canon(&mut String::new(), v, 0, has_closure)?;
        }
        for (k, v) in own {
            let _ = write!(out, "{}:{k}", k.len());
            canon(out, v, 0, has_closure)?;
        }
        out.push(')');
        Ok(())
    };
    let mut has_closure = false;
    let mut out = format!("N({}:{}{}", n.kind.len(), n.kind, !n.is_group as u8);
    params(&n.params, &mut out, &mut has_closure)?;
    let _ = write!(out, "{}[", n.children.len());
    for c in &n.children {
        let key = c.key.get().expect("children are keyed first");
        digest(&mut out, &key.text);
        has_closure |= key.has_closure;
    }
    out += "])";
    Ok(CacheKey { text: out.into(), has_closure })
}

/// The same for two trees that generate the same geometry.
pub fn cache_key(root: &CsgRef) -> EvalResult<&CacheKey> {
    let mut stack: Vec<&CsgRef> = vec![root];
    while let Some(&n) = stack.last() {
        let before = stack.len();
        if n.key.get().is_none() {
            stack.extend(n.children.iter().filter(|c| c.key.get().is_none()));
        }
        if stack.len() == before {
            if n.key.get().is_none() {
                let _ = n.key.set(key_node(n)?);
            }
            stack.pop();
        }
    }
    Ok(root.key.get().unwrap())
}
