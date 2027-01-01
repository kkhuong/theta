//! The trained strategies this computer has for tables of three and more. They take hours to train, so they are only
//! read: `train_table` makes them.

use super::blueprint::folder;
use super::table::{TableSpec, TableStrategy};
use crate::MAX_PLAYERS;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The file of the strategy of [`TableSpec::deep`].
pub fn deep_file(players: usize) -> String {
    format!("deep-{players}.bin")
}

/// Table sizes `folder` has a file for.
fn sizes_in(folder: &Path) -> Vec<usize> {
    (3..=MAX_PLAYERS).filter(|&n| folder.join(deep_file(n)).is_file()).collect()
}

/// Table sizes there is a strategy for, above two.
pub fn sizes() -> Vec<usize> {
    folder().map_or_else(Vec::new, |f| sizes_in(&f))
}

/// The strategy of a table of `players`, read once. None when this computer has none that can be read.
pub fn deep(players: usize) -> Option<Arc<TableStrategy>> {
    static READ: Mutex<Vec<(usize, Arc<TableStrategy>)>> = Mutex::new(Vec::new());
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = read.iter().find(|s| s.0 == players) {
        return Some(s.1.clone());
    }
    let s = Arc::new(TableStrategy::open(TableSpec::deep(players), &folder()?.join(deep_file(players))).ok()?);
    read.push((players, s.clone()));
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sizes_with_a_file_are_offered() {
        let dir = theta_runtime::tempdir::TempDir::new("badugi-library");
        assert!(sizes_in(dir.path()).is_empty());
        for n in [2, 3, 5] {
            std::fs::write(dir.path().join(deep_file(n)), b"").unwrap();
        }
        assert_eq!(sizes_in(dir.path()), [3, 5]);
    }
}
