//! Variable bindings: a stack per name instead of a map per scope.
//!
//! Entering a scope opens a new level and copies nothing. A name's value as seen from a level is
//! its newest entry on that level's chain of parents. Leaving the scope removes what it bound.
//! The view of a level is a handle, and the level closes when its last handle goes: a closure that
//! outlives its maker holds one, so what it captured stays.

use crate::value::Value;
use openscad_rs_parser::{ScopeId, SharedString};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

struct Entry<T> {
    value: T,
    level: i32,
}
struct Level {
    /// 0 for none, -1 for a level that is gone.
    parent: i32,
    /// The views of it, and the levels that read through it.
    handles: u32,
    /// It holds a bound method's `self`.
    binds_self: bool,
    /// On a module call's own level: the scope its body's declarations are declared in.
    body: Option<ScopeId>,
    /// An ancestor further up, chosen by comparing the two jumps before it so that any ancestor is
    /// O(log depth) steps away: a $-variable is looked for through every call still running.
    jump: i32,
    depth: i32,
}

pub struct ScopeTrailStorage<T> {
    ids: FxHashMap<SharedString, u32>,
    names: Vec<SharedString>,
    /// By name id: that name's entries, ascending by level.
    stacks: Vec<Vec<Entry<T>>>,
    /// By level: the names bound at it. Slots keep their room for the next level of that number.
    dirty: Vec<Vec<u32>>,
    levels: Vec<Level>,
}

impl<T> Default for ScopeTrailStorage<T> {
    fn default() -> Self {
        ScopeTrailStorage {
            ids: FxHashMap::default(),
            names: vec![],
            stacks: vec![],
            dirty: vec![vec![]],
            levels: vec![Level { parent: 0, handles: 0, binds_self: false, body: None, jump: 0, depth: 0 }],
        }
    }
}

