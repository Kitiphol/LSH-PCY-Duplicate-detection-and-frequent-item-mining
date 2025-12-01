// // src/shingle_and_min_hash.rs
// use rayon::prelude::*;
// use ahash::AHasher;
// use rand::Rng;
// use rand::rngs::StdRng;
// use rand::SeedableRng;
// use std::hash::Hasher;
// use std::sync::atomic::{AtomicU64, Ordering};
// use std::time::Instant;
// use std::collections::HashMap;

// /// ----------------------
// /// MinHasher (optimized)
// /// ----------------------
// #[derive(Debug)]
// pub struct MinHasher {
//     pub num_hashes: usize,
//     a_coeffs: Vec<u64>,
//     b_coeffs: Vec<u64>,
//     p: u64,                         // large prime
//     pub signature: Vec<AtomicU64>,  // flattened: doc_id * num_hashes + hash_idx
//     pub num_docs: usize,
// }

// impl MinHasher {
//     /// Use a deterministic seed for reproducible runs in examples; in prod use thread_rng().
//     pub fn new_with_docs(num_hashes: usize, num_docs: usize) -> Self {
//         let mut rng = StdRng::seed_from_u64(42);
//         // Use a big prime (2^61 - 1 is a common choice)
//         let p: u64 = 2305843009213693951u64; // 2^61 - 1

//         let a_coeffs: Vec<u64> = (0..num_hashes).map(|_| rng.random_range(1..p)).collect();
//         let b_coeffs: Vec<u64> = (0..num_hashes).map(|_| rng.random_range(0..p)).collect();

//         let signature = (0..num_docs * num_hashes)
//             .map(|_| AtomicU64::new(u64::MAX))
//             .collect();

//         Self {
//             num_hashes,
//             a_coeffs,
//             b_coeffs,
//             p,
//             signature,
//             num_docs,
//         }
//     }

//     /// Super-fast streaming update: compute hash values and call fetch_min once per slot.
//     /// Uses wrapping arithmetic and modulo p. Ordering::Relaxed for speed.
//     #[inline(always)]
//     pub fn update_with_shingle(&self, shingle_hash: u64, doc_id: usize) {
//         let base = doc_id * self.num_hashes;
//         let p = self.p;
//         // vectorized loop across hash functions
//         for i in 0..self.num_hashes {
//             // (a * x + b) % p
//             let hash_val = (self.a_coeffs[i]
//                 .wrapping_mul(shingle_hash)
//                 .wrapping_add(self.b_coeffs[i]))
//                 % p;
//             // atomic min: very cheap on modern CPUs
//             self.signature[base + i].fetch_min(hash_val, Ordering::Relaxed);
//         }
//     }

//     /// Flatten to Vec<u64>
//     pub fn finalize_signature(&self) -> Vec<u64> {
//         self.signature.iter().map(|a| a.load(Ordering::Relaxed)).collect()
//     }
// }

// /// ----------------------
// /// FastShingler (two modes)
// /// ----------------------
// #[derive(Debug)]
// pub struct FastShingler {
//     pub k: usize,
//     pub by_word: bool,
// }

// impl FastShingler {
//     pub fn new(k: usize, by_word: bool) -> Self {
//         Self { k, by_word }
//     }

//     // ---------------------------
//     // Mode A (FAST): no index, minimal work
//     // ---------------------------
//     /// Streams shingles directly into MinHasher with **no global locking or map**.
//     /// This is the fastest path and uses constant memory aside from the signature matrix.
//     /// 
//     /// 
//     /// 
//     pub fn stream_into_minhash_fast1(&self, texts: &[String], minhasher: &MinHasher) {
//         let start = Instant::now();
//         // per-document parallel processing
//         texts.par_iter().enumerate().for_each(|(doc_idx, text)| {
//             let k = self.k;
//             if self.by_word {
//                 // split into words once
//                 let words: Vec<&str> = text.split_whitespace().collect();
//                 if words.len() < k { return; }
//                 for window in words.windows(k) {
//                     let mut h = AHasher::default();
//                     for w in window { h.write(w.as_bytes()); }
//                     let shingle = h.finish();
//                     minhasher.update_with_shingle(shingle, doc_idx);
//                 }
//             } else {
//                 let bytes = text.as_bytes();
//                 if bytes.len() < k { return; }
//                 for i in 0..=bytes.len() - k {
//                     let mut h = AHasher::default();
//                     h.write(&bytes[i..i + k]);
//                     let shingle = h.finish();
//                     minhasher.update_with_shingle(shingle, doc_idx);
//                 }
//             }
//         });

