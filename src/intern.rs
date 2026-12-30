//! Weak string interning for repeated model strings (account ids, repository
//! names, avatar URLs). Repeated values share one `Arc<str>` allocation, and
//! the pool releases entries once no model references them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};

fn pool() -> &'static Mutex<HashMap<String, Weak<str>>> {
    static POOL: OnceLock<Mutex<HashMap<String, Weak<str>>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Return a shared `Arc<str>` for `value`, reusing an existing allocation
/// when possible.
pub fn intern(value: &str) -> Arc<str> {
    if value.is_empty() {
        return Arc::from("");
    }
    let mut map = pool()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = map.get(value).and_then(Weak::upgrade) {
        return existing;
    }
    if map.len() > 4096 {
        map.retain(|_, weak| weak.strong_count() > 0);
    }
    let shared: Arc<str> = Arc::from(value);
    map.insert(value.to_owned(), Arc::downgrade(&shared));
    shared
}

/// Intern an optional string, treating `None` and empty values as absent.
pub fn intern_opt(value: Option<&str>) -> Option<Arc<str>> {
    value.filter(|value| !value.is_empty()).map(intern)
}

/// Intern a `String`, reusing the shared allocation when one exists.
pub fn intern_string(value: String) -> Arc<str> {
    if value.is_empty() {
        return Arc::from("");
    }
    let mut map = pool()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = map.get(&value).and_then(Weak::upgrade) {
        return existing;
    }
    if map.len() > 4096 {
        map.retain(|_, weak| weak.strong_count() > 0);
    }
    let shared: Arc<str> = Arc::from(value.as_str());
    map.insert(value, Arc::downgrade(&shared));
    shared
}

/// Intern an optional owned string, dropping empty values.
pub fn intern_opt_string(value: Option<String>) -> Option<Arc<str>> {
    value.filter(|value| !value.is_empty()).map(intern_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_values_share_one_allocation() {
        let first = intern("github:github.com:alice");
        let second = intern("github:github.com:alice");
        assert!(Arc::ptr_eq(&first, &second));
        let owned = intern_string("github:github.com:alice".to_owned());
        assert!(Arc::ptr_eq(&first, &owned));
        assert_eq!(intern_opt(None), None);
        assert_eq!(intern_opt(Some("")), None);
        assert!(intern_opt(Some("x")).is_some());
    }
}
