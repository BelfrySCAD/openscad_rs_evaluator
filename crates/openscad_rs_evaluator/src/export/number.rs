//! Numbers as text.

/// As C's `%g`: so many significant digits, no trailing zeros, an exponent below 1e-4 and where the
/// digits do not reach the decimal point. Keeps the sign of -0.
pub fn general(v: f64, digits: usize) -> String {
    if !v.is_finite() {
        return v.to_string().to_lowercase();
    }
    let text = format!("{v:.*e}", digits - 1);
    let (mantissa, exponent) = text.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    let trim = |s: &str| match s.contains('.') {
        true => s.trim_end_matches('0').trim_end_matches('.').to_string(),
        false => s.to_string(),
    };
    if exponent < -4 || exponent >= digits as i32 {
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{}e{sign}{:02}", trim(mantissa), exponent.abs());
    }
    trim(&format!("{v:.*}", (digits as i32 - 1 - exponent) as usize))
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
    if !v.is_finite() || v == 0.0 {
        return "0".into();
    }
    (6..17).map(|d| general(v, d)).find(|s| s.parse() == Ok(v)).unwrap_or_else(|| general(v, 17))
}
pub fn exact_f32(v: f32) -> String {
    if !v.is_finite() || v == 0.0 {
        return "0".into();
    }
    (6..9).map(|d| general(v.into(), d)).find(|s| s.parse() == Ok(v)).unwrap_or_else(|| general(v.into(), 9))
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
        assert_eq!(exact(1234.5678), "1234.5678");
        assert_eq!(exact(-0.0), "0");
        assert_eq!(exact(1e-7 / 3.0), "3.3333333333333334e-08");
        assert_eq!(exact_f32(0.1), "0.1");
        assert_eq!(exact_f32(16777216.0), "16777216");
    }
}
