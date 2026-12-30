//! import("file.json"): the file as a value.

use crate::import_text::read_bytes;
use crate::value::{check_value_depth, Value};
use openscad_rs_parser::SharedString;
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use std::cell::Cell;
use std::collections::HashMap;

/// Reads one value inside `depth` lists and objects. null is undef.
#[derive(Clone, Copy)]
struct Reader<'a> {
    depth: usize,
    /// Set when the file nests too deep: the error of the JSON reader would add a place to it.
    too_deep: &'a Cell<bool>,
}
impl Reader<'_> {
    fn inside<E: Error>(self) -> Result<Self, E> {
        let depth = self.depth + 1;
        check_value_depth(depth).map_err(|e| {
            self.too_deep.set(true);
            E::custom(e)
        })?;
        Ok(Reader { depth, ..self })
    }
}
impl<'de> DeserializeSeed<'de> for Reader<'_> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Reader<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a value")
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Undef)
    }
    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(Value::Num(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::Num(v as f64))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(Value::Num(v as f64))
    }
    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::Str(v.into()))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let inside = self.inside()?;
        let mut items = vec![];
        while let Some(v) = seq.next_element_seed(inside)? {
            items.push(v);
        }
        Ok(Value::list(items))
    }
    /// A key that comes again keeps its first place and gets the last value.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let inside = self.inside()?;
        let mut items: Vec<(SharedString, Value)> = vec![];
        let mut places: HashMap<String, usize> = HashMap::new();
        while let Some(key) = map.next_key::<String>()? {
            let v = map.next_value_seed(inside)?;
            if let Some(at) = places.get(&key) {
                items[*at].1 = v;
                continue;
            }
            items.push((key.as_str().into(), v));
            places.insert(key, items.len() - 1);
        }
        Ok(Value::object(items))
    }
}

/// What follows the first value in the file is not read.
pub fn load_json(path: &str) -> Result<Value, String> {
    let bytes = read_bytes(path)?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let too_deep = Cell::new(false);
    let mut json = serde_json::Deserializer::from_slice(bytes);
    json.disable_recursion_limit(); // `inside` has its own
    let read = Reader { depth: 0, too_deep: &too_deep }.deserialize(&mut json);
    read.map_err(|e| if too_deep.get() { crate::value::value_too_deep().to_string() } else { e.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::fmt_value;

    fn load(name: &str, text: &str) -> Result<Value, String> {
        let path = std::env::temp_dir().join(format!("oscad_rs_json_{}_{name}", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let read = load_json(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        read
    }

    #[test]
    fn repeated_keys_nulls_and_what_follows() {
        let v = load("mixed", "\u{feff}{\"b\": 1, \"a\": null, \"b\": [2]} rest").unwrap();
        assert_eq!(fmt_value(&v), "{ b : [2], a : undef }");
    }
    #[test]
    fn a_file_that_nests_too_deep_is_refused() {
        let nested = |n: usize| "[".repeat(n) + &"]".repeat(n);
        assert!(load("deep", &nested(1000)).is_ok());
        assert_eq!(load("deeper", &nested(1001)).unwrap_err(), "a list or object nested more than 1000 levels deep");
        assert!(load("deepest", &"[".repeat(5_000_000)).is_err());
        assert!(load("cut", "[1,").unwrap_err().starts_with("EOF"));
    }
    #[test]
    fn the_library_can_say_what_it_expected() {
        let reader = Reader { depth: 0, too_deep: &Cell::new(false) };
        let e: serde_json::Error = serde::de::Error::invalid_type(serde::de::Unexpected::Bytes(b""), &reader);
        assert_eq!(e.to_string(), "invalid type: byte array, expected a value");
    }
}