//         println!(
//             "✅ stream_into_minhash_fast finished in {:.2?} for {} docs",
//             start.elapsed(),
//             texts.len()
//         );
//     }



//     pub fn stream_into_minhash_fast(&self, texts: &[String], minhasher: &MinHasher) {
//     let start = Instant::now();
//     let k = self.k;
//     let by_word = self.by_word;

//     // Rayon: create one AHasher per worker thread
//     texts.par_iter().enumerate().for_each_init(
//         || AHasher::default(), // one per thread
//         |hasher, (doc_idx, text)| {
//             if by_word {
//                 let words: Vec<&str> = text.split_whitespace().collect();
//                 if words.len() < k {
//                     return;
//                 }
//                 for window in words.windows(k) {
//                     // reuse the same hasher, reset each loop
//                     *hasher = AHasher::default();
//                     for w in window {
//                         hasher.write(w.as_bytes());
//                     }
//                     let shingle = hasher.finish();
//                     minhasher.update_with_shingle(shingle, doc_idx);
//                 }
//             } else {
//                 let bytes = text.as_bytes();
//                 if bytes.len() < k {
//                     return;
//                 }
//                 for i in 0..=bytes.len() - k {
//                     // reuse thread-local hasher
//                     *hasher = AHasher::default();
//                     hasher.write(&bytes[i..i + k]);
//                     let shingle = hasher.finish();
//                     minhasher.update_with_shingle(shingle, doc_idx);
//                 }
//             }
//         },
//     );

//     println!(
//         "✅ stream_into_minhash_fast finished in {:.2?} for {} docs",
//         start.elapsed(),
//         texts.len()
//     );
// }





//     // ---------------------------
//     // Mode B (INDEXED): produce Vec<(shingle_hash, Vec<doc_ids>)> but efficiently
//     // ---------------------------
//     /// Build a shingle -> doc list mapping **without locking per shingle**:
//     /// - Each rayon worker builds its local HashMap<u64, Vec<usize>>
//     /// - We reduce/merge the per-worker maps at the end (single-threaded merge)
//     /// This is much faster than locking on every shingle.
//     pub fn stream_into_minhash_indexed(
//         &self,
//         texts: &[String],
//         minhasher: &MinHasher,
//     ) -> Vec<(u64, Vec<usize>)> {
//         let start_total = Instant::now();

//         // Step 1: map each doc -> local hashmap (parallel)
//         let local_maps: Vec<HashMap<u64, Vec<usize>>> = texts
//             .par_iter()
//             .enumerate()
//             .map(|(doc_idx, text)| {
//                 let mut map: HashMap<u64, Vec<usize>> = HashMap::new();
//                 let k = self.k;

//                 if self.by_word {
//                     let words: Vec<&str> = text.split_whitespace().collect();
//                     if words.len() >= k {
//                         for window in words.windows(k) {
//                             let mut h = AHasher::default();
//                             for w in window { h.write(w.as_bytes()); }
//                             let sh = h.finish();
//                             // update MinHash inline (still fast)
//                             minhasher.update_with_shingle(sh, doc_idx);
//                             map.entry(sh).or_default().push(doc_idx);
//                         }
//                     }
//                 } else {
//                     let bytes = text.as_bytes();
//                     if bytes.len() >= k {
//                         for i in 0..=bytes.len() - k {
//                             let mut h = AHasher::default();
//                             h.write(&bytes[i..i + k]);
//                             let sh = h.finish();
//                             minhasher.update_with_shingle(sh, doc_idx);
//                             map.entry(sh).or_default().push(doc_idx);
//                         }
//                     }
//                 }

//                 map
//             })
//             .collect();

//         // Step 2: merge local maps (single-threaded merge; keys are u64 so merge is quick)
//         let mut global: HashMap<u64, Vec<usize>> = HashMap::with_capacity(local_maps.len() * 16);
//         for mut lm in local_maps {
//             for (sh, mut docs) in lm.drain() {
//                 // deduplicate doc ids if needed - here we append and dedup later
//                 global.entry(sh).or_default().append(&mut docs);
//             }
//         }

//         // optional dedup & sort doc lists (makes downstream exact Jaccard easy)
//         for (_sh, docs) in global.iter_mut() {
//             docs.sort_unstable();
//             docs.dedup();
//         }

