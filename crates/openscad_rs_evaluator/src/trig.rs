//! Trigonometry in degrees, exact where the exact result is a number.

const RAD_PER_DEG: f64 = 0.017453292519943295769;
const DEG_PER_RAD: f64 = 57.2957795130823208767;
const SQRT_HALF: f64 = 0.70710678118654752440;
const SQRT_THREE_QUARTERS: f64 = 0.86602540378443859659;

/// So large that the turns cannot be told from the rest.
fn is_meaningless(x: f64) -> bool {
    !x.is_finite() || x.abs() >= 360.0 * 4503599627370496.0
}
fn wrap(x: f64, period: f64) -> f64 {
    if x >= 0.0 && x < period { x } else { x - period * (x / period).floor() }
}
fn sin_first_quadrant(x: f64) -> f64 {
    if x == 30.0 {
        0.5
    } else if x < 45.0 {
        (x * RAD_PER_DEG).sin()
    } else if x == 45.0 {
        SQRT_HALF
    } else if x == 60.0 {
        SQRT_THREE_QUARTERS
    } else {
        ((90.0 - x) * RAD_PER_DEG).cos()
    }
}
fn cos_first_quadrant(x: f64) -> f64 {
    if x == 60.0 {
        0.5
    } else if x > 45.0 {
        ((90.0 - x) * RAD_PER_DEG).sin()
    } else if x == 45.0 {
        SQRT_HALF
    } else if x == 30.0 {
        SQRT_THREE_QUARTERS
    } else {
        (x * RAD_PER_DEG).cos()
    }
}
pub fn sin_deg(x: f64) -> f64 {
    if is_meaningless(x) {
        return f64::NAN;
    }
    let mut x = wrap(x, 360.0);
    let negate = x >= 180.0;
    if negate {
        x -= 180.0;
    }
    let r = sin_first_quadrant(if x > 90.0 { 180.0 - x } else { x });
    if negate { -r } else { r }
}
pub fn cos_deg(x: f64) -> f64 {
    if is_meaningless(x) {
        return f64::NAN;
    }
    let mut x = wrap(x, 360.0);
    let mut negate = x >= 180.0;
    if negate {
        x -= 180.0;
    }
    if x > 90.0 {
        x = 180.0 - x;
        negate = !negate;
    }
    let r = cos_first_quadrant(x);
    if negate { -r } else { r }
}
pub fn tan_deg(x: f64) -> f64 {
    if is_meaningless(x) {
        return f64::NAN;
    }
    let odd_half_turns = (x / 180.0).floor() % 2.0 != 0.0;
    let mut x = wrap(x, 180.0);
    let negate = x > 90.0;
    if negate {
        x = 180.0 - x;
    }
    let sign = if odd_half_turns { -1.0 } else { 1.0 };
    let r = if x == 0.0 {
        0.0 * sign
    } else if x == 30.0 {
        0.57735026918962573106
    } else if x == 45.0 {
        1.0
    } else if x == 60.0 {
        1.73205080756887719318
    } else if x == 90.0 {
        f64::INFINITY * sign
    } else {
        (x * RAD_PER_DEG).tan()
    };
    if negate { -r } else { r }
}
/// The whole number of degrees, if that is what `v` is the function of.
fn snap(degrees: f64, v: f64, forward: fn(f64) -> f64) -> f64 {
    let whole = degrees.round();
    if forward(whole) == v { whole } else { degrees }
}
pub fn asin_deg(v: f64) -> f64 {
    snap(DEG_PER_RAD * v.asin(), v, sin_deg)
}
pub fn acos_deg(v: f64) -> f64 {
    snap(DEG_PER_RAD * v.acos(), v, cos_deg)
}
pub fn atan_deg(v: f64) -> f64 {
    snap(DEG_PER_RAD * v.atan(), v, tan_deg)
}
pub fn atan2_deg(y: f64, x: f64) -> f64 {
    let d = DEG_PER_RAD * y.atan2(x);
    let whole = d.round();
    if (d - whole).abs() < 3e-14 { whole } else { d }
}
