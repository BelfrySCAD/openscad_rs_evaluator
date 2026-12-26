//! `Data` as bytes. Each value is one tag byte and then its content; wasm/api.js has the other
//! half. Numbers are little-endian, and a count is 32 bits.

use openscad_rs_evaluator::host::{Data, Key};

pub fn encode(d: &Data) -> Vec<u8> {
    let mut out = vec![];
    put(&mut out, d);
    out
}
fn count(out: &mut Vec<u8>, n: usize) {
    out.extend((n as u32).to_le_bytes());
}
fn string(out: &mut Vec<u8>, s: &str) {
    count(out, s.len());
    out.extend(s.as_bytes());
}
fn all(out: &mut Vec<u8>, tag: u8, items: &[Data]) {
    out.push(tag);
    count(out, items.len());
    items.iter().for_each(|v| put(out, v));
}
fn pairs(out: &mut Vec<u8>, tag: u8, items: &[(Key, Data)]) {
    out.push(tag);
    count(out, items.len());
    for (k, v) in items {
        string(out, k);
        put(out, v);
    }
}
fn number(out: &mut Vec<u8>, n: f64) {
    out.push(3);
    out.extend(n.to_le_bytes());
}
fn put(out: &mut Vec<u8>, d: &Data) {
    match d {
        Data::Null => out.push(0),
        Data::Bool(b) => out.push(1 + *b as u8),
        Data::Int(i) => number(out, *i as f64),
        Data::Num(n) => number(out, *n),
        Data::Elided(n) => number(out, *n as f64),
        Data::Str(s) => {
            out.push(4);
            string(out, s);
        }
        Data::List(items) | Data::Tuple(items) => all(out, 5, items),
        Data::Dict(items) => pairs(out, 6, items),
        Data::Object(items) => pairs(out, 7, items),
        Data::Text(s) => {
            out.push(8);
            string(out, s);
        }
        Data::Set(names) => {
            out.push(9);
            count(out, names.len());
            names.iter().for_each(|n| string(out, n));
        }
        Data::ById(items) => {
            out.push(10);
            count(out, items.len());
            for (id, v) in items {
                out.extend(id.to_le_bytes());
                put(out, v);
            }
        }
        Data::Position(p) => {
            out.push(11);
            string(out, &p.origin);
            for v in [p.line, p.column, p.start_offset, p.end_offset] {
                out.extend(v.to_le_bytes());
            }
        }
        Data::F32(v, _) => {
            out.push(12);
            count(out, v.len());
            out.extend(v.iter().flat_map(|x| x.to_le_bytes()));
        }
        Data::U32(v, _) => {
            out.push(13);
            count(out, v.len());
            out.extend(v.iter().flat_map(|x| x.to_le_bytes()));
        }
        Data::F64(v) => {
            out.push(14);
            count(out, v.len());
            out.extend(v.iter().flat_map(|x| x.to_le_bytes()));
        }
    }
}

/// Reads what JavaScript wrote: tags 0 to 6 and 14.
pub fn decode(mut bytes: &[u8]) -> Data {
    get(&mut bytes)
}
fn take<'a>(b: &mut &'a [u8], n: usize) -> &'a [u8] {
    let (head, tail) = b.split_at(n);
    *b = tail;
    head
}
fn read_count(b: &mut &[u8]) -> usize {
    u32::from_le_bytes(take(b, 4).try_into().unwrap()) as usize
}
fn read_f64(b: &mut &[u8]) -> f64 {
    f64::from_le_bytes(take(b, 8).try_into().unwrap())
}
fn read_string(b: &mut &[u8]) -> String {
    let n = read_count(b);
    String::from_utf8_lossy(take(b, n)).into_owned()
}
fn get(b: &mut &[u8]) -> Data {
    match take(b, 1)[0] {
        0 => Data::Null,
        1 => Data::Bool(false),
        2 => Data::Bool(true),
        3 => Data::Num(read_f64(b)),
        4 => Data::Str(read_string(b).into()),
        5 => Data::List((0..read_count(b)).map(|_| get(b)).collect()),
        6 => Data::Dict((0..read_count(b)).map(|_| (read_string(b).into(), get(b))).collect()),
        14 => Data::F64((0..read_count(b)).map(|_| read_f64(b)).collect()),
        tag => unreachable!("api.js does not write tag {tag}"),
    }
}
