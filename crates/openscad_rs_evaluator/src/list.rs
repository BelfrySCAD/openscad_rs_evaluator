//! A list's elements: a run of a buffer that other lists may share.
//!
//! Lists that are prefixes or suffixes of one another share one buffer, which makes repeated
//! appending and prepending cheap: `acc` and `concat(acc, [x])` are the same buffer, the second
//! one element longer. A buffer never reallocates, and an element, once written, never changes.
//! `lo` and `used` bound the slots any view reaches; only a list starting exactly at `lo` may
//! grow downwards, only one ending exactly at `used` upwards, each claiming its new slots by
//! moving that bound. So two lists can never write the same slot (the loser copies).

use crate::value::Value;
use std::cell::Cell;
use std::mem::ManuallyDrop;
use std::rc::Rc;

struct ListBuffer {
    slots: *mut Value,
    capacity: usize,
    lo: Cell<usize>,
    used: Cell<usize>,
    /// This buffer came from appending (prepending). A list extended at one end once is likely
    /// to be again, so its copies get half again their size of room at that end.
    from_append: Cell<bool>,
    from_prepend: Cell<bool>,
}

#[derive(Clone)]
pub struct List {
    buf: Rc<ListBuffer>,
    start: u32,
    len: u32,
}

impl List {
    /// A list of `items`, adopted without copying.
    pub fn new(items: Vec<Value>) -> List {
        Self::adopt(items, 0)
    }

    /// `v`'s elements are the slots from `front` on; the ones before it are not initialised yet.
    fn adopt(v: Vec<Value>, front: usize) -> List {
        let mut v = ManuallyDrop::new(v);
        let len = v.len();
        assert!(front + len <= u32::MAX as usize, "a list of more than 4294967295 elements");
        let buf = ListBuffer {
            slots: v.as_mut_ptr(),
            capacity: v.capacity(),
            lo: Cell::new(front),
            used: Cell::new(front + len),
            from_append: Cell::new(false),
            from_prepend: Cell::new(false),
        };
        List { buf: Rc::new(buf), start: front as u32, len: len as u32 }
    }

    pub fn as_slice(&self) -> &[Value] {
        // SAFETY: every slot in lo..used is initialised, this view lies inside that, and nothing
        // writes a slot after it has come inside those bounds (until the last view is gone).
        unsafe { std::slice::from_raw_parts(self.buf.slots.add(self.start as usize), self.len as usize) }
    }

    /// Whether the two are one and the same run of one buffer.
    pub fn same(&self, o: &List) -> bool {
        Rc::ptr_eq(&self.buf, &o.buf) && self.start == o.start && self.len == o.len
    }

    /// This list followed by `extra`, in place where the buffer allows it.
    pub fn append(&self, extra: Vec<Value>) -> List {
        if extra.is_empty() {
            return self.clone();
        }
        let (buf, n, k) = (&self.buf, self.len as usize, extra.len());
        let end = self.start as usize + n;
        let room = buf.capacity.min(u32::MAX as usize) - end;
        if end == buf.used.get() && room >= k {
            for (i, x) in extra.into_iter().enumerate() {
                // SAFETY: slots end.. are inside the allocation and past every view.
                unsafe { buf.slots.add(end + i).write(x) };
            }
            buf.used.set(end + k);
            return List { buf: buf.clone(), start: self.start, len: (n + k) as u32 };
        }
        let total = n + k;
        let mut out = Vec::with_capacity(if buf.from_append.get() { total + total / 2 + 1 } else { total });
        out.extend_from_slice(self);
        out.extend(extra);
        let list = List::new(out);
        list.buf.from_append.set(true);
        list
    }

    /// `extra` followed by this list: `append`'s mirror image.
    pub fn prepend(&self, extra: Vec<Value>) -> List {
        if extra.is_empty() {
            return self.clone();
        }
        let (buf, n, k) = (&self.buf, self.len as usize, extra.len());
        let start = self.start as usize;
        if start == buf.lo.get() && start >= k {
            for (i, x) in extra.into_iter().enumerate() {
                // SAFETY: slots ..start are inside the allocation and before every view.
                unsafe { buf.slots.add(start - k + i).write(x) };
            }
            buf.lo.set(start - k);
            return List { buf: buf.clone(), start: (start - k) as u32, len: (n + k) as u32 };
        }
        let total = n + k;
        let room = if buf.from_prepend.get() { total / 2 + 1 } else { 0 };
        let mut out = ManuallyDrop::new(Vec::<Value>::with_capacity(room + total));
        let slots = out.as_mut_ptr();
        for (i, x) in extra.into_iter().chain(self.iter().cloned()).enumerate() {
            // SAFETY: inside the capacity just reserved.
            unsafe { slots.add(room + i).write(x) };
        }
        let buf = ListBuffer {
            slots,
            capacity: out.capacity(),
            lo: Cell::new(room),
            used: Cell::new(room + total),
            from_append: Cell::new(false),
            from_prepend: Cell::new(true),
        };
        assert!(room + total <= u32::MAX as usize, "a list of more than 4294967295 elements");
        List { buf: Rc::new(buf), start: room as u32, len: total as u32 }
    }
}

