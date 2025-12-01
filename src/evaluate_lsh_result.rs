use rayon::prelude::*;
use std::collections::HashSet;
use std::time::Instant;
use crate::lsh::jaccard_exact_vec;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use sha2::{Sha256, Digest};


/// ⚡ Fast scalable LSH evaluation — reports TP, FP, FN, and quality metrics
///
/// Works directly on `Vec<Vec<u64>>` shingles (hashed, sorted, deduped)
/// Uses sampling for large datasets to estimate recall.
///
/// # Metrics
/// - **TP**: correctly retrieved similar pairs
/// - **FP**: retrieved but not actually similar
/// - **FN**: missed similar pairs
/// - **Precision** = TP / (TP + FP)
/// - **Recall** = TP / (TP + FN)
/// - **F1** = harmonic mean of precision and recall
pub fn evaluate_lsh_results_vec_huge(
    doc_vecs: &Vec<Vec<u64>>,
    candidate_pairs: &[(usize, usize)],
    num_docs: usize,
    jaccard_threshold: f64,
    recall_sample_size: usize,
) {
    println!(
        "🧪 Evaluating large-scale LSH results ({} docs, {} candidate pairs, thr={:.2})",
        num_docs,
        candidate_pairs.len(),
        jaccard_threshold
    );

    let total_start = Instant::now();

    // --- 1️⃣ Sanity check ---
    if doc_vecs.len() != num_docs {
        eprintln!(
            "⚠️ Mismatch: doc_vecs.len() = {}, expected num_docs = {}. Aborting.",
            doc_vecs.len(),
            num_docs
        );
        return;
    }

    // --- 2️⃣ Build lookup set for candidate pairs ---
    let cand_set: HashSet<(usize, usize)> = candidate_pairs.iter().copied().collect();

    // --- 3️⃣ Compute exact TP / FP for all LSH candidates ---
    println!("🔎 Checking candidate pairs for TP/FP...");
    let start = Instant::now();

    let tp: usize = candidate_pairs
        .par_iter()
        .map(|&(a, b)| (jaccard_exact_vec(&doc_vecs[a], &doc_vecs[b]) >= jaccard_threshold) as usize)
        .sum();

    let fp = candidate_pairs.len().saturating_sub(tp);

    println!(
        "✅ Candidate evaluation done in {:.2?} (TP={}, FP={})",
        start.elapsed(),
        tp,
        fp
    );

    // --- 4️⃣ Approximate FN via sampling ---
    let sample_n = recall_sample_size.min(num_docs);
    let step = (num_docs + sample_n - 1) / sample_n;
    let samples: Vec<usize> = (0..num_docs).step_by(step).take(sample_n).collect();

    println!("🎯 Sampling {} docs for approximate FN estimation...", samples.len());
    let start_sample = Instant::now();

    let false_neg: usize = samples
        .par_iter()
        .map(|&i| {
            let mut local_fn = 0usize;
            for j in (i + 1)..num_docs {
                let sim = jaccard_exact_vec(&doc_vecs[i], &doc_vecs[j]);
                if sim >= jaccard_threshold && !cand_set.contains(&(i, j)) {
                    local_fn += 1;
                }
            }
            local_fn
        })
        .sum();

    println!("✅ FN sampling done in {:.2?}", start_sample.elapsed());

    // --- 5️⃣ Compute metrics ---
    let precision = if tp + fp == 0 {
        0.0
    } else {
        tp as f64 / (tp + fp) as f64
    };

    let recall = if tp + false_neg == 0 {
        0.0
    } else {
        tp as f64 / (tp + false_neg) as f64
    };

    let f1 = if precision + recall == 0.0 {
        0.0
    } else {
        2.0 * precision * recall / (precision + recall)
    };

    println!(
        "\n📊 LSH Evaluation Summary (Large-scale mode):\n\
         ────────────────────────────────────────────\n\
         • True Positives  (TP): {:>12}\n\
         • False Positives (FP): {:>12}\n\
         • False Negatives (FN): {:>12} (sampled)\n\
         ────────────────────────────────────────────\n\
         • Precision            = {:.4}\n\
         • Recall               = {:.4}\n\
         • F1-score             = {:.4}\n\
         • Sample size          = {}\n\
         • Done in {:.2?}\n",
        tp,
        fp,
        false_neg,
        precision,
        recall,
        f1,
        samples.len(),
        total_start.elapsed()
    );
}









fn jaccard_exact_text(a: &str, b: &str) -> f64 {
    let set_a: HashSet<_> = a.split_whitespace().map(|s| s.to_lowercase()).collect();
    let set_b: HashSet<_> = b.split_whitespace().map(|s| s.to_lowercase()).collect();

    if set_a.is_empty() && set_b.is_empty() {
        return 1.0;
    }

    let inter = set_a.intersection(&set_b).count();
    let union = set_a.union(&set_b).count();

    inter as f64 / union as f64
}

