use std::fmt;
use std::sync::Arc;

/// An immutable string whose copies share one buffer. The empty string holds no buffer at all.
#[derive(Clone, Default)]
pub struct SharedString(Option<Arc<str>>);

impl SharedString {
    pub fn as_str(&self) -> &str {
        self.0.as_deref().unwrap_or("")
    }
}

impl std::ops::Deref for SharedString {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}
impl AsRef<str> for SharedString {
    fn as_ref(&self) -> &str {
        self
    }
}
impl std::borrow::Borrow<str> for SharedString {
    fn borrow(&self) -> &str {
        self
    }
}
impl From<&str> for SharedString {
    fn from(s: &str) -> Self {
        SharedString((!s.is_empty()).then(|| s.into()))
    }
}
impl From<String> for SharedString {
    fn from(s: String) -> Self {
        s.as_str().into()
    }
}
impl From<&String> for SharedString {
    fn from(s: &String) -> Self {
        s.as_str().into()
    }
}
impl PartialEq for SharedString {
    fn eq(&self, o: &Self) -> bool {
        match (&self.0, &o.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            (a, b) => a.is_none() && b.is_none(),
        }
    }
}
impl Eq for SharedString {}
impl PartialEq<str> for SharedString {
    fn eq(&self, o: &str) -> bool {
        self.as_str() == o
    }
}
impl PartialEq<&str> for SharedString {
    fn eq(&self, o: &&str) -> bool {
        self.as_str() == *o
    }
}
impl PartialEq<String> for SharedString {
    fn eq(&self, o: &String) -> bool {
        self.as_str() == o
    }
}
impl PartialOrd for SharedString {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for SharedString {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.as_str().cmp(o)
    }
}
impl std::hash::Hash for SharedString {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.as_str().hash(h)
    }
}
impl fmt::Display for SharedString {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self)
    }
}
impl fmt::Debug for SharedString {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}
