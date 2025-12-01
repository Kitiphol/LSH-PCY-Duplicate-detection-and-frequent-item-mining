use ahash::AHasher;
use std::hash::{Hash, Hasher};

pub fn hash_pair(item1: &str, item2: &str, seed: u64, table_size: usize) -> usize {
    let mut hasher = AHasher::default();
    hasher.write_u64(seed);
    item1.hash(&mut hasher);
    item2.hash(&mut hasher);
    (hasher.finish() as usize) % table_size
}
