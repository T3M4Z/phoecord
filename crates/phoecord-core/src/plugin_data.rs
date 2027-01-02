//! Data lists of built-in plugins that arrived in a signed data bundle (docs/plugin-updates.md).
//! `phoecord-catalog` checks the bundle and fills this; a plugin reads its list on top of the one
//! compiled into it. Empty unless a bundle is in effect.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

static LISTS: RwLock<Option<HashMap<String, Arc<str>>>> = RwLock::new(None);

/// Replace every list (name to text).
pub fn replace(lists: HashMap<String, Arc<str>>) {
    *LISTS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(lists);
}

/// The text of the list `name`.
pub fn get(name: &str) -> Option<Arc<str>> {
    LISTS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()?
        .get(name)
        .cloned()
}

/// The entries of the list `name`, one per line, `#` comments and blank lines left out. An entry
/// that starts with `-` takes an entry away: `(added, removed)`.
pub fn entries(text: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut added, mut removed) = (Vec::new(), Vec::new());
    for line in text.lines().map(str::trim) {
        match line.strip_prefix('-') {
            _ if line.is_empty() || line.starts_with('#') => {}
            Some(gone) => removed.push(gone.trim()),
            None => added.push(line),
        }
    }
    (added, removed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_list_adds_and_takes_away() {
        let (added, removed) = super::entries("# c\n\n a \n-b\nc\n");
        assert_eq!(added, ["a", "c"]);
        assert_eq!(removed, ["b"]);
    }
}