impl<T: Clone> ScopeTrailStorage<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// `parent`: the level reads continue at, 0 for none.
    pub fn open_level(&mut self, parent: i32) -> i32 {
        let p = &self.levels[parent as usize];
        let j = &self.levels[p.jump as usize];
        let even = p.depth - j.depth == j.depth - self.levels[j.jump as usize].depth;
        let (jump, depth) = (if even { j.jump } else { parent }, p.depth + 1);
        self.levels.push(Level { parent, handles: 1, binds_self: false, body: None, jump, depth });
        if self.dirty.len() < self.levels.len() {
            self.dirty.push(vec![]);
        }
        self.levels.len() as i32 - 1
    }

    fn id_for(&mut self, name: &str) -> usize {
        if let Some(id) = self.ids.get(name) {
            return *id as usize;
        }
        let name = SharedString::from(name);
        self.ids.insert(name.clone(), self.names.len() as u32);
        self.names.push(name);
        self.stacks.push(vec![]);
        self.names.len() - 1
    }

    /// Binds a name at a level. A level's second value for a name replaces its first, which is
    /// returned: dropping it may close other levels, so that must wait until this storage is free.
    #[must_use = "drop it only once the storage is no longer borrowed"]
    pub fn set(&mut self, name: &str, value: T, level: i32) -> Option<T> {
        let id = self.id_for(name);
        self.set_by_id(id, value, level)
    }
    fn set_by_id(&mut self, id: usize, value: T, level: i32) -> Option<T> {
        let stack = &mut self.stacks[id];
        // Nearly always the newest level. But a level that outlives the statement that opened it
        // is newer than the main program's, which can still set the same name afterwards.
        let mut at = stack.len();
        if stack.last().is_some_and(|e| e.level >= level) {
            at = stack.partition_point(|e| e.level < level);
            if stack[at].level == level {
                return Some(std::mem::replace(&mut stack[at].value, value));
            }
        }
        stack.insert(at, Entry { value, level });
        self.dirty[level as usize].push(id as u32);
        None
    }

    /// Takes one binding of `level` away and returns it; `None` when the level has no more.
    fn pop_binding(&mut self, level: i32) -> Option<T> {
        let id = self.dirty[level as usize].pop()?;
        // This level's own entry, which is not always the last: see `set_by_id`.
        let stack = &mut self.stacks[id as usize];
        let at = stack.iter().rposition(|e| e.level == level).expect("a dirty name has an entry");
        Some(stack.remove(at).value)
    }

    /// Marks a level gone. Dead levels at the end give their numbers back; a live one never
    /// changes its own, so a name's entries stay ascending.
    fn close_level(&mut self, level: i32) {
        let l = &mut self.levels[level as usize];
        (l.parent, l.jump) = (-1, 0);
        while self.levels.last().is_some_and(|l| l.parent == -1) {
            self.levels.pop();
        }
    }
    pub fn pop_level(&mut self, level: i32) {
        while self.pop_binding(level).is_some() {}
        self.close_level(level);
    }

    /// The innermost value on `level`'s chain of parents. Both the name's entries and the chain
    /// descend, so this is one merge walk, which takes a jump where that does not pass the entry.
    fn lookup_by_id(&self, id: usize, level: i32) -> Option<&T> {
        let mut entries = self.stacks[id].iter().rev().peekable();
        let mut ancestor = level;
        while ancestor > 0 {
            let e = entries.peek()?;
            match e.level.cmp(&ancestor) {
                std::cmp::Ordering::Greater => drop(entries.next()),
                std::cmp::Ordering::Equal => return Some(&entries.next()?.value),
                std::cmp::Ordering::Less => {
                    let l = &self.levels[ancestor as usize];
                    ancestor = if l.jump >= e.level { l.jump } else { l.parent };
                }
            }
        }
        None
    }
    pub fn lookup(&self, name: &str, level: i32) -> Option<&T> {
        self.lookup_by_id(*self.ids.get(name)? as usize, level)
    }

    pub fn items(&self, level: i32) -> Vec<(SharedString, T)> {
        self.visible(level, |_| true)
    }
    fn visible(&self, level: i32, want: impl Fn(&str) -> bool) -> Vec<(SharedString, T)> {
        let names = self.names.iter().enumerate().filter(|(_, n)| want(n));
        names.filter_map(|(id, n)| Some((n.clone(), self.lookup_by_id(id, level)?.clone()))).collect()
    }

    /// Makes what `src` sees visible, unchanged, from `dst`, for each name `keep` accepts.
    /// `merge(value, what dst sees)` makes the copy. A name both see alike is left alone.
    #[must_use = "drop it only once the storage is no longer borrowed"]
    pub fn copy_visible(
        &mut self,
        src: i32,
        dst: i32,
        keep: impl Fn(&str) -> bool,
        merge: impl Fn(&T, Option<&T>) -> T,
    ) -> Vec<T> {
        let chain = |from: i32| {
            std::iter::successors(Some(from), |l| Some(self.levels[*l as usize].parent)).take_while(|l| *l > 0)
        };
        // dst normally sits straight on the nearest level both chains share. Then only names bound
        // on a level that src's chain alone has, or on dst itself, can differ.
        let dst_chain: Vec<i32> = chain(dst).collect();
        let mut src_only: Vec<i32> = chain(src).take_while(|l| !dst_chain.contains(l)).collect();
        let common = chain(src).nth(src_only.len());
        let ids: Vec<u32> = if dst_chain.get(1).copied() == common && common.is_some() {
            src_only.push(dst);
            src_only.iter().flat_map(|l| self.dirty[*l as usize].iter().copied()).collect()
        } else {
            (0..self.stacks.len() as u32).collect()
        };
        let mut replaced = vec![];
        for id in ids {
            let id = id as usize;
            let Some(from) = self.lookup_by_id(id, src) else { continue };
            let to = self.lookup_by_id(id, dst);
            if to.is_some_and(|t| std::ptr::eq(t, from)) || !keep(&self.names[id]) {
                continue;
            }
            let value = merge(from, to);
            replaced.extend(self.set_by_id(id, value, dst));
        }
        replaced
    }

    #[doc(hidden)]
    pub fn debug_entry_count_for_testing(&self, name: &str) -> usize {
        self.ids.get(name).map_or(0, |id| self.stacks[*id as usize].len())
    }
    #[doc(hidden)]
    pub fn debug_level_slots_for_testing(&self) -> usize {
        self.levels.len()
    }
}

/// A handle on one level. Writes go to that level; reads walk outwards from it. It keeps the level,
/// and that keeps the ones it reads through.
pub struct TrailView<T: Clone> {
    storage: Rc<RefCell<ScopeTrailStorage<T>>>,
    level: i32,
}

