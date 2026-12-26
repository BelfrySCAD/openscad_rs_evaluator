//! The order in which libc++'s std::unordered_map<std::string, ...> goes over its keys. OpenSCAD
//! prints some warnings in that order.

fn word(s: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(s[at..at + 8].try_into().unwrap())
}
fn half_word(s: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(s[at..at + 4].try_into().unwrap())
}
fn shift_mix(v: u64) -> u64 {
    v ^ (v >> 47)
}
fn mix(u: u64, v: u64) -> u64 {
    const MUL: u64 = 0x9ddfea08eb382d69;
    let a = shift_mix((u ^ v).wrapping_mul(MUL));
    shift_mix((v ^ a).wrapping_mul(MUL)).wrapping_mul(MUL)
}
/// Of the 32 bytes at `at`.
fn weak_hash(s: &[u8], at: usize, a: u64, b: u64) -> (u64, u64) {
    let [w, x, y, z] = [0, 8, 16, 24].map(|i| word(s, at + i));
    let c = a.wrapping_add(w);
    let b = b.wrapping_add(c).wrapping_add(z).rotate_right(21);
    let a = c.wrapping_add(x).wrapping_add(y);
    (a.wrapping_add(z), b.wrapping_add(a.rotate_right(44)).wrapping_add(c))
}

const K0: u64 = 0xc3a5c85c97cb3127;
const K1: u64 = 0xb492b66fbe98f273;
const K2: u64 = 0x9ae16a3b2f90404f;
const K3: u64 = 0xc949d7c7509e6557;

/// CityHash64, with the 32-bit overflow libc++ has for 4 to 8 bytes.
fn city_hash(s: &[u8]) -> u64 {
    let (n, len) = (s.len(), s.len() as u64);
    match n {
        0 => K2,
        1..=3 => {
            let y = u32::from(s[0]) + (u32::from(s[n >> 1]) << 8);
            let z = n as u32 + (u32::from(s[n - 1]) << 2);
            shift_mix(u64::from(y).wrapping_mul(K2) ^ u64::from(z).wrapping_mul(K3)).wrapping_mul(K2)
        }
        4..=8 => mix(len + u64::from(half_word(s, 0) << 3), half_word(s, n - 4).into()),
        9..=16 => {
            let b = word(s, n - 8);
            mix(word(s, 0), b.wrapping_add(len).rotate_right(n as u32)) ^ b
        }
        17..=32 => {
            let a = word(s, 0).wrapping_mul(K1);
            let b = word(s, 8);
            let c = word(s, n - 8).wrapping_mul(K2);
            let d = word(s, n - 16).wrapping_mul(K0);
            mix(
                a.wrapping_sub(b).rotate_right(43).wrapping_add(c.rotate_right(30)).wrapping_add(d),
                a.wrapping_add((b ^ K3).rotate_right(20)).wrapping_sub(c).wrapping_add(len),
            )
        }
        33..=64 => hash_33_to_64(s),
        _ => hash_long(s),
    }
}
fn hash_33_to_64(s: &[u8]) -> u64 {
    let n = s.len();
    // The same steps over the first 32 bytes and over the last.
    let half = |a: u64, z: u64, x: u64, y: u64| {
        let (b, c) = (a.wrapping_add(z).rotate_right(52), a.rotate_right(37));
        let a = a.wrapping_add(x);
        let c = c.wrapping_add(a.rotate_right(7));
        let a = a.wrapping_add(y);
        (a.wrapping_add(z), b.wrapping_add(a.rotate_right(31)).wrapping_add(c))
    };
    let z = word(s, 24);
    let a = word(s, 0).wrapping_add((n as u64).wrapping_add(word(s, n - 16)).wrapping_mul(K0));
    let v = half(a, z, word(s, 8), word(s, 16));
    let a = word(s, 16).wrapping_add(word(s, n - 32));
    let w = half(a, z.wrapping_add(word(s, n - 8)), word(s, n - 24), word(s, n - 16));
    let ends = (v.0.wrapping_add(w.1).wrapping_mul(K2)).wrapping_add(w.0.wrapping_add(v.1).wrapping_mul(K0));
    shift_mix(shift_mix(ends).wrapping_mul(K0).wrapping_add(v.1)).wrapping_mul(K2)
}
fn hash_long(s: &[u8]) -> u64 {
    let (n, len) = (s.len(), s.len() as u64);
    let mut x = word(s, n - 40);
    let mut y = word(s, n - 16).wrapping_add(word(s, n - 56));
    let mut z = mix(word(s, n - 48).wrapping_add(len), word(s, n - 24));
    let mut v = weak_hash(s, n - 64, len, z);
    let mut w = weak_hash(s, n - 32, y.wrapping_add(K1), x);
    x = x.wrapping_mul(K1).wrapping_add(word(s, 0));
    for at in (0..(n - 1) / 64).map(|i| i * 64) {
        x = x.wrapping_add(y).wrapping_add(v.0).wrapping_add(word(s, at + 8));
        x = x.rotate_right(37).wrapping_mul(K1);
        y = y.wrapping_add(v.1).wrapping_add(word(s, at + 48)).rotate_right(42).wrapping_mul(K1);
        x ^= w.1;
        y = y.wrapping_add(v.0).wrapping_add(word(s, at + 40));
        z = z.wrapping_add(w.0).rotate_right(33).wrapping_mul(K1);
        v = weak_hash(s, at, v.1.wrapping_mul(K1), x.wrapping_add(w.0));
        w = weak_hash(s, at + 32, z.wrapping_add(w.1), y.wrapping_add(word(s, at + 16)));
        std::mem::swap(&mut z, &mut x);
    }
    let end = shift_mix(y).wrapping_mul(K1).wrapping_add(z);
    mix(mix(v.0, w.0).wrapping_add(end), mix(v.1, w.1).wrapping_add(x))
}

