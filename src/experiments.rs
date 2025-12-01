// add to a new module experiments.rs
use crate::lsh::{lsh_candidates_thresholded, build_doc_shingle_vecs, jaccard_exact_vec};
use rayon::prelude::*;
use std::time::Instant;
use std::fs::File;
use std::io::{Write, BufWriter};

pub struct SweepResult {
    pub k: usize,
    pub m: usize,
    pub b: usize,
    pub candidates: usize,
    pub precision: f64,
    pub recall_sampled: f64,
    pub lsh_time_secs: f64,
}

pub fn run_param_sweep(
    signature: &[u64],
    shingle_vec: &[(u64, Vec<usize>)],
    doc_vecs: &Vec<Vec<u64>>, // prebuilt hashed shingles (optional)
    num_docs: usize,
    num_hashes: usize,
    band_list: &[usize],
    threshold: f64,
    recall_sample_size: usize,
) -> Vec<SweepResult> {
    let mut out = Vec::new();
    for &bands in band_list {
        if num_hashes % bands != 0 { continue; }
        let start = Instant::now();
        let candidates = lsh_candidates_thresholded(signature, num_docs, num_hashes, bands, threshold).unwrap();
        let lsh_time = start.elapsed().as_secs_f64();
        let cand_pairs: Vec<(usize,usize)> = candidates.iter().map(|(a,b,_)| (*a,*b)).collect();

        // precision exact over candidates (parallel)
        let tp: usize = cand_pairs.par_iter().map(|&(a,b)| {
            let sim = jaccard_exact_vec(&doc_vecs[a], &doc_vecs[b]);
            (sim >= threshold) as usize
        }).sum();
        let precision = if cand_pairs.is_empty() { 1.0 } else { tp as f64 / cand_pairs.len() as f64 };

        // recall sampled
        // reuse your evaluate sampling method or inline a small sample
        let (found, total) = sample_recall_stats(doc_vecs, &cand_pairs, num_docs, recall_sample_size, threshold);

        let recall_sampled = if total == 0 { 0.0 } else { found as f64 / total as f64 };

        out.push(SweepResult { k: 0, m: num_hashes, b: bands, candidates: cand_pairs.len(), precision, recall_sampled, lsh_time_secs: lsh_time });
    }
    out
}

// implement sample_recall_stats similar to earlier function
fn sample_recall_stats(
    doc_vecs: &Vec<Vec<u64>>,
    cand_pairs: &[(usize,usize)],
    num_docs: usize,
    recall_sample_size: usize,
    threshold: f64,
) -> (usize, usize) {
    use std::collections::HashSet;
    let cand_set: HashSet<(usize,usize)> = cand_pairs.iter().copied().collect();
    let sample_n = recall_sample_size.min(num_docs);
    let step = (num_docs + sample_n - 1) / sample_n;
    let samples: Vec<usize> = (0..num_docs).step_by(step).take(sample_n).collect();

    let (found, total) = samples.par_iter().map(|&i| {
        let mut local_found=0usize; let mut local_total=0usize;
        for j in (i+1)..num_docs {
            let sim = jaccard_exact_vec(&doc_vecs[i], &doc_vecs[j]);
            if sim >= threshold {
                local_total += 1;
                if cand_set.contains(&(i,j)) { local_found += 1; }
            }
        }
        (local_found, local_total)
    }).reduce(|| (0usize,0usize), |a,b| (a.0+b.0, a.1+b.1));

    (found,total)
}
