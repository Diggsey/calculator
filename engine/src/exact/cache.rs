//! Results already worked out, as the same sums come up many times in one calculation.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::thread::LocalKey;

/// Kept small by starting again whenever it is full.
pub(crate) struct Cache<K, V>(RefCell<BTreeMap<K, V>>);

const MAX_KNOWN: usize = 1_000;

impl<K: Ord + 'static, V: Clone + 'static> Cache<K, V> {
    pub(crate) const fn new() -> Self {
        Cache(RefCell::new(BTreeMap::new()))
    }
}

/// What `make` gives for this key, from the cache if it is there. An error isn't kept.
pub(crate) fn cached<K: Ord, V: Clone, E>(
    cache: &'static LocalKey<Cache<K, V>>,
    key: K,
    make: impl FnOnce(&K) -> Result<V, E>,
) -> Result<V, E> {
    if let Some(known) = cache.with(|c| c.0.borrow().get(&key).cloned()) {
        return Ok(known);
    }
    // Not borrowed meanwhile, as this can need other results from the same cache.
    let value = make(&key)?;
    cache.with(|c| {
        let mut known = c.0.borrow_mut();
        if known.len() >= MAX_KNOWN {
            known.clear();
        }
        known.insert(key, value.clone());
    });
    Ok(value)
}

/// As `cached`, for something that can't fail.
pub(crate) fn cached_value<K: Ord, V: Clone>(cache: &'static LocalKey<Cache<K, V>>, key: K, make: impl FnOnce(&K) -> V) -> V {
    match cached(cache, key, |key| Ok::<_, std::convert::Infallible>(make(key))) {
        Ok(value) => value,
    }
}