fn next_prime(mut n: usize) -> usize {
    let is_prime = |n: usize| n > 1 && (2..).take_while(|d| d * d <= n).all(|d| n % d != 0);
    while !is_prime(n) {
        n += 1;
    }
    n
}

/// All keys are in one linked list. A bucket knows the node before its first one.
struct Table {
    hashes: Vec<u64>,
    /// By key, one up: 0 stands for the head of the list, and as a next node for its end.
    next: Vec<usize>,
    buckets: Vec<Option<usize>>,
}
impl Table {
    fn bucket(&self, node: usize) -> usize {
        (self.hashes[node - 1] % self.buckets.len() as u64) as usize
    }
    fn insert(&mut self, hash: u64) {
        self.hashes.push(hash);
        self.next.push(0);
        let node = self.hashes.len();
        if node > self.buckets.len() {
            self.rehash(next_prime(2 * self.buckets.len() + 1));
        }
        let bucket = self.bucket(node);
        let before = self.buckets[bucket].unwrap_or(0);
        self.next[node] = self.next[before];
        self.next[before] = node;
        if self.buckets[bucket].is_none() {
            self.buckets[bucket] = Some(0);
            if self.next[node] != 0 {
                let moved = self.bucket(self.next[node]);
                self.buckets[moved] = Some(node);
            }
        }
    }
    /// Runs before the new node is in the list.
    fn rehash(&mut self, size: usize) {
        self.buckets = vec![None; size];
        let (mut last, mut last_bucket) = (0, None);
        while self.next[last] != 0 {
            let node = self.next[last];
            let bucket = self.bucket(node);
            match self.buckets[bucket] {
                Some(before) if last_bucket != Some(bucket) => {
                    self.next[last] = self.next[node];
                    self.next[node] = self.next[before];
                    self.next[before] = node;
                    continue;
                }
                None => self.buckets[bucket] = Some(last),
                _ => {}
            }
            (last, last_bucket) = (node, Some(bucket));
        }
    }
}

/// The places of `keys` (all different, as they were inserted) in the order the map has them.
pub fn hash_order<'a>(keys: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
    let mut table = Table { hashes: vec![], next: vec![0], buckets: vec![] };
    keys.into_iter().for_each(|k| table.insert(city_hash(k.as_bytes())));
    let nodes = std::iter::successors(Some(table.next[0]), |n| Some(table.next[*n]));
    nodes.take_while(|n| *n != 0).map(|n| n - 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_order_are_those_of_libcxx() {
        let hashes = [
            ("", 11160318154034397263),
            ("A", 3397809020744382953),
            ("AB", 17045474574868748493),
            ("XYZ", 5551872270235159894),
            ("3DFACE_XY", 16938190901275613936),
            ("ACAD_TABLE_ENTIT", 4796069467137451825),
            ("TEXT", 15156029577730200362),
            ("SPLINE", 17746242109742825674),
            ("ACAD_PROXY_ENTITY", 10188162204844748218),
            ("A_VERY_LONG_ENTITY_NAME_WITH_MORE_THAN_32_CHARS", 9498332508565438956),
            ("AN_EVEN_LONGER_ENTITY_NAME_WITH_MORE_THAN_SIXTY_FOUR_CHARACTERS_IN_IT_OK", 3723989646969098495),
        ];
        for (s, hash) in hashes {
            assert_eq!(city_hash(s.as_bytes()), hash, "{s}");
        }
        let keys = "SPLINE TEXT MTEXT HATCH 3DFACE SOLID POINT VIEWPORT LEADER REGION TRACE ATTRIB";
        let keys: Vec<_> = keys.split(' ').collect();
        let order = hash_order(keys.iter().copied()).into_iter().map(|i| keys[i]).collect::<Vec<_>>().join(" ");
        assert_eq!(order, "ATTRIB REGION VIEWPORT LEADER POINT SPLINE MTEXT HATCH SOLID TRACE 3DFACE TEXT");
    }
}
