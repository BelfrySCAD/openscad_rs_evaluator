//! linear_solve(A, b): the exact, least-squares or minimum-norm solution.

use crate::evaluator::Evaluator;
use crate::value::Value;
use openscad_rs_parser::Position;

/// The numbers of a list of nothing but numbers.
pub(crate) fn numbers(v: &Value) -> Option<Vec<f64>> {
    v.as_list()?.iter().map(Value::as_num).collect()
}
/// Row after row, with the number of columns.
fn matrix(v: &Value) -> Option<(Vec<f64>, usize)> {
    let mut flat = vec![];
    let mut cols = None;
    for row in v.as_list()?.iter() {
        let row = numbers(row).filter(|r| !r.is_empty())?;
        if *cols.get_or_insert(row.len()) != row.len() {
            return None;
        }
        flat.extend(row);
    }
    Some((flat, cols?))
}

/// The QR decomposition of the m by n matrix `a`, in place. `None` if a column depends on others.
fn householder_qr(a: &mut [f64], m: usize, n: usize, tol: f64) -> Option<Vec<f64>> {
    let mut taus = vec![0.0; n];
    for j in 0..n {
        let norm = (j..m).fold(0.0, |s, r| s + a[r * n + j] * a[r * n + j]).sqrt();
        if norm <= tol {
            return None;
        }
        let x0 = a[j * n + j];
        let alpha = if x0 >= 0.0 { -norm } else { norm };
        let v0 = x0 - alpha;
        let mut vv = 1.0;
        for r in j + 1..m {
            a[r * n + j] /= v0;
            vv += a[r * n + j] * a[r * n + j];
        }
        taus[j] = 2.0 / vv;
        a[j * n + j] = alpha;
        for c in j + 1..n {
            let dot = (j + 1..m).fold(a[j * n + c], |d, r| d + a[r * n + j] * a[r * n + c]);
            let f = taus[j] * dot;
            a[j * n + c] -= f;
            for r in j + 1..m {
                a[r * n + c] -= f * a[r * n + j];
            }
        }
    }
    Some(taus)
}
/// Applies one reflection of the decomposition to the k columns of `b`.
fn reflect(a: &[f64], (m, n): (usize, usize), j: usize, tau: f64, b: &mut [f64], k: usize) {
    for c in 0..k {
        let dot = (j + 1..m).fold(b[j * k + c], |d, r| d + a[r * n + j] * b[r * k + c]);
        let f = tau * dot;
        b[j * k + c] -= f;
        for r in j + 1..m {
            b[r * k + c] -= f * a[r * n + j];
        }
    }
}
/// Solves the upper triangle of `a` for the k columns of `b`, in place.
fn back_substitute(a: &[f64], n: usize, b: &mut [f64], k: usize) {
    for row in (0..n).rev() {
        for c in 0..k {
            let acc = (row + 1..n).fold(b[row * k + c], |acc, j| acc - a[row * n + j] * b[j * k + c]);
            b[row * k + c] = acc / a[row * n + row];
        }
    }
}

