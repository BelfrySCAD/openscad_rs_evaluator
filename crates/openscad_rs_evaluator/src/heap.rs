//! A priority queue that gives things of equal rank in the same order as the C++ library of clang
//! does, so that a shape full of symmetry comes out the same, triangle for triangle.

pub struct Heap<T> {
    items: Vec<T>,
    /// Whether the first is to come out after the second.
    after: fn(&T, &T) -> bool,
}

impl<T> Heap<T> {
    pub fn new(after: fn(&T, &T) -> bool) -> Self {
        Heap { items: vec![], after }
    }
    pub fn push(&mut self, item: T) {
        self.items.push(item);
        self.rise(self.items.len() - 1);
    }
    pub fn pop(&mut self) -> Option<T> {
        let last = self.items.len().checked_sub(1)?;
        // The hole that the first leaves goes all the way down, and the last item goes up from there.
        let mut hole = 0;
        while 2 * hole + 1 <= last {
            let left = 2 * hole + 1;
            let right_first = left < last && (self.after)(&self.items[left], &self.items[left + 1]);
            let child = left + usize::from(right_first);
            self.items.swap(hole, child);
            hole = child;
        }
        self.items.swap(hole, last);
        let first = self.items.pop();
        if hole < last {
            self.rise(hole);
        }
        first
    }
    fn rise(&mut self, mut at: usize) {
        while at > 0 && (self.after)(&self.items[(at - 1) / 2], &self.items[at]) {
            self.items.swap(at, (at - 1) / 2);
            at = (at - 1) / 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Heap;

    /// The order that std::priority_queue of libc++ gives.
    #[test]
    fn breaks_ties_like_libcxx() {
        let mut heap = Heap::<(i32, i32)>::new(|a, b| a.0 > b.0);
        (0..30).for_each(|i| heap.push((i * i % 7, i)));
        let out: Vec<i32> = std::iter::from_fn(|| heap.pop()).map(|(_, i)| i).collect();
        let want = [
            0, 7, 21, 14, 28, 1, 15, 27, 8, 20, 22, 29, 6, 13, 3, 17, 18, 4, 10, 25, 11, 24, 12, 23, 5, 16, 2, 9, 19, 26,
        ];
        assert_eq!(out, want);
    }
}
