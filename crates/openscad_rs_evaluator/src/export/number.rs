//! Numbers as text.

/// As C's `%g`: so many significant digits, no trailing zeros, an exponent below 1e-4 and where the
/// digits do not reach the decimal point. Keeps the sign of -0.
pub fn general(v: f64, digits: usize) -> String {
    if !v.is_finite() {
        return v.to_string().to_lowercase();
    }
    lay_out(&format!("{v:.*e}", digits - 1), digits)
}
/// Rust's `1.25e-3`, rounded already, as `%g` with so many digits writes it.
fn lay_out(text: &str, digits: usize) -> String {
    let (mantissa, exponent) = text.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    let mantissa = if mantissa.contains('.') { mantissa.trim_end_matches('0').trim_end_matches('.') } else { mantissa };
    if exponent < -4 || exponent >= digits as i32 {
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exponent.abs());
    }
    let mut out = String::with_capacity(mantissa.len() + 5);
    let unsigned = mantissa.strip_prefix('-').unwrap_or(mantissa);
    if unsigned.len() < mantissa.len() {
        out.push('-');
    }
    let figures = unsigned.bytes().filter(|&c| c != b'.').map(char::from);
    if exponent < 0 {
        out.push_str(&"0.000"[..(1 - exponent) as usize]);
        out.extend(figures);
        return out;
    }
    let whole = exponent as usize + 1;
    for (i, c) in figures.chain(std::iter::repeat('0')).take(whole.max(unsigned.len().saturating_sub(1))).enumerate() {
        if i == whole {
            out.push('.');
        }
        out.push(c);
    }
    out
}
pub fn g6(v: impl Into<f64>) -> String {
    general(v.into(), 6)
}
/// With spaces between them.
pub fn g6s(v: &[f32]) -> String {
    v.iter().map(|&x| g6(x)).collect::<Vec<_>>().join(" ")
}

/// Six digits, or as many more as it takes to read back the same number. What is not finite is 0.
pub fn exact(v: f64) -> String {
    let rounded = |digits: usize| format!("{v:.*e}", digits - 1);
    exact_text(v.is_finite() && v != 0.0, 17, format!("{v:e}"), rounded, |s| s.parse() == Ok(v))
}
pub fn exact_f32(v: f32) -> String {
    let rounded = |digits: usize| format!("{v:.*e}", digits - 1);
    exact_text(v.is_finite() && v != 0.0, 9, format!("{v:e}"), rounded, |s| s.parse() == Ok(v))
}
/// `shortest` has the fewest digits that will do. Near the `most` there are, `%g` can round to others:
/// a tie goes to the even digit, and just above a power of two the nearest may not read back.
fn exact_text(
    any: bool,
    most: usize,
    shortest: String,
    rounded: impl Fn(usize) -> String,
    reads_back: impl Fn(&str) -> bool,
) -> String {
    if !any {
        return "0".into();
    }
    let digits = shortest.bytes().take_while(|&c| c != b'e').filter(u8::is_ascii_digit).count();
    if (6..most - 2).contains(&digits) {
        return lay_out(&shortest, digits);
    }
    let digits = (digits.max(6)..most).find(|&d| reads_back(&rounded(d))).unwrap_or(most);
    lay_out(&rounded(digits), digits)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn as_printf() {
        for (v, text) in [
            (0.0, "0"), (-0.0, "-0"), (100000.0, "100000"), (1e6, "1e+06"), (999999.5, "1e+06"), (0.0001, "0.0001"),
            (0.00001234567, "1.23457e-05"), (-7.0710678, "-7.07107"), (1e100, "1e+100"), (12.5, "12.5"),
            (f64::INFINITY, "inf"), (f64::NEG_INFINITY, "-inf"), (f64::NAN, "nan"),
        ] {
            assert_eq!(g6(v), text);
        }
        assert_eq!([general(5.0, 1), general(26.0, 1)], ["5", "3e+01"]);
        assert_eq!(exact(1234.5678), "1234.5678");
        assert_eq!(exact(-0.0), "0");
        assert_eq!(exact(1e-7 / 3.0), "3.3333333333333334e-08");
        // 2^-44: of 16 digits, those nearest to it read back as another number.
        assert_eq!(exact(2f64.powi(-44)), "5.6843418860808015e-14");
        assert_eq!(exact(-0.00123456789), "-0.00123456789");
        assert_eq!(exact(-120.0), "-120");
        assert_eq!(exact(5e-324), "4.94066e-324");
        // Ties, to the even digit: 2^-25 of 17 digits, 2^-12 of 8.
        assert_eq!(exact(2f64.powi(-25)), "2.9802322387695312e-08");
        assert_eq!(exact_f32(2f32.powi(-12)), "0.00024414062");
        assert_eq!(exact_f32(0.1), "0.1");
        assert_eq!(exact_f32(16777216.0), "16777216");
    }
}
