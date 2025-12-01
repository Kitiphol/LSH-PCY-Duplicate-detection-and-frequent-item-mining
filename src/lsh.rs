use rayon::prelude::*;
use std::time::Instant;
use ahash::AHasher;
use std::hash::{Hasher, BuildHasher};
use ahash::{AHashMap, RandomState};



// fn fast_band_hash(slice: &[u64]) -> u64 {
//     let mut hasher = AHasher::default();
//     for &v in slice {
//         hasher.write_u64(v);
//     }
//     hasher.finish()
// }

pub fn fast_band_hash(slice: &[u64]) -> u64 {
    let hasher = RandomState::with_seeds(0, 0, 0, 0);
    let mut h = hasher.build_hasher();
    for &v in slice {
        h.write_u64(v);
    }
    h.finish()
}






/// 🔹 Early-exit Jaccard estimate (MinHash)
// #[inline(always)]
pub fn jaccard_estimate_fast(a_sig: &[u64], b_sig: &[u64], threshold: f64) -> Option<f64> {
    let len = a_sig.len();
    let required = (threshold * len as f64).ceil() as usize;
    let mut matches = 0usize;
    let mut i = 0usize;

    while i < len {
        if a_sig[i] == b_sig[i] {
            matches += 1;
            if matches >= required {
                return Some(matches as f64 / len as f64);
            }
        }
        let remaining = len - i - 1;
        if matches + remaining < required {
            return None;
        }
        i += 1;
    }

    if matches >= required {
        Some(matches as f64 / len as f64)
    } else {
        None
    }
}

/// 🔹 Main optimized LSH
pub fn lsh_candidates_thresholded(
    signature: &[u64],
    num_docs: usize,
    num_hashes: usize,
    bands: usize,
    threshold: f64,
    apply_threshold: bool, // 👈 new flag
) -> Result<Vec<(usize, usize, f64)>, String> {
    if num_hashes % bands != 0 {
        return Err("num_hashes must be divisible by bands".to_string());
    }

    let rows_per_band = num_hashes / bands;

    // Collect candidate pairs across all bands
    let mut all_pairs: Vec<(usize, usize)> = (0..bands)
        .into_par_iter()
        .flat_map(|band| {
            let mut buckets: AHashMap<u64, Vec<usize>> = AHashMap::default();
            buckets.reserve(1024);

            // Hash each document's band slice
            for doc in 0..num_docs {
                let start = doc * num_hashes + band * rows_per_band;
                let end = start + rows_per_band;
                let h = fast_band_hash(&signature[start..end]);
                buckets.entry(h).or_default().push(doc);
            }

            // Pair docs within same bucket
            let mut pairs = Vec::new();
            for docs in buckets.values() {
                let n = docs.len();
                if n > 1 {
                    for i in 0..n {
                        for j in (i + 1)..n {
                            let (a, b) = if docs[i] < docs[j] {
                                (docs[i], docs[j])
                            } else {
                                (docs[j], docs[i])
                            };
                            pairs.push((a, b));
                        }
                    }
                }
            }
            pairs
        })
        .collect();

    // Deduplicate candidates
    all_pairs.par_sort_unstable();
    all_pairs.dedup();

    // 🔸 Option 1: apply threshold filtering (MinHash estimate)
    // 🔸 Option 2: skip similarity check entirely
    let results: Vec<(usize, usize, f64)> = if apply_threshold {
        all_pairs
            .into_par_iter()
            .filter_map(|(a, b)| {
                let a_sig = &signature[a * num_hashes..(a + 1) * num_hashes];
                let b_sig = &signature[b * num_hashes..(b + 1) * num_hashes];
                jaccard_estimate_fast(a_sig, b_sig, threshold).map(|est| (a, b, est))
            })
            .collect()
    } else {
        // No threshold filtering, return all candidate pairs (est = -1.0 for placeholder)
        all_pairs
            .into_par_iter()
            .map(|(a, b)| (a, b, -1.0))
            .collect()
    };

    Ok(results)
}






/// 🔹 Build per-document shingles as Vec<Vec<u64>>
pub fn build_doc_shingle_vecs(
    shingle_vec: &[(u64, Vec<usize>)],
    num_docs: usize,
) -> Vec<Vec<u64>> {
    let mut docs: Vec<Vec<u64>> = vec![Vec::new(); num_docs];

    for (shingle, doc_ids) in shingle_vec {
        for &doc in doc_ids {
            docs[doc].push(*shingle);
        }
    }

    docs.par_iter_mut().for_each(|v| {
        v.sort_unstable();
        v.dedup();
    });

    docs
}






/// 🔹 Exact Jaccard using sorted Vec<u64>
pub fn jaccard_exact_vec(a: &[u64], b: &[u64]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }

    let mut i = 0;
    let mut j = 0;
    let mut inter = 0usize;

    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            inter += 1;
            i += 1;
            j += 1;
        } else if a[i] < b[j] {
            i += 1;
        } else {
            j += 1;
        }
    }

    let union = a.len() + b.len() - inter;
    inter as f64 / union as f64
}





















pub fn lsh_candidates_thresholded_debug(
    signature: &[u64],
    num_docs: usize,
    num_hashes: usize,
    bands: usize,
    threshold: f64,
) -> Result<Vec<(usize, usize, f64)>, String> {
    if num_hashes % bands != 0 {
        return Err("num_hashes must be divisible by bands".to_string());
    }
    let rows_per_band = num_hashes / bands;

    let mut all_pairs: Vec<(usize, usize)> = Vec::new();
    for band in 0..bands {
        let mut buckets: AHashMap<u64, Vec<usize>> = AHashMap::default();
        for doc in 0..num_docs {
            let start = doc * num_hashes + band * rows_per_band;
            let end = start + rows_per_band;
            let h = fast_band_hash(&signature[start..end]);
            buckets.entry(h).or_default().push(doc);
        }

        // debug: stats for this band
        let mut counts: Vec<usize> = buckets.values().map(|v| v.len()).collect();
        counts.sort_unstable();
        let max = *counts.last().unwrap_or(&0);
        let mean: f64 = if counts.is_empty() { 0.0 } else { counts.iter().sum::<usize>() as f64 / counts.len() as f64 };
        let num_multi = counts.iter().filter(|&&c| c > 1).count();
        println!("DEBUG: band {} buckets={} max_bucket_size={} mean_size={:.2} multi_buckets={}", band, counts.len(), max, mean, num_multi);

        for docs in buckets.values() {
            let n = docs.len();
            if n > 1 {
                for i in 0..n {
                    for j in (i + 1)..n {
                        let (a, b) = if docs[i] < docs[j] { (docs[i], docs[j]) } else { (docs[j], docs[i]) };
                        all_pairs.push((a, b));
                    }
                }
            }
        }
    }

    all_pairs.par_sort_unstable();
    all_pairs.dedup();
    println!("DEBUG: total unique candidate pairs after banding = {}", all_pairs.len());

    // proceed with the existing approximate filter
    let results: Vec<(usize, usize, f64)> = all_pairs.into_par_iter()
        .filter_map(|(a,b)| {
            let a_sig = &signature[a * num_hashes..(a + 1) * num_hashes];
            let b_sig = &signature[b * num_hashes..(b + 1) * num_hashes];
            jaccard_estimate_fast(a_sig, b_sig, threshold).map(|est| (a,b,est))
        })
        .collect();

    Ok(results)
}