impl std::ops::Deref for List {
    type Target = [Value];
    fn deref(&self) -> &[Value] {
        self.as_slice()
    }
}
impl Default for List {
    fn default() -> Self {
        List::new(Vec::new())
    }
}
impl FromIterator<Value> for List {
    fn from_iter<I: IntoIterator<Item = Value>>(it: I) -> Self {
        List::new(it.into_iter().collect())
    }
}

impl Drop for ListBuffer {
    fn drop(&mut self) {
        // SAFETY: lo..used are the initialised slots, the allocation came from a Vec with this
        // capacity, and the last view is gone.
        unsafe {
            let items = std::slice::from_raw_parts_mut(self.slots.add(self.lo.get()), self.used.get() - self.lo.get());
            free_nested(&mut *items);
            std::ptr::drop_in_place(items);
            drop(Vec::from_raw_parts(self.slots, 0, self.capacity));
        }
    }
}

/// Freeing a list frees its elements, and a list among them frees its own: natively recursive, so
/// a list a script nested a million levels deep overflowed the stack when it died. Up to this many
/// levels free that way; a list or object met deeper is set aside, and the outermost free empties
/// that pile one at a time.
const FREE_IN_PLACE: u32 = 64;

thread_local! {
    static FREE_DEPTH: Cell<u32> = const { Cell::new(0) };
    static SET_ASIDE: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Frees the lists and objects among `items`, leaving undef in their places.
pub(crate) fn free_nested<'a>(items: impl IntoIterator<Item = &'a mut Value>) {
    let mut nested = items.into_iter().filter(|v| matches!(v, Value::List(_) | Value::Object(_))).peekable();
    if nested.peek().is_none() {
        return;
    }
    let depth = FREE_DEPTH.get() + 1;
    FREE_DEPTH.set(depth);
    for v in nested {
        let v = std::mem::take(v);
        if depth > FREE_IN_PLACE {
            SET_ASIDE.with_borrow_mut(|pile| pile.push(v));
        }
    }
    if depth == 1 {
        // Each value dies still inside this level, so what it sets aside lands back here.
        while let Some(dying) = SET_ASIDE.with_borrow_mut(Vec::pop) {
            drop(dying);
        }
    }
    FREE_DEPTH.set(depth - 1);
}

/// Builds a list literal or comprehension result from its contributions. When the first one is
/// `each <a list>`, the result starts as that list and the rest is appended to it, so
/// `f(i, [each acc, x])` extends acc in place just as `concat(acc, [x])` does. Failing that, when
/// the last one is, everything before it is prepended.
#[derive(Default, Clone)]
pub struct ListBuilder {
    seed: Option<List>,
    rest: Vec<Value>,
    tail: Option<List>,
}

impl ListBuilder {
    pub fn push(&mut self, v: Value) {
        self.flush_tail();
        self.rest.push(v);
    }
    pub fn append_each(&mut self, v: &Value) {
        if let Value::List(l) = v {
            if self.seed.is_none() && self.rest.is_empty() {
                self.seed = Some(l.clone());
                return;
            }
            if !l.is_empty() {
                self.flush_tail();
                self.tail = Some(l.clone());
                return;
            }
        }
        self.flush_tail();
        crate::value::append_each_into(&mut self.rest, v);
    }
    /// The tail stops being the last contribution: copy it into the rest.
    fn flush_tail(&mut self) {
        if let Some(t) = self.tail.take() {
            self.rest.extend_from_slice(&t);
        }
    }
    pub fn finish(&mut self) -> List {
        if let Some(seed) = self.seed.take() {
            self.flush_tail();
            return seed.append(std::mem::take(&mut self.rest));
        }
        let rest = std::mem::take(&mut self.rest);
        match self.tail.take() {
            Some(tail) => tail.prepend(rest),
            None => List::new(rest),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_of_one_buffer_are_the_same_only_if_they_are_the_same_run() {
        let one = |x: f64| vec![Value::Num(x)];
        let l = List::new(one(1.0));
        assert!(l.same(&l.clone()) && !l.same(&List::new(one(1.0))));
        let longer = l.append(one(2.0)); // a copy, with room
        assert!(!longer.same(&longer.append(one(3.0))));
        let longer = l.prepend(one(0.0));
        assert!(!longer.same(&longer.prepend(one(-1.0)).prepend(one(-2.0))));
        let room = l.prepend(one(0.0)).prepend(one(-1.0));
        let more = room.prepend(one(-2.0));
        assert!(Rc::ptr_eq(&room.buf, &more.buf) && !room.same(&more));
    }
}