impl<T: Clone> TrailView<T> {
    pub fn make_root() -> Self {
        let mut storage = ScopeTrailStorage::new();
        let level = storage.open_level(0);
        TrailView { storage: Rc::new(RefCell::new(storage)), level }
    }
    /// A new level. An isolated one sees nothing of this one.
    pub fn open_child(&self, isolate: bool) -> Self {
        let mut s = self.storage.borrow_mut();
        let level = if isolate {
            s.open_level(0)
        } else {
            s.levels[self.level as usize].handles += 1;
            s.open_level(self.level)
        };
        TrailView { storage: self.storage.clone(), level }
    }
    pub fn mark_binds_self(&self) {
        self.storage.borrow_mut().levels[self.level as usize].binds_self = true;
    }
    pub fn mark_body(&self, scope: Option<ScopeId>) {
        self.storage.borrow_mut().levels[self.level as usize].body = scope;
    }
    /// The level, on the way out from this one, of the call of the module whose body `scope` is.
    pub fn body_level(&self, scope: ScopeId) -> Option<Self> {
        let mut s = self.storage.borrow_mut();
        let mut level = self.level;
        while level > 0 && s.levels[level as usize].body != Some(scope) {
            level = s.levels[level as usize].parent;
        }
        if level <= 0 {
            return None;
        }
        s.levels[level as usize].handles += 1;
        Some(TrailView { storage: self.storage.clone(), level })
    }
    /// A new level beside this one: it sees what is around this one, and nothing of it.
    pub fn open_sibling(&self) -> Self {
        let mut s = self.storage.borrow_mut();
        let parent = s.levels[self.level as usize].parent;
        if parent > 0 {
            s.levels[parent as usize].handles += 1;
        }
        let level = s.open_level(parent);
        TrailView { storage: self.storage.clone(), level }
    }
    pub fn set(&self, name: &str, value: T) {
        let replaced = self.storage.borrow_mut().set(name, value, self.level);
        drop(replaced);
    }
    pub fn find(&self, name: &str) -> Option<T> {
        self.storage.borrow().lookup(name, self.level).cloned()
    }
    pub fn has(&self, name: &str) -> bool {
        self.storage.borrow().lookup(name, self.level).is_some()
    }
    pub fn items(&self) -> Vec<(SharedString, T)> {
        self.storage.borrow().items(self.level)
    }
    pub fn dollar_items(&self) -> Vec<(SharedString, T)> {
        self.storage.borrow().visible(self.level, |n| n.starts_with('$'))
    }
    /// See `ScopeTrailStorage::copy_visible`. Both views are of one storage.
    pub fn copy_visible_to(&self, dst: &Self, keep: impl Fn(&str) -> bool, merge: impl Fn(&T, Option<&T>) -> T) {
        let replaced = self.storage.borrow_mut().copy_visible(self.level, dst.level, keep, merge);
        drop(replaced);
    }
    pub fn inside_bound_method(&self) -> bool {
        let s = self.storage.borrow();
        let level = |l: i32| (l > 0).then(|| &s.levels[l as usize]);
        std::iter::successors(level(self.level), |l| level(l.parent)).any(|l| l.binds_self)
    }
}

impl<T: Clone> Clone for TrailView<T> {
    fn clone(&self) -> Self {
        self.storage.borrow_mut().levels[self.level as usize].handles += 1;
        TrailView { storage: self.storage.clone(), level: self.level }
    }
}
impl<T: Clone> Drop for TrailView<T> {
    fn drop(&mut self) {
        let mut s = self.storage.borrow_mut();
        let mut level = self.level;
        while level > 0 {
            let l = &mut s.levels[level as usize];
            l.handles -= 1;
            if l.handles > 0 {
                break;
            }
            let parent = l.parent;
            // One at a time, each dropped with the storage free: a closure among them may hold the
            // last handle on another level.
            while let Some(binding) = s.pop_binding(level) {
                drop(s);
                drop(binding);
                s = self.storage.borrow_mut();
            }
            s.close_level(level);
            level = parent;
        }
    }
}

/// A $-variable: its value, and whether the script itself assigned it (a seeded default is there
/// without that).
#[derive(Clone, Default)]
pub struct DynEntry {
    pub value: Value,
    pub explicit: bool,
}

/// The $-variables. The value and the "script assigned it" mark are written on their own, and
/// each write keeps the other as it is seen from here.
#[derive(Clone)]
pub struct DynView(pub TrailView<DynEntry>);

impl DynView {
    pub fn make_root() -> Self {
        DynView(TrailView::make_root())
    }
    pub fn open_child(&self) -> Self {
        DynView(self.0.open_child(false))
    }
    pub fn find(&self, name: &str) -> Option<Value> {
        self.0.find(name).map(|e| e.value)
    }
    pub fn set(&self, name: &str, value: Value) {
        let explicit = self.is_explicit(name);
        self.0.set(name, DynEntry { value, explicit });
    }
    pub fn is_explicit(&self, name: &str) -> bool {
        self.0.find(name).is_some_and(|e| e.explicit)
    }
    pub fn set_explicit(&self, name: &str, explicit: bool) {
        let value = self.find(name).unwrap_or_default();
        self.0.set(name, DynEntry { value, explicit });
    }
    /// An assignment by the script.
    pub fn assign(&self, name: &str, value: Value) {
        self.0.set(name, DynEntry { value, explicit: true });
    }
    pub fn items(&self) -> Vec<(SharedString, Value)> {
        self.0.items().into_iter().map(|(n, e)| (n, e.value)).collect()
    }
    /// The names the script has assigned.
    pub fn explicit_names(&self) -> Vec<SharedString> {
        self.0.items().into_iter().filter(|(_, e)| e.explicit).map(|(n, _)| n).collect()
    }
}
