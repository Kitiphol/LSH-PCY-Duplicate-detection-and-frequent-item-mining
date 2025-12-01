use rayon::prelude::*;
use ahash::AHasher;
use std::hash::Hasher;
use std::time::Instant;
use crate::min_hash::MinHasher;

/// FastShingler: streaming shingles + optional collection of pairs.
/// This version streams each shingle into MinHasher immediately (one-pass),
/// and (optionally) returns the merged unique-shingle -> doc-id lists
/// so downstream code (LSH/eval) can keep working unchanged.
#[derive(Debug)]
pub struct FastShingler {
    k: usize,
    by_word: bool,
}

impl FastShingler {
    pub fn new(k: usize, by_word: bool) -> Self {
        Self { k, by_word }
    }

    /// Stream shingles per document, update MinHasher per shingle as they're produced,
    /// and also return a merged Vec<(shingle_hash, Vec<doc_ids>)> for downstream use.
    ///
    /// Note: the MinHasher must have been initialized with the number of documents
    /// (e.g. via MinHasher::new_with_docs(...)) so update_with_shingle can be called safely.
    pub fn stream_shingles_and_minhash(
        &self,
        texts: &[String],
        minhasher: &MinHasher,
    ) -> Vec<(u64, Vec<usize>)> {
        let start_total = Instant::now();

        // Step 1: generate (shingle_hash, doc_id) pairs in parallel while streaming to MinHash.
        // We'll collect the raw pairs so we can still build the merged shingle -> doc lists
        // for downstream evaluation. MinHash updates happen inline for every produced shingle.
        let start_shingling = Instant::now();

        // For each document we produce a Vec<(u64, usize)> of its shingles.
        // Use par_iter to parallelize per-document work.
        let per_doc_pairs: Vec<Vec<(u64, usize)>> = texts
            .par_iter()
            .enumerate()
            .map(|(doc_idx, text)| {
                let mut local_pairs = Vec::new();
                let k = self.k;

                if self.by_word {
                    let words: Vec<&str> = text.split_whitespace().collect();
                    if words.len() < k {
                        return local_pairs;
                    }

                    local_pairs.reserve(words.len().saturating_sub(k).saturating_add(1));
                    for i in 0..=words.len() - k {
                        let mut hasher = AHasher::default();
                        for w in &words[i..i + k] {
                            hasher.write(w.as_bytes());
                        }
                        let shingle_hash = hasher.finish();
                        // stream-update MinHash immediately
                        minhasher.update_with_shingle(shingle_hash, doc_idx);
                        // collect pair for downstream merging
                        local_pairs.push((shingle_hash, doc_idx));
                    }
                } else {
                    let chars = text.as_bytes();
                    if chars.len() < k {
                        return local_pairs;
                    }

                    local_pairs.reserve(chars.len().saturating_sub(k).saturating_add(1));
                    for i in 0..=chars.len() - k {
                        let mut hasher = AHasher::default();
                        hasher.write(&chars[i..i + k]);
                        let shingle_hash = hasher.finish();
                        minhasher.update_with_shingle(shingle_hash, doc_idx);
                        local_pairs.push((shingle_hash, doc_idx));
                    }
                }

                local_pairs
            })
            .collect();

        let duration_shingling = start_shingling.elapsed();
        // flatten per_doc_pairs into one big vector (sequential flatten is fine here)
        let mut all_pairs: Vec<(u64, usize)> = per_doc_pairs.into_iter().flatten().collect();

        println!(
            "✅ Shingling streaming + MinHash updates done in {:.2?} | total pairs: {}",
            duration_shingling,
            all_pairs.len()
        );

        // Step 2: Sort & merge to produce Vec<(shingle_hash, Vec<doc_ids>)>.
        // Note: If you truly want to avoid sorting/merging for memory/perf reasons,
        // you can skip this stage and instead maintain per-doc shingle lists (Vec<Vec<u64>>),
        // or adapt downstream functions to accept the per-pair representation.
        let start_sort = Instant::now();
        all_pairs.par_sort_unstable_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1))
        });
        let duration_sort = start_sort.elapsed();

        let start_merge = Instant::now();
        let mut result: Vec<(u64, Vec<usize>)> = Vec::new();
        let mut current_shingle: Option<u64> = None;
        let mut current_docs: Vec<usize> = Vec::new();

        for (shingle, doc_id) in all_pairs {
            match current_shingle {
                Some(prev) if prev == shingle => {
                    if current_docs.last() != Some(&doc_id) {
                        current_docs.push(doc_id);
                    }
                }
                _ => {
                    if let Some(prev) = current_shingle {
                        result.push((prev, std::mem::take(&mut current_docs)));
                    }
                    current_shingle = Some(shingle);
                    current_docs.clear();
                    current_docs.push(doc_id);
                }
            }
        }
        if let Some(prev) = current_shingle {
            result.push((prev, current_docs));
        }
        let duration_merge = start_merge.elapsed();

        println!(
            "✅ Sorting & merging done in {:.2?} | Unique shingles: {}",
            duration_sort + duration_merge,
            result.len()
        );

        println!(
            "🏁 Total shingling+minhash time: {:.2?} (Shingling: {:.2?}, Sort+Merge: {:.2?})",
            start_total.elapsed(),
            duration_shingling,
            duration_sort + duration_merge
        );

        result
    }

    // Keep the original per-document shingle generator (non-streaming) if needed.
    #[allow(dead_code)]
    pub fn make_shingles_vector(&self, texts: &[String]) -> Vec<(u64, Vec<usize>)> {
        // This is the old behavior (kept for backward compatibility) — it does NOT update MinHash.
        let start_total = Instant::now();

        // 🧩 Step 1: Parallel shingling -> flat Vec<(shingle_hash, doc_id)>
        let start_shingling = Instant::now();
        let all_pairs: Vec<(u64, usize)> = texts
            .par_iter()
            .enumerate()
            .flat_map(|(doc_idx, text)| self.process_document(doc_idx, text))
            .collect();
        let duration_shingling = start_shingling.elapsed();
        println!(
            "✅ Shingling done in {:.2?} | total pairs: {}",
            duration_shingling,
            all_pairs.len()
        );

        let start_sort = Instant::now();
        let mut sorted_pairs = all_pairs;
        sorted_pairs.par_sort_unstable_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1))
        });
        let duration_sort = start_sort.elapsed();
        println!("✅ Sorting done in {:.2?}", duration_sort);

        // 🧩 Step 3: Merge consecutive identical shingles
        let start_merge = Instant::now();
        let mut result = Vec::new();
        let mut current_shingle = None;
        let mut current_docs = Vec::new();

        for (shingle, doc_id) in sorted_pairs {
            match current_shingle {
                Some(prev) if prev == shingle => {
                    if current_docs.last() != Some(&doc_id) {
                        current_docs.push(doc_id);
                    }
                }
                _ => {
                    if let Some(prev) = current_shingle {
                        result.push((prev, std::mem::take(&mut current_docs)));
                    }
                    current_shingle = Some(shingle);
                    current_docs.clear();
                    current_docs.push(doc_id);
                }
            }
        }

        if let Some(prev) = current_shingle {
            result.push((prev, current_docs));
        }

        let duration_merge = start_merge.elapsed();

        println!(
            "✅ Merging done in {:.2?} | Unique shingles: {}",
            duration_merge,
            result.len()
        );

        println!(
            "🏁 Total time: {:.2?} (Shingling: {:.2?}, Sort: {:.2?}, Merge: {:.2?})",
            start_total.elapsed(),
            duration_shingling,
            duration_sort,
            duration_merge
        );

        result
    }

    fn process_document(&self, doc_idx: usize, text: &str) -> Vec<(u64, usize)> {
        let k = self.k;
        let mut shingles = Vec::new();

        if self.by_word {
            let words: Vec<&str> = text.split_whitespace().collect();
            if words.len() < k {
                return shingles;
            }

            shingles.reserve(words.len() - k + 1);
            for i in 0..=words.len() - k {
                let mut hasher = AHasher::default();
                for w in &words[i..i + k] {
                    hasher.write(w.as_bytes());
                }
                shingles.push((hasher.finish(), doc_idx));
            }
        } else {
            let chars = text.as_bytes();
            if chars.len() < k {
                return shingles;
            }

            shingles.reserve(chars.len() - k + 1);
            for i in 0..=chars.len() - k {
                let mut hasher = AHasher::default();
                hasher.write(&chars[i..i + k]);
                shingles.push((hasher.finish(), doc_idx));
            }
        }

        shingles
    }
}