/// The answer to `a x = b`, `None` when there is no single one. With no `b` it only says whether.
fn solve_not_square(mut a: Vec<f64>, m: usize, n: usize, rhs: Option<(Vec<f64>, usize)>, tol: f64) -> Option<Vec<f64>> {
    if m > n {
        let taus = householder_qr(&mut a, m, n, tol)?;
        let Some((mut b, k)) = rhs else { return Some(vec![]) };
        (0..n).for_each(|j| reflect(&a, (m, n), j, taus[j], &mut b, k));
        back_substitute(&a, n, &mut b, k);
        b.truncate(n * k);
        return Some(b);
    }
    let mut at = vec![0.0; n * m];
    for r in 0..m {
        for c in 0..n {
            at[c * m + r] = a[r * n + c];
        }
    }
    let taus = householder_qr(&mut at, n, m, tol)?;
    let Some((mut b, k)) = rhs else { return Some(vec![]) };
    for row in 0..m {
        for c in 0..k {
            let acc = (0..row).fold(b[row * k + c], |acc, j| acc - at[j * m + row] * b[j * k + c]);
            b[row * k + c] = acc / at[row * m + row];
        }
    }
    b.resize(n * k, 0.0);
    (0..m).rev().for_each(|j| reflect(&at, (n, m), j, taus[j], &mut b, k));
    Some(b)
}
/// The answer and the determinant, by elimination.
fn solve_square(mut a: Vec<f64>, n: usize, rhs: Option<(Vec<f64>, usize)>, tol: f64) -> Option<(Vec<f64>, f64)> {
    let (mut b, k) = rhs.unwrap_or_default();
    let mut det = 1.0;
    for col in 0..n {
        let mut pivot = col;
        for r in col + 1..n {
            if a[r * n + col].abs() > a[pivot * n + col].abs() {
                pivot = r;
            }
        }
        if a[pivot * n + col].abs() <= tol {
            return None;
        }
        if pivot != col {
            (0..n).for_each(|c| a.swap(col * n + c, pivot * n + c));
            (0..k).for_each(|c| b.swap(col * k + c, pivot * k + c));
            det = -det;
        }
        let p = a[col * n + col];
        det *= p;
        for r in col + 1..n {
            let f = a[r * n + col] / p;
            if f == 0.0 {
                continue;
            }
            a[r * n + col] = 0.0;
            (col + 1..n).for_each(|c| a[r * n + c] -= f * a[col * n + c]);
            (0..k).for_each(|c| b[r * k + c] -= f * b[col * k + c]);
        }
    }
    back_substitute(&a, n, &mut b, k);
    Some((b, det))
}

pub(crate) fn linear_solve(ev: &mut Evaluator, a: &Value, b: &Value, pos: Option<&Position>) -> Value {
    let mut fail = |text: &str| {
        ev.warn(text, pos);
        Value::Undef
    };
    let Some((a, n)) = matrix(a) else { return fail("linear_solve() requires a matrix of numbers") };
    let m = a.len() / n;
    if a.iter().any(|x| !x.is_finite()) {
        return fail("linear_solve() matrix contains a non-finite value");
    }
    let mut is_vector = false;
    let mut rhs = None;
    if !b.is_undef() {
        if let Some(v) = numbers(b).filter(|v| v.len() == m) {
            is_vector = true;
            rhs = Some((v, 1));
        } else {
            rhs = matrix(b).filter(|(v, k)| v.len() / k == m);
        }
        let Some((v, _)) = &rhs else {
            return fail(&format!(
                "linear_solve() right-hand side must be a vector of {m} numbers, or a matrix with that many rows"
            ));
        };
        if v.iter().any(|x| !x.is_finite()) {
            return fail("linear_solve() right-hand side contains a non-finite value");
        }
    }
    let columns = rhs.as_ref().map(|(_, k)| *k);
    let largest = a.iter().fold(1.0, |m: f64, x| m.max(x.abs()));
    let tol = f64::EPSILON * m.max(n) as f64 * largest;
    let answer = |x: Value, det: Value, singular: bool| {
        Value::object(vec![("x".into(), x), ("det".into(), det), ("singular".into(), singular.into())])
    };
    let shape = |x: Vec<f64>| match columns {
        None => Value::Undef,
        Some(_) if is_vector => Value::nums(x),
        Some(k) => Value::list(x.chunks(k).map(|r| Value::nums(r.iter().copied())).collect()),
    };
    // A matrix that is not square has no determinant.
    if m != n {
        return match solve_not_square(a, m, n, rhs, tol) {
            Some(x) => answer(shape(x), Value::Undef, false),
            None => answer(Value::Undef, Value::Undef, true),
        };
    }
    match solve_square(a, n, rhs, tol) {
        Some((x, det)) => answer(shape(x), det.into(), false),
        None => answer(Value::Undef, 0.0.into(), true),
    }
}