//         let mut result: Vec<(u64, Vec<usize>)> = global.into_iter().collect();
//         // optionally sort shingles by hash for deterministic ordering
//         result.sort_unstable_by_key(|(h, _)| *h);

//         println!(
//             "✅ stream_into_minhash_indexed finished in {:.2?} | unique shingles: {}",
//             start_total.elapsed(),
//             result.len()
//         );

//         result
//     }
// }











































// src/shingle_and_min_hash.rs
use rayon::prelude::*;
use ahash::{AHasher, RandomState};
use rand::Rng;
use rand::rngs::StdRng;
use rand::SeedableRng;
use std::hash::{Hasher, BuildHasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use std::collections::HashMap;

/// ----------------------
/// Helpers: fast deterministic combiners
/// ----------------------

#[inline(always)]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3u64);
    }
    h
}

/// splitmix64 — high-quality 64-bit mixer
#[inline(always)]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

/// Combine an array of u64 token-hashes into one u64 with very good mixing.
/// This is deterministic and much faster than doing a full Hasher build per window.
#[inline(always)]
fn combine_u64_slice(slice: &[u64]) -> u64 {
    // start with a seed dependent on length to separate different k values
    let mut s: u64 = 0x9e3779b97f4a7c15 ^ (slice.len() as u64);
    for &v in slice {
        // mix s ^ v through splitmix64
        s = splitmix64(s ^ v);
    }
    s
}

//// ----------------------
//// MinHasher (unchanged but kept here)
//// ----------------------
#[derive(Debug)]
pub struct MinHasher {
    pub num_hashes: usize,
    a_coeffs: Vec<u64>,
    b_coeffs: Vec<u64>,
    p: u64,                         // large prime
    pub signature: Vec<AtomicU64>,  // flattened: doc_id * num_hashes + hash_idx
    pub num_docs: usize,
}

impl MinHasher {
    #[inline(always)]
    pub fn new_with_docs(num_hashes: usize, num_docs: usize) -> Self {
        let mut rng = StdRng::seed_from_u64(42);
        let p: u64 = 2305843009213693951u64; // 2^61 - 1

        let a_coeffs: Vec<u64> = (0..num_hashes).map(|_| rng.random_range(1..p)).collect();
        let b_coeffs: Vec<u64> = (0..num_hashes).map(|_| rng.random_range(0..p)).collect();

        let signature = (0..num_docs * num_hashes)
            .map(|_| AtomicU64::new(u64::MAX))
            .collect();

        Self {
            num_hashes,
            a_coeffs,
            b_coeffs,
            p,
            signature,
            num_docs,
        }
    }

    #[inline(always)]
    pub fn update_with_shingle(&self, shingle_hash: u64, doc_id: usize) {
        let base = doc_id * self.num_hashes;
        let p = self.p;
        let a = &self.a_coeffs;
        let b = &self.b_coeffs;
        let sig = &self.signature;

        // unroll a bit
        let n = self.num_hashes;
        let mut i = 0usize;
        while i + 3 < n {
            let h0 = (a[i].wrapping_mul(shingle_hash).wrapping_add(b[i])) % p;
            let h1 = (a[i + 1].wrapping_mul(shingle_hash).wrapping_add(b[i + 1])) % p;
            let h2 = (a[i + 2].wrapping_mul(shingle_hash).wrapping_add(b[i + 2])) % p;
            let h3 = (a[i + 3].wrapping_mul(shingle_hash).wrapping_add(b[i + 3])) % p;

            sig[base + i].fetch_min(h0, Ordering::Relaxed);
            sig[base + i + 1].fetch_min(h1, Ordering::Relaxed);
            sig[base + i + 2].fetch_min(h2, Ordering::Relaxed);
            sig[base + i + 3].fetch_min(h3, Ordering::Relaxed);

            i += 4;
        }
        while i < n {
            let h = (a[i].wrapping_mul(shingle_hash).wrapping_add(b[i])) % p;
            sig[base + i].fetch_min(h, Ordering::Relaxed);
            i += 1;
        }
    }

    #[inline(always)]
    pub fn finalize_signature(&self) -> Vec<u64> {
        self.signature.iter().map(|a| a.load(Ordering::Relaxed)).collect()
    }
}

/// ----------------------
/// FastShingler (reworked to use fast combiner)
/// ----------------------
#[derive(Debug)]
pub struct FastShingler {
    pub k: usize,
    pub by_word: bool,
}

impl FastShingler {
    pub fn new(k: usize, by_word: bool) -> Self {
        Self { k, by_word }
    }