/// 🔹 Write each candidate pair (a,b) to a text file with exact Jaccard similarity.
pub fn write_candidate_pairs_texts_with_exact_jaccard(
    csv_path: &str,
    candidates: &[(usize, usize, f64)],
    output_path: &str,
) -> io::Result<()> {
    let file = File::open(csv_path)?;
    let reader = BufReader::new(file);

    // Read all lines except header
    let all_lines: Vec<String> = reader
        .lines()
        .skip(1)
        .filter_map(Result::ok)
        .collect();

    let mut writer = File::create(output_path)?;
    writeln!(
        writer,
        "🔍 Exact Jaccard Similarity Results (based on tokenized text)\n"
    )?;

    for (i, (a, b, _est)) in candidates.iter().enumerate() {
        let line_a = all_lines
            .get(*a)
            .cloned()
            .unwrap_or_else(|| "<INVALID INDEX A>".to_string());
        let line_b = all_lines
            .get(*b)
            .cloned()
            .unwrap_or_else(|| "<INVALID INDEX B>".to_string());

        let exact_sim = jaccard_exact_text(&line_a, &line_b);

        writeln!(writer, "===== Pair {} =====", i + 1)?;
        writeln!(writer, "Docs: {} ↔ {} | Exact Jaccard: {:.4}", a + 1, b + 1, exact_sim)?;
        writeln!(writer, "\n--- Document {} ---\n{}", a + 1, line_a)?;
        writeln!(writer, "\n--- Document {} ---\n{}\n", b + 1, line_b)?;
        writeln!(writer, "====================\n")?;
    }

    println!("✅ Wrote {} pairs with exact similarities to {}", candidates.len(), output_path);
    Ok(())
}








pub fn hash_and_checksum_texts(texts: &[String]) -> (String, std::time::Duration) {
    let start = Instant::now();

    // Initialize a hasher for the overall checksum
    let mut global_hasher = Sha256::new();

    for text in texts {
        // Hash each individual text
        let mut hasher = Sha256::new();
        hasher.update(text.as_bytes());
        let result = hasher.finalize();

        // Mix into global checksum
        global_hasher.update(&result);
    }

    let checksum = format!("{:x}", global_hasher.finalize());
    let elapsed = start.elapsed();

    (checksum, elapsed)
}




/// Reconstruct per-document shingle sets from (shingle_hash, [doc_ids])
pub fn build_doc_shingle_set(shingle_vec: &[(u64, Vec<usize>)], num_docs: usize) -> Vec<HashSet<u64>> {
    let mut doc_vecs: Vec<HashSet<u64>> = vec![HashSet::new(); num_docs];
    for &(sh, ref docs) in shingle_vec.iter() {
        for &doc_id in docs {
            if doc_id < num_docs {
                doc_vecs[doc_id].insert(sh);
            }
        }
    }
    doc_vecs
}

/// Compute exact Jaccard similarity between two sets
fn jaccard_exact(a: &HashSet<u64>, b: &HashSet<u64>) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = a.union(b).count() as f64;
    inter / union
}

/// Evaluate how well the experimental LSH results match the theoretical S-curve
pub fn evaluate_lsh_s_curve(
    num_hashes: usize,
    bands: usize,
    doc_vecs: &[HashSet<u64>],
    candidates: &Result<Vec<(usize, usize, f64)>, String>,
) {
    println!("\n📈 Evaluating LSH S-curve ...");
    let start = Instant::now();

    let rows_per_band = num_hashes / bands;
    let mut sims = Vec::new();

    // compute true Jaccard for each candidate
    if let Ok(cands) = candidates {
        for &(a, b, _band_hash) in cands.iter() {
            if a >= doc_vecs.len() || b >= doc_vecs.len() {
                continue;
            }
            let sim = jaccard_exact(&doc_vecs[a], &doc_vecs[b]);
            sims.push(sim);
        }
    }

    if sims.is_empty() {
        println!("⚠️ No candidate pairs to evaluate.");
        return;
    }

    // Bin the similarities
    let mut bins = vec![0usize; 11];
    for s in &sims {
        let idx = (s * 10.0).floor().clamp(0.0, 10.0) as usize;
        bins[idx] += 1;
    }

    println!("\nEmpirical Jaccard similarity distribution among candidates:");
    for (i, &count) in bins.iter().enumerate() {
        let range = (i as f64) / 10.0;
        println!("  {:.1}–{:.1}: {}", range, range + 0.1, count);
    }

    // Theoretical S-curve: P(s) = 1 - (1 - s^r)^b
    println!("\nTheoretical S-curve vs observed frequencies:");
    for i in 0..=10 {
        let s = i as f64 / 10.0;
        let p_theoretical = 1.0 - (1.0 - s.powi(rows_per_band as i32)).powi(bands as i32);

        let observed = sims.iter().filter(|&&sim| (sim * 10.0).floor() as usize == i).count();
        let observed_rate = observed as f64 / sims.len() as f64;

        println!(
            "  s = {:.1} → P_theoretical = {:.3},  P_empirical = {:.3}",
            s, p_theoretical, observed_rate
        );
    }

    println!("\n✅ S-curve evaluation complete in {:.2?}", start.elapsed());
}

// Optional helper to hash all texts for reproducibility check
// pub fn hash_and_checksum_texts2(texts: &[String]) -> (String, std::time::Duration) {
//     use sha2::{Sha256, Digest};
//     let start = Instant::now();
//     let mut hasher = Sha256::new();
//     for t in texts {
//         hasher.update(t.as_bytes());
//     }
//     let result = hasher.finalize();
//     (format!("{:x}", result), start.elapsed())
// }



