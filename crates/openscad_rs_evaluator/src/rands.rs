//! rands(): the same numbers for the same seed as OpenSCAD.

use crate::eval_error::loc_suffix;
use crate::evaluator::Evaluator;
use crate::value::{format_number, Value};
use openscad_rs_parser::Position;
use std::hash::{BuildHasher, RandomState};
use std::sync::Mutex;

/// The Mersenne Twister MT19937.
struct Mt19937 {
    state: [u32; Self::N],
    at: usize,
}
impl Mt19937 {
    const N: usize = 624;

    const fn new() -> Self {
        Mt19937 { state: [0; Self::N], at: usize::MAX }
    }
    fn seed(&mut self, seed: u32) {
        self.state[0] = seed;
        for i in 1..Self::N {
            let p = self.state[i - 1];
            self.state[i] = 1_812_433_253u32.wrapping_mul(p ^ (p >> 30)).wrapping_add(i as u32);
        }
        self.at = Self::N;
    }
    fn next(&mut self) -> u32 {
        if self.at >= Self::N {
            for i in 0..Self::N {
                let y = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % Self::N] & 0x7fff_ffff);
                let odd = if y & 1 != 0 { 0x9908_b0df } else { 0 };
                self.state[i] = self.state[(i + 397) % Self::N] ^ (y >> 1) ^ odd;
            }
            self.at = 0;
        }
        let mut y = self.state[self.at];
        self.at += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }
    /// From 0 to 1, made of two numbers, the low one first.
    fn fraction(&mut self) -> f64 {
        const TWO_32: f64 = 4_294_967_296.0;
        let low = f64::from(self.next());
        (low + f64::from(self.next()) * TWO_32) / (TWO_32 * TWO_32)
    }
}
static GENERATOR: Mutex<Mt19937> = Mutex::new(Mt19937::new());

/// Turns a seed into a whole number, all of its bits counting.
fn seed_hash(x: f64) -> i64 {
    const P: u64 = (1 << 31) - 1;
    if x.is_nan() {
        return 0;
    }
    if x.is_infinite() {
        return if x > 0.0 { 314159 } else { -314159 };
    }
    if x == 0.0 {
        return 0;
    }
    // |x| = mantissa * 2^exponent, with a mantissa of 53 bits.
    let bits = x.abs().to_bits();
    let (mut mantissa, mut exponent) = (bits & ((1 << 52) - 1), (bits >> 52) as i32);
    if exponent == 0 {
        let up = mantissa.leading_zeros() as i32 - 11;
        mantissa <<= up;
        exponent = 1 - up;
    } else {
        mantissa |= 1 << 52;
    }
    let h = ((mantissa % P) << (exponent - 1075).rem_euclid(31)) % P;
    if x < 0.0 { -(h as i64) } else { h as i64 }
}

pub(crate) fn rands(
    ev: &mut Evaluator,
    mut min: f64,
    mut max: f64,
    count: f64,
    seed: &Value,
    pos: Option<&Position>,
) -> Value {
    for (bound, which, instead) in [(&mut min, "min", -f64::MAX / 2.0), (&mut max, "max", f64::MAX / 2.0)] {
        if !bound.is_finite() {
            ev.warn(&format!("rands() range {which} cannot be infinite"), pos);
            ev.warn(&format!("resetting to {instead:.6}"), None);
            *bound = instead;
        }
    }
    if max < min {
        std::mem::swap(&mut min, &mut max);
    }
    let mut count = count.abs().trunc();
    if !count.is_finite() {
        ev.warn("rands() cannot create an infinite number of results", pos);
        ev.warn("resetting number of results to 1", None);
        count = 1.0;
    }
    let mut out: Vec<Value> = vec![];
    if out.try_reserve_exact(count as usize).is_err() {
        let n = format_number(count);
        ev.emit_warning(format!("ERROR: rands() cannot create {n} results{}", loc_suffix(pos)));
        return Value::Undef;
    }
    let mut g = GENERATOR.lock().unwrap_or_else(|e| e.into_inner());
    if let Value::Num(s) = seed {
        g.seed(seed_hash(*s) as u32);
    } else if g.at == usize::MAX {
        g.seed(RandomState::new().hash_one(0) as u32);
    }
    out.extend((0..count as usize).map(|_| Value::Num(if min == max { min } else { (max - min) * g.fraction() + min })));
    Value::list(out)
}