    /// Optimized: pre-hash tokens per-thread, combine windows with `combine_u64_slice`.
    /// Uses per-thread RandomState + thread-local buffers for speed and determinism.
    pub fn stream_into_minhash_fast(&self, texts: &[String], minhasher: &MinHasher) {
        let start = Instant::now();
        let k = self.k;
        let by_word = self.by_word;

        // deterministic RandomState for pre-hashing tokens
        let seed_state = RandomState::with_seeds(1, 2, 3, 4);

        // per-thread init: (RandomState clone, buffer for hashed words)
        texts.par_iter().enumerate().for_each_init(
            || {
                // create a per-thread RandomState and a buffer reused across docs
                (seed_state.clone(), Vec::<u64>::new())
            },
            |(state, hashed_words), (doc_idx, text)| {
                if by_word {
                    // split tokens *without* allocating extra big vecs every doc
                    hashed_words.clear();

                    // Pre-hash each token once (deterministic because we use seeded state)
                    // We create a fresh hasher for each token but that's cheap and deterministic.
                    for token in text.split_whitespace() {
                        let mut th = state.build_hasher();
                        th.write(token.as_bytes());
                        hashed_words.push(th.finish());
                    }

                    if hashed_words.len() < k {
                        return;
                    }

                    // slide windows of u64 and combine with splitmix-based combiner
                    for window in hashed_words.windows(k) {
                        let sh = combine_u64_slice(window);
                        minhasher.update_with_shingle(sh, doc_idx);
                    }
                } else {
                    // byte shingles: use fnv1a_64 for k-bytes window (deterministic & fast)
                    let bytes = text.as_bytes();
                    if bytes.len() < k {
                        return;
                    }
                    for i in 0..=bytes.len() - k {
                        let sh = fnv1a_64(&bytes[i..i + k]);
                        minhasher.update_with_shingle(sh, doc_idx);
                    }
                }
            },
        );

        println!(
            "✅ stream_into_minhash_fast (combined) finished in {:.2?} for {} docs",
            start.elapsed(),
            texts.len()
        );
    }

    /// stream_into_minhash_indexed left mostly unchanged but you can replace
    /// inner hashing with the same combiners if desired.
    pub fn stream_into_minhash_indexed(
        &self,
        texts: &[String],
        minhasher: &MinHasher,
    ) -> Vec<(u64, Vec<usize>)> {
        let start_total = Instant::now();

        let local_maps: Vec<HashMap<u64, Vec<usize>>> = texts
            .par_iter()
            .enumerate()
            .map(|(doc_idx, text)| {
                let mut map: HashMap<u64, Vec<usize>> = HashMap::new();
                let k = self.k;

                if self.by_word {
                    let words: Vec<&str> = text.split_whitespace().collect();
                    if words.len() >= k {
                        // pre-hash words quickly (deterministic seed)
                        let state = RandomState::with_seeds(1, 2, 3, 4);
                        let mut hw: Vec<u64> = Vec::with_capacity(words.len());
                        for w in words {
                            let mut th = state.build_hasher();
                            th.write(w.as_bytes());
                            hw.push(th.finish());
                        }

                        for window in hw.windows(k) {
                            let sh = combine_u64_slice(window);
                            minhasher.update_with_shingle(sh, doc_idx);
                            map.entry(sh).or_default().push(doc_idx);
                        }
                    }
                } else {
                    let bytes = text.as_bytes();
                    if bytes.len() >= k {
                        for i in 0..=bytes.len() - k {
                            let sh = fnv1a_64(&bytes[i..i + k]);
                            minhasher.update_with_shingle(sh, doc_idx);
                            map.entry(sh).or_default().push(doc_idx);
                        }
                    }
                }

                map
            })
            .collect();

        // serial merge (keep this as-is; consider parallel reduce if local_maps huge)
        let mut global: HashMap<u64, Vec<usize>> = HashMap::with_capacity(local_maps.len() * 16);
        for mut lm in local_maps {
            for (sh, mut docs) in lm.drain() {
                global.entry(sh).or_default().append(&mut docs);
            }
        }

        for (_sh, docs) in global.iter_mut() {
            docs.sort_unstable();
            docs.dedup();
        }

        let mut result: Vec<(u64, Vec<usize>)> = global.into_iter().collect();
        result.sort_unstable_by_key(|(h, _)| *h);

        println!(
            "✅ stream_into_minhash_indexed finished in {:.2?} | unique shingles: {}",
            start_total.elapsed(),
            result.len()
        );

        result
    }
}
