mod pipeline;
mod shingle_and_min_hash;
mod lsh;
mod evaluate_lsh_result;
mod min_hash;
mod lsh_cluster;

use shingle_and_min_hash::{MinHasher, FastShingler};
use std::time::Instant;
use std::fs::File;
use std::io::{BufWriter, Write};
use pipeline::{read_csv, extract_headers_body, 
    combine_and_clean, drop_short_docs_inplace, write_cleaned_to_csv};

use evaluate_lsh_result::{evaluate_lsh_s_curve, 
    hash_and_checksum_texts, build_doc_shingle_set
    , evaluate_lsh_results_vec_huge};
use lsh_cluster::lsh_clusters_transitive_sorted;
use lsh::{lsh_candidates_thresholded, build_doc_shingle_vecs};
use crc32fast::Hasher;

// Optional helper for debugging shingles
fn write_shingles_csv(path: &str, shingles: &[(u64, Vec<usize>)]) -> std::io::Result<()> {
    let file = File::create(path)?;
    let mut writer = BufWriter::new(file);
    writeln!(writer, "shingle_hash,document_ids")?;
    for (hash, docs) in shingles {
        let doc_str = docs.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(",");
        writeln!(writer, "{},{}", hash, doc_str)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("🚀 Starting email preprocessing + shingling + MinHash + LSH pipeline\n");

    // ------------------ 1️⃣ Load CSV ------------------
    let start = Instant::now();
    let select_columns = Some(vec!["message".to_string()]);
    let df = read_csv("./dataset/emails.csv", select_columns)?;
    println!("✅ CSV loaded in {:.2?}", start.elapsed());

    // ------------------ 2️⃣ Extract Headers & Body ------------------
    let start = Instant::now();
    let df_extracted = extract_headers_body(&df)?;
    println!("✅ Header/body extraction in {:.2?}", start.elapsed());

    // ------------------ 3️⃣ Clean & Combine ------------------
    let start = Instant::now();
    let mut df_cleaned = combine_and_clean(&df_extracted)?;
    println!("✅ Cleaning & combining in {:.2?}", start.elapsed());
    

    // ------------------ 4️⃣ Drop Short Docs ------------------
    let k = 5;
    drop_short_docs_inplace(&mut df_cleaned, k)?;
    println!("✅ Filtered short docs | Remaining: {}", df_cleaned.height());

    let path_for_cleaned = "./dataset/emails_clean.csv";
    write_cleaned_to_csv(df_cleaned.clone(), path_for_cleaned)?;

    // ------------------ 5️⃣ Build Texts Vector ------------------
    let texts: Vec<String> = df_cleaned
        .column("cleaned")?
        .str()?
        .into_iter()
        .map(|opt| opt.map(|s| s.to_string()).unwrap_or_default())
        .filter(|s| !s.is_empty())
        .collect();

    println!("🧾 Total documents: {}", texts.len());



    // ------------------ 5️⃣.5️⃣ Hashing Benchmark ------------------
    let (checksum, elapsed) = crc32_checksum_texts(&texts);
    println!("🔑 Global CRC32 checksum: {:#010X}", checksum);
    println!("⏱️ CRC computation time: {:.2?}", elapsed);

    // ------------------ 6️⃣ Initialize MinHasher ------------------
    let start_total = Instant::now();
    let num_hashes = 100;

    let start_mh_setup = Instant::now();
    let minhasher = MinHasher::new_with_docs(num_hashes, texts.len());
    println!("✅ MinHasher initialized in {:.2?}", start_mh_setup.elapsed());

    // ------------------ 7️⃣ Shingle + MinHash in ONE pass ------------------


    let by_word = true;
    let shingler: FastShingler = FastShingler::new(k, by_word);

    let start_shingle = Instant::now();

    // ⚡ FASTEST path (recommended) — no shingle index, just builds MinHash signatures
    shingler.stream_into_minhash_fast(&texts, &minhasher);

    // OR, if you still need shingles for later exact comparisons, use:
    // let shingle_vec = shingler.stream_into_minhash_indexed(&texts, &minhasher);

    println!(
        "✅ Shingling + MinHash streaming done in {:.2?}",
        start_shingle.elapsed()
    );

    // ------------------ 8️⃣ Finalize Signature Matrix ------------------
    let start = Instant::now();
        let signature_matrix: Vec<u64> = minhasher.finalize_signature();
    println!("✅ MinHashing finalized in {:.2?}", start.elapsed());
    println!("Signature matrix length: {}", signature_matrix.len());

    let num_docs = texts.len();
    let expected_len = num_docs * num_hashes;
    if signature_matrix.len() == expected_len {
        println!(
            "✅ Signature matrix verified: {} docs × {} hashes ✅",
            num_docs, num_hashes
        );
    } else {
        println!(
            "⚠️ Signature matrix mismatch: {} (expected {})",
            signature_matrix.len(),
            expected_len
        );
    }


    // verify signature matrix
    // let path = "./dataset/signature_matrix.csv";
    // write_signature_to_file(&signature_matrix, num_docs, num_hashes, path)?;
    // check_csv_shape(path)?;







    // ------------------ 9️⃣ LSH Candidate Generation ------------------
    let bands = 100;
    let start_lsh = Instant::now();




    // let threshold = 0.8;
    // println!(
    //     "⚙️ Running LSH candidate generation ({} bands, threshold = {:.2})...",
    //     bands, threshold
    // );

    // let start_lsh = Instant::now();

    
    // let apply_threshold = false;
    // let candidates = lsh_candidates_thresholded(
    //     &signature_matrix,
    //     texts.len(),
    //     num_hashes,
    //     bands,
    //     threshold,
    //     apply_threshold
    // )?;
    // println!(
    //     "✅ LSH candidate generation done in {:.2?}",
    //     start_lsh.elapsed()
    // );

    // if (apply_threshold) {
    //     println!("💡 Found {} candidate pairs ≥ {:.2}", candidates.len(), threshold);
    // } else {
    //     println!("💡 Found {} candidate pairs (no threshold applied)", candidates.len());
    // }



    // ------------------ 🔟 LSH Clustering via Transitivity ------------------


    let candidates = lsh_clusters_transitive_sorted(
        &signature_matrix,
        texts.len(),
        num_hashes,
        bands,
    )?;
    println!("✅ LSH clustering done in {:.2?}", start_lsh.elapsed());

    println!("💡 Found {} clusters", candidates.len());
    if let Some(max_size) = candidates.iter().map(|c| c.len()).max() {
        println!("📊 Largest cluster size: {}", max_size);
    }

    // 🟢 Print all clusters
    // for (i, cluster) in candidates.iter().enumerate() {
    //     println!("Cluster {} → {:?}", i, cluster);
    // }


    // let mut file = File::create("clusters.txt")?;

    // for (i, cluster) in candidates.iter().enumerate() {
    //     writeln!(file, "Cluster {} → {:?}", i, cluster)?;
    // }

    // println!("Clusters written to clusters.txt");







    
    println!("\n🏁 TOTAL PIPELINE TIME: {:.2?}", start_total.elapsed());




    // ------------------ 1️⃣0️⃣ Optional: Evaluate LSH S-Curve ------------------

    // let shingle_vec = shingler.stream_into_minhash_indexed(&texts, &minhasher);

    // let doc_vecs = build_doc_shingle_set(&shingle_vec, texts.len());

    // let input_candidates = candidates.clone();
    // evaluate_lsh_s_curve(num_hashes, bands, &doc_vecs, &Ok(input_candidates));






    // Put after signature_matrix is created and verified

// // 1) Quick: how many documents do we have?
// println!("DEBUG: num_docs = {}", texts.len());
// let num_docs = texts.len();

// // 2) Show first 6 doc signatures (short)
// for d in 0..std::cmp::min(6, num_docs) {
//     let s = &signature_matrix[d * num_hashes..(d + 1) * num_hashes];
//     println!("DEBUG: doc {} sig (first 8) = {:?}", d, &s[..std::cmp::min(8, s.len())]);
// }

// // 3) Check how many signatures are identical to doc 0
// let ref_sig = &signature_matrix[0 * num_hashes..1 * num_hashes];
// let mut same = 0usize;
// for d in 0..num_docs {
//     let s = &signature_matrix[d * num_hashes..(d + 1) * num_hashes];
//     if s == ref_sig {
//         same += 1;
//     }
// }
// println!("DEBUG: signatures equal to doc0: {}/{}", same, num_docs);

// // 4) Per-band hash preview for first 6 docs
// let rows_per_band = num_hashes / bands;
// for band in 0..bands {
//     print!("DEBUG: band {} hashes for first docs: ", band);
//     for d in 0..std::cmp::min(6, num_docs) {
//         let start = d * num_hashes + band * rows_per_band;
//         let end = start + rows_per_band;
//         let h = crate::lsh::fast_band_hash(&signature_matrix[start..end]);
//         print!("{} ", h);
//     }
//     println!();
// }







    






    

    

    // ------------------ 🔟 Optional: Evaluate Precision / Recall ------------------
    // if !candidates.is_empty() {
    // println!("\n🔍 Evaluating LSH vs exact Jaccard on sample...");



    // let checker_vec = shingler.stream_into_minhash_indexed(&texts, &minhasher);
    // // 1️⃣ Rebuild exact doc shingles (Vec<Vec<u64>>)
    // let doc_vecs2 = build_doc_shingle_vecs(&checker_vec, texts.len());
    // // 2️⃣ Extract candidate pairs as (usize, usize) only
    // // If your `lsh_candidates_thresholded` returns (usize, usize, f64)
    // // then map it down to the pair form expected by the evaluator.
    // let candidate_pairs: Vec<(usize, usize)> = candidates
    //     .iter()
    //     .map(|&(a, b, _)| (a, b))
    //     .collect();

    // // 3️⃣ Define parameters
    // let jaccard_threshold = 0.8;     // same as LSH threshold
    // let recall_sample_size = 10000;    // number of docs to sample for FN estimate

    // // 4️⃣ Run evaluation
    //     evaluate_lsh_results_vec_huge(
    //         &doc_vecs2,
    //         &candidate_pairs,
    //         texts.len(),
    //         jaccard_threshold,
    //         recall_sample_size,
    //     );
    // } else {
    //     println!("⚠️ No candidate pairs found!");
    // }


    // // ------------------ 1️⃣1️⃣ Optional: Write Candidate Pairs to File ------------------

    // if !candidates.is_empty() {
    //     use evaluate_lsh_result::write_candidate_pairs_texts_with_exact_jaccard;
    //     write_candidate_pairs_texts_with_exact_jaccard(
    //         "./dataset/emails_clean.csv",     // the CSV created from df_cleaned
    //         &candidates,
    //         "./dataset/lsh_candidate_pairs.txt",   // output file
    //     )?;
    // }




    Ok(())
}









pub fn crc32_checksum_texts(texts: &[String]) -> (u32, std::time::Duration) {
    let start = Instant::now();
    let mut hasher = Hasher::new();

    for t in texts {
        hasher.update(t.as_bytes());
    }

    let checksum = hasher.finalize();
    (checksum, start.elapsed())
}